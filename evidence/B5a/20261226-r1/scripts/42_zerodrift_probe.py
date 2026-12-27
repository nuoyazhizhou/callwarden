"""B5a explicit zero-drift probe for the rejected adjudicator_accepted arms.

Reuses the isolated-daemon helpers from 40_daemon_roundtrip.py, captures the
full task-scoped DB snapshot (tasks row, task_events, task_steps,
task_assignments, task_leases, action_identities) before and after each
rejection, and persists the before/after rows as evidence.
"""

import importlib.util
import json
import os
import shutil
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
spec = importlib.util.spec_from_file_location("b5a_rt", os.path.join(HERE, "40_daemon_roundtrip.py"))
rt = importlib.util.module_from_spec(spec)
spec.loader.exec_module(rt)

EVID = rt.EVID


def main():
    tmp = tempfile.mkdtemp(prefix="cw_b5a_zerodrift_")
    ws_root = os.path.join(tmp, "ws_root")
    proc = None
    out = {"schema": "b5a-zero-drift-probe/v1", "daemon_sha256": None, "probes": []}
    try:
        client, _inst, _endpoint, proc = rt.setup_w3_client(tmp, ws_root, ws_id=1)
        assert client is not None
        task_db = os.path.join(tmp, "task.db")
        reg = client.call("workspace.register", {
            "name": "b5a-zerodrift-ws", "client_view_root": ws_root,
            "description": "b5a zero-drift probe",
        })
        ws_id = reg["workspace_id"]
        ws_inst = reg["workspace_instance_id"]
        rt.seed_cli_task_authority(task_db, ws_id, "b5a-zerodrift-ws", ws_root, ws_inst)
        rt.seed_cli_task_agent(task_db, "agent-b5a-impl", session_id="sess-b5a-impl", role="executor")
        cg_db = os.path.join(tmp, "userhome", ".callwarden", "callwarden.db")
        published = client.call("snapshot.publish", {"workspace_instance_id": ws_inst, "db_path": cg_db})
        snapshot_id = published.get("snapshot_id")
        assert snapshot_id
        env = {
            "client": client, "task_db": task_db, "ws_root": ws_root,
            "workspace_id": ws_id, "workspace_instance_id": ws_inst,
            "snapshot_id": snapshot_id,
        }
        out["daemon_sha256"] = rt.hashlib.sha256(open(rt.DAEMON, "rb").read()).hexdigest()

        task_id = "T-B5A-ZERODRIFT-1"
        ctx = rt.build_stepful_to_review_pass(env, task_id, "zerodrift")
        step_id = ctx["step_id"]
        rl = ctx["reviewer_lease"]
        al = ctx["adjudicator_lease"]
        vp = client.call("task.handoff", {
            "task_id": task_id, "from_role": "reviewer", "outcome": "reviewer_pass",
            "next_role": "adjudicator", "next_action": "adjudicate",
            "reason": "zerodrift reviewer pass", "independence_requirement": "required",
            "request_id": "req-zd-vp-1", "step_id": step_id,
            "report_request_id": ctx["report_request_id"],
            "evidence_path": ctx["evidence_rel"], "evidence_hash": ctx["evidence_hash"],
            "identity": rt.REV,
            "lease_token": rl["token"], "fencing_counter": rl["fencing_counter"],
        })
        assert vp["replayed"] is False, vp

        base = {
            "task_id": task_id, "from_role": "adjudicator", "outcome": "adjudicator_accepted",
            "next_role": "complete", "next_action": "complete_task",
            "reason": "zerodrift accepted", "independence_requirement": "not_applicable",
            "request_id": "req-zd-aa-null", "step_id": None,
            "report_request_id": ctx["report_request_id"],
            "evidence_path": ctx["evidence_rel"], "evidence_hash": ctx["evidence_hash"],
            "identity": rt.ADJ,
            "lease_token": al["token"], "fencing_counter": al["fencing_counter"],
        }

        for label, patch in (
            ("stepful_accepted_null_step", {}),
            ("stepful_accepted_bogus_step", {"request_id": "req-zd-aa-fake", "step_id": "S-FAKE-STEP"}),
        ):
            params = dict(base)
            params.update(patch)
            before = rt.db_snapshot(task_db, task_id)
            status_before = client.call("task.status", {"task_id": task_id})
            code = None
            message = None
            try:
                client.call("task.handoff", params)
            except Exception as exc:  # noqa: BLE001
                code = getattr(exc, "code", None) or ""
                message = str(exc)[:400]
            after = rt.db_snapshot(task_db, task_id)
            status_after = client.call("task.status", {"task_id": task_id})
            status_drift = rt._diff_fields(
                rt._strip_volatile_status(status_before),
                rt._strip_volatile_status(status_after),
            )
            probe = {
                "label": label,
                "code": code,
                "message": message,
                "db_identical": rt.canon(before) == rt.canon(after),
                "db_digest_before": rt.digest(before),
                "db_digest_after": rt.digest(after),
                "status_drift_fields": status_drift,
                "aux_tables_captured": sorted(before["aux_tables"].keys()),
                "before": before,
                "after": after,
            }
            out["probes"].append(probe)
            print("PROBE", label, json.dumps({
                "code": code, "db_identical": probe["db_identical"],
                "status_drift_fields": status_drift,
                "aux_tables_captured": probe["aux_tables_captured"],
                "events_before": before["task_events_count"],
                "events_after": after["task_events_count"],
                "assignments_before": len(before["aux_tables"].get("task_assignments", {}).get("rows", [])),
                "assignments_after": len(after["aux_tables"].get("task_assignments", {}).get("rows", [])),
                "steps_before": before["task_steps"],
                "steps_after": after["task_steps"],
            }, ensure_ascii=False), flush=True)

        out_path = os.path.join(EVID, "logs", "42_zerodrift_probe.json")
        with open(out_path, "w", encoding="utf-8") as f:
            json.dump(out, f, ensure_ascii=False, indent=2, default=str)
        print("WRITTEN:", out_path, flush=True)
        ok = all(
            p["code"] == "E_HANDOFF_STEP_REQUIRED" and p["db_identical"] and p["status_drift_fields"] == []
            for p in out["probes"]
        )
        print("PROBE_OK:", ok, flush=True)
        return 0 if ok else 1
    finally:
        if proc is not None and proc.poll() is None:
            proc.terminate()
            try:
                proc.wait(timeout=10)
            except Exception:
                proc.kill()
        shutil.rmtree(tmp, ignore_errors=True)
        rt.restore_w3_env()


if __name__ == "__main__":
    raise SystemExit(main())
