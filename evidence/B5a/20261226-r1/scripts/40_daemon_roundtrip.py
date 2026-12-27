"""B5a isolated real-daemon roundtrip (evidence for AC-B5a clause 2/3).

Runs a real cw-daemon built from the candidate tree (isolated temp data_root,
temp task.db/registry.db, loopback dynamic port, redirected USERPROFILE).
No shared daemon, no shared data, no production DB.

Verifies:
  N1 stepful task + adjudicator_accepted step_id=null  -> E_HANDOFF_STEP_REQUIRED + zero drift
  N2 stepful task + adjudicator_accepted bogus step    -> E_HANDOFF_STEP_REQUIRED + zero drift
  N3 stepful task + adjudicator_accepted wrong role identity -> E_HANDOFF_ROLE_IDENTITY_MISMATCH + zero drift
  N4 stepful task + adjudicator_accepted stale fencing -> E_LEASE_FENCING_STALE + zero drift
  N5 stepful task + adjudicator_accepted foreign lease token -> E_LEASE_* + zero drift
  P1 stepful task + adjudicator_accepted real step     -> ok (replayed=false)
  P2 replay same request_id/payload                    -> replayed=true, zero new events
  R1 stepful reviewer_pass step_id=null                -> E_HANDOFF_STEP_REQUIRED + zero drift
  R2 stepful reviewer_pass real step                   -> ok
  N6 stepful adjudicator_returned step_id=null         -> E_REMEDIATION_VERDICT_STEP_MISMATCH + zero drift
  P3 stepful adjudicator_returned real step            -> ok (creates fix_defect step)
"""

import hashlib
import json
import os
import shutil
import sqlite3
import sys
import tempfile
import time

CAND = r"C:\Users\wanpi\cw-build\b5a-ce92b12e-20261226-r1\callwarden"
PARENT = r"C:\Users\wanpi\cw-build\b5a-ce92b12e-20261226-r1"
DAEMON = r"C:\Users\wanpi\cw-build\b5a-ce92b12e-20261226-r1\target\debug\cw-daemon.exe"
EVID = r"C:\git_work\callwarden\evidence\B5a\20261226-r1"

sys.path.insert(0, PARENT)
sys.path.insert(0, os.path.join(CAND, "tests"))
os.environ["CW_DAEMON_BIN"] = DAEMON
os.environ["CW_TEST_MODE"] = "1"
os.environ.pop("CW_PKI_DIR", None)

from _w3_harness import (  # noqa: E402
    find_daemon_binary,
    restore_w3_env,
    seed_cli_task_agent,
    seed_cli_task_authority,
    setup_w3_client,
)
from callwarden.server.daemon_protocol import DaemonRemoteError  # noqa: E402

CHILD_ROLE_CONTRACTS = [
    {
        "role": "executor",
        "skill_id": "none",
        "skill_version": "",
        "prompt_template_id": "cw.aprime.executor.startup.v1",
        "prompt_hash": "sha256:59A459F7786097C671D48FBEEC6E361C12D7A95BDEC4E3722169D68D5D6A73F6",
        "allowed_paths": "task-card scoped paths only",
        "forbidden_paths": "task.apply; task.close; task.supersede",
        "commands": "task.next_action; task.claim; task.report",
        "acceptance_checks": "tests; evidence manifest/hash",
        "required_evidence": "implementation plan; test output",
        "handoff_to": "reviewer",
    },
    {
        "role": "reviewer",
        "skill_id": "none",
        "skill_version": "",
        "prompt_template_id": "cw.aprime.reviewer.startup.v1",
        "prompt_hash": "sha256:6415033D8F134392DE16FCA130BFB762CB6C70D9F466C770EC18A20FC4CE139E",
        "allowed_paths": "read-only review",
        "forbidden_paths": "task.apply; task.close",
        "commands": "task.report; task.handoff",
        "acceptance_checks": "verdict with findings",
        "required_evidence": "fresh-run review notes",
        "handoff_to": "adjudicator",
    },
    {
        "role": "adjudicator",
        "skill_id": "none",
        "skill_version": "",
        "prompt_template_id": "cw.aprime.adjudicator.startup.v1",
        "prompt_hash": "sha256:42A5F1DEFA81008B009058C1BAF5D1A14B3EF4521E291B7B55C19BB473A77C3E",
        "allowed_paths": "task.apply; task.close",
        "forbidden_paths": "scope expansion",
        "commands": "task.apply; task.close",
        "acceptance_checks": "final independent review",
        "required_evidence": "apply/close decision",
        "handoff_to": "complete",
    },
]


def identity(agent_id, session, role):
    return {
        "agent_id": agent_id,
        "agent_instance_id": f"inst-{agent_id}",
        "session_id": session,
        "model_id": f"model-{role}",
        "role": role,
    }


IMPL = identity("agent-b5a-impl", "sess-b5a-impl", "executor")
REV = identity("agent-b5a-rev", "sess-b5a-rev", "reviewer")
ADJ = identity("agent-b5a-adj", "sess-b5a-adj", "adjudicator")


def write_evidence(ws_root, rel_path, content):
    abs_path = os.path.join(ws_root, *rel_path.split("/"))
    os.makedirs(os.path.dirname(abs_path), exist_ok=True)
    with open(abs_path, "wb") as f:
        f.write(content)
    return "sha256:" + hashlib.sha256(content).hexdigest()


def db_snapshot(task_db, task_id):
    conn = sqlite3.connect(task_db)
    try:
        tables = sorted(
            r[0] for r in conn.execute("SELECT name FROM sqlite_master WHERE type='table'")
        )
        cols = [r[1] for r in conn.execute("PRAGMA table_info(tasks)")]
        row = conn.execute("SELECT * FROM tasks WHERE id=?", (task_id,)).fetchone()
        snap = {
            "tasks_row": dict(zip(cols, row)) if row else None,
            "task_events_count": conn.execute(
                "SELECT COUNT(*) FROM task_events WHERE task_id=?", (task_id,)
            ).fetchone()[0],
            "task_events_max_id": conn.execute(
                "SELECT COALESCE(MAX(event_id),0) FROM task_events WHERE task_id=?", (task_id,)
            ).fetchone()[0],
            "action_identities_count": conn.execute(
                "SELECT COUNT(*) FROM action_identities WHERE task_id=?", (task_id,)
            ).fetchone()[0],
            "task_steps": [
                list(r)
                for r in conn.execute(
                    "SELECT id, step_index, action, status FROM task_steps "
                    "WHERE task_id=? ORDER BY step_index, id",
                    (task_id,),
                )
            ],
            "aux_tables": {},
        }
        for t in tables:
            low = t.lower()
            if not any(k in low for k in ("assign", "handoff", "lease")):
                continue
            c = [r[1] for r in conn.execute(f"PRAGMA table_info({t})")]
            if "task_id" in c:
                rows = conn.execute(f"SELECT * FROM {t} WHERE task_id=?", (task_id,)).fetchall()
                snap["aux_tables"][t] = {
                    "columns": c,
                    "rows": [list(x) for x in rows],
                }
        return snap
    finally:
        conn.close()


def canon(obj):
    return json.dumps(obj, ensure_ascii=False, sort_keys=True, default=str)


def digest(obj):
    return hashlib.sha256(canon(obj).encode("utf-8")).hexdigest()


RESULTS = []


def _strip_volatile_status(status):
    """Remove wall-clock evaluation timestamp from task.status projection."""
    if isinstance(status, dict):
        out = json.loads(json.dumps(status, ensure_ascii=False, default=str))
        gov = out.get("governance")
        if isinstance(gov, dict):
            src = gov.get("source")
            if isinstance(src, dict):
                src.pop("evaluated_at", None)
        out.pop("evaluated_at", None)
        return out
    return status


def _diff_fields(before, after, prefix=""):
    diffs = []
    if isinstance(before, dict) and isinstance(after, dict):
        for k in sorted(set(before) | set(after)):
            if before.get(k) != after.get(k):
                diffs.extend(_diff_fields(before.get(k), after.get(k), f"{prefix}.{k}" if prefix else str(k)))
    elif before != after:
        diffs.append(prefix or "<root>")
    return diffs


def expect_reject(client, task_db, task_id, params, expected_code, label):
    before = db_snapshot(task_db, task_id)
    status_before = client.call("task.status", {"task_id": task_id})
    actual_code = None
    message = None
    try:
        client.call("task.handoff", params)
    except DaemonRemoteError as exc:
        actual_code = getattr(exc, "code", None) or ""
        message = str(exc)[:500]
    after = db_snapshot(task_db, task_id)
    status_after = client.call("task.status", {"task_id": task_id})
    status_delta_fields = _diff_fields(
        _strip_volatile_status(status_before), _strip_volatile_status(status_after)
    )
    rec = {
        "label": label,
        "expected_code": expected_code,
        "actual_code": actual_code,
        "message": message,
        "rejected": actual_code is not None,
        "zero_db_delta": canon(before) == canon(after),
        "zero_status_drift": status_delta_fields == [],
        "status_delta_fields": status_delta_fields,
        "volatile_status_fields": ["governance.source.evaluated_at"],
        "db_digest_before": digest(before),
        "db_digest_after": digest(after),
        "code_matches": actual_code == expected_code,
    }
    if canon(before) != canon(after):
        rec["db_before"] = before
        rec["db_after"] = after
    RESULTS.append(rec)
    print("REJECT", label, json.dumps({k: rec[k] for k in ("expected_code", "actual_code", "rejected", "zero_db_delta", "zero_status_drift", "status_delta_fields", "code_matches")}, ensure_ascii=False), flush=True)
    return rec


def build_stepful_to_review_pass(env, task_id, tag):
    client = env["client"]
    evidence_rel = f"evidence/b5a/{tag}.md"
    ev_hash = write_evidence(env["ws_root"], evidence_rel, b"b5a roundtrip evidence\n")
    created = client.call("task.create", {
        "task_id": task_id,
        "title": f"b5a-{tag}",
        "steps": [{"action": "实现", "target_file": "f.py"}],
        "workspace_id": env["workspace_id"],
        "workspace_instance_id": env["workspace_instance_id"],
        "role_contracts": CHILD_ROLE_CONTRACTS,
        "identity_policy": "legacy_identity_v1",
    })
    proj = created["governance_projection"]
    reviewer_rc = next(rc for rc in proj["role_contracts"] if rc["role"] == "reviewer")
    claim = client.call("task.claim", {
        "task_id": task_id,
        "agent_session_id": "sess-b5a-impl",
        "identity": IMPL,
        "contract_claim": CHILD_ROLE_CONTRACTS[0],
    })
    step_id = claim["step_id"]
    assert step_id, claim
    report_request_id = f"req-{tag}-report-1"
    client.call("task.report", {
        "task_id": task_id,
        "summary": f"{tag} done",
        "agent_session_id": "sess-b5a-impl",
        "success": True,
        "snapshot_id": env["snapshot_id"],
        "evidence_path": evidence_rel,
        "evidence_hash": ev_hash,
        "step_id": step_id,
        "request_id": report_request_id,
        "identity": IMPL,
    })
    assert client.call("task.status", {"task_id": task_id})["status"] == "review"
    rl = client.call("lease.acquire", {
        "task_id": task_id,
        "role": "reviewer",
        "identity": REV,
        "ttl_seconds": 3600.0,
    })
    verdict = client.call("verdict.submit", {
        "task_id": task_id,
        "step_id": step_id,
        "contract_id": proj["contract_id"],
        "contract_revision": 1,
        "contract_hash": proj["contract_hash"],
        "role_contract_id": reviewer_rc["lineage_id"],
        "role_contract_revision": 1,
        "role_contract_hash": reviewer_rc["hash"],
        "snapshot_id": env["snapshot_id"],
        "view_manifest_hash": "sha256:view-manifest-b5a",
        "request_id": f"req-{tag}-verdict-1",
        "phase": "blind_first_pass",
        "overall": "pass",
        "attestation": "independent review completed",
        "clause_results": [],
        "findings": [],
        "identity": REV,
        "lease_token": rl["token"],
        "fencing_counter": rl["fencing_counter"],
    })
    assert verdict.get("verdict_id"), verdict
    al = client.call("lease.acquire", {
        "task_id": task_id,
        "role": "adjudicator",
        "identity": ADJ,
        "ttl_seconds": 3600.0,
    })
    return {
        "step_id": step_id,
        "report_request_id": report_request_id,
        "evidence_rel": evidence_rel,
        "evidence_hash": ev_hash,
        "reviewer_lease": rl,
        "adjudicator_lease": al,
        "proj": proj,
    }


def main():
    print("daemon_bin:", DAEMON, "sha256:", hashlib.sha256(open(DAEMON, "rb").read()).hexdigest(), flush=True)
    print("find_daemon_binary ->", find_daemon_binary(), flush=True)
    tmp = tempfile.mkdtemp(prefix="cw_b5a_roundtrip_")
    ws_root = os.path.join(tmp, "ws_root")
    proc = None
    try:
        client, _inst, _endpoint, proc = setup_w3_client(tmp, ws_root, ws_id=1)
        assert client is not None, "isolated daemon setup unavailable"
        task_db = os.path.join(tmp, "task.db")
        reg = client.call("workspace.register", {
            "name": "b5a-roundtrip-ws",
            "client_view_root": ws_root,
            "description": "b5a isolated roundtrip",
        })
        ws_id = reg["workspace_id"]
        ws_inst = reg["workspace_instance_id"]
        seed_cli_task_authority(task_db, ws_id, "b5a-roundtrip-ws", ws_root, ws_inst)
        seed_cli_task_agent(task_db, "agent-b5a-impl", session_id="sess-b5a-impl", role="executor")
        cg_db = os.path.join(tmp, "userhome", ".callwarden", "callwarden.db")
        published = client.call("snapshot.publish", {
            "workspace_instance_id": ws_inst,
            "db_path": cg_db,
        })
        snapshot_id = published.get("snapshot_id")
        assert snapshot_id, published
        env = {
            "client": client,
            "task_db": task_db,
            "ws_root": ws_root,
            "workspace_id": ws_id,
            "workspace_instance_id": ws_inst,
            "snapshot_id": snapshot_id,
        }

        # ---------------- Task 1: stepful reviewer_pass -> adjudicator_accepted arms ----------------
        t1 = "T-B5A-RT-STEPFUL-1"
        c1 = build_stepful_to_review_pass(env, t1, "rt1")
        step_id = c1["step_id"]
        rl = c1["reviewer_lease"]
        al = c1["adjudicator_lease"]
        vp = client.call("task.handoff", {
            "task_id": t1, "from_role": "reviewer", "outcome": "reviewer_pass",
            "next_role": "adjudicator", "next_action": "adjudicate",
            "reason": "rt1 reviewer pass", "independence_requirement": "required",
            "request_id": "req-rt1-vp-1", "step_id": step_id,
            "report_request_id": c1["report_request_id"],
            "evidence_path": c1["evidence_rel"], "evidence_hash": c1["evidence_hash"],
            "identity": REV,
            "lease_token": rl["token"], "fencing_counter": rl["fencing_counter"],
        })
        assert vp["replayed"] is False, vp

        base_accept = {
            "task_id": t1, "from_role": "adjudicator", "outcome": "adjudicator_accepted",
            "next_role": "complete", "next_action": "complete_task",
            "reason": "rt1 accepted", "independence_requirement": "not_applicable",
            "request_id": "req-rt1-aa-null", "step_id": None,
            "report_request_id": c1["report_request_id"],
            "evidence_path": c1["evidence_rel"], "evidence_hash": c1["evidence_hash"],
            "identity": ADJ,
            "lease_token": al["token"], "fencing_counter": al["fencing_counter"],
        }
        # N1: stepful + null step_id
        expect_reject(client, task_db, t1, dict(base_accept), "E_HANDOFF_STEP_REQUIRED", "N1_stepful_accepted_null_step")
        # N2: stepful + bogus step_id
        n2 = dict(base_accept)
        n2["request_id"] = "req-rt1-aa-fake-step"
        n2["step_id"] = "S-FAKE-STEP"
        expect_reject(client, task_db, t1, n2, "E_HANDOFF_STEP_REQUIRED", "N2_stepful_accepted_bogus_step")
        # N3: wrong role identity (reviewer identity submitting adjudicator_accepted)
        n3 = dict(base_accept)
        n3["request_id"] = "req-rt1-aa-wrong-role"
        n3["step_id"] = step_id
        n3["identity"] = REV
        n3["lease_token"] = rl["token"]
        n3["fencing_counter"] = rl["fencing_counter"]
        expect_reject(client, task_db, t1, n3, "E_HANDOFF_ROLE_IDENTITY_MISMATCH", "N3_accepted_wrong_role_identity")
        # N4: stale fencing counter
        n4 = dict(base_accept)
        n4["request_id"] = "req-rt1-aa-stale-fencing"
        n4["step_id"] = step_id
        n4["fencing_counter"] = max(0, al["fencing_counter"] - 1)
        expect_reject(client, task_db, t1, n4, "E_LEASE_FENCING_STALE", "N4_accepted_stale_fencing")
        # N5: foreign lease token (reviewer scope token with adjudicator identity)
        n5 = dict(base_accept)
        n5["request_id"] = "req-rt1-aa-foreign-token"
        n5["step_id"] = step_id
        n5["lease_token"] = rl["token"]
        n5["fencing_counter"] = al["fencing_counter"]
        rec5 = expect_reject(client, task_db, t1, n5, "E_LEASE_TOKEN_MISMATCH", "N5_accepted_foreign_lease_token")
        if not rec5["actual_code"].startswith("E_LEASE_"):
            rec5["note"] = "actual code prefix E_LEASE_ not matched; recorded for review"

        # P1: stepful + real step accepted
        p1 = dict(base_accept)
        p1["request_id"] = "req-rt1-aa-real-step"
        p1["step_id"] = step_id
        accepted = client.call("task.handoff", p1)
        RESULTS.append({
            "label": "P1_stepful_accepted_real_step",
            "ok": True,
            "replayed": accepted.get("replayed"),
            "status": accepted.get("status"),
            "remediation_step_id": accepted.get("remediation_step_id"),
        })
        print("POS P1", json.dumps(accepted, ensure_ascii=False, default=str)[:600], flush=True)

        # P2: ledger-level replay (different outer HTTP envelope id, same business
        # request_id + payload) -> replayed=true, original event_id, zero new events
        before_replay = db_snapshot(task_db, t1)
        replay = client.call("task.handoff", dict(p1), request_id="env-b5a-replay-2")
        after_replay = db_snapshot(task_db, t1)
        RESULTS.append({
            "label": "P2_stepful_accepted_replay",
            "replayed": replay.get("replayed"),
            "status": replay.get("status"),
            "event_id": replay.get("event_id"),
            "original_event_id": accepted.get("event_id"),
            "same_event_id": replay.get("event_id") == accepted.get("event_id"),
            "same_status": replay.get("status") == accepted.get("status"),
            "zero_db_delta_on_replay": canon(before_replay) == canon(after_replay),
            "db_digest_before": digest(before_replay),
            "db_digest_after": digest(after_replay),
        })
        print("REPLAY P2", json.dumps(replay, ensure_ascii=False, default=str)[:600], flush=True)

        # ---------------- Task 2: stepful reviewer_pass null guard + returned null mismatch ----------------
        t2 = "T-B5A-RT-STEPFUL-2"
        c2 = build_stepful_to_review_pass(env, t2, "rt2")
        step2 = c2["step_id"]
        rl2 = c2["reviewer_lease"]
        al2 = c2["adjudicator_lease"]
        # R1: reviewer_pass step_id=null on stepful task (existing branch regression)
        r1 = {
            "task_id": t2, "from_role": "reviewer", "outcome": "reviewer_pass",
            "next_role": "adjudicator", "next_action": "adjudicate",
            "reason": "rt2 reviewer pass null step", "independence_requirement": "required",
            "request_id": "req-rt2-vp-null", "step_id": None,
            "report_request_id": c2["report_request_id"],
            "evidence_path": c2["evidence_rel"], "evidence_hash": c2["evidence_hash"],
            "identity": REV,
            "lease_token": rl2["token"], "fencing_counter": rl2["fencing_counter"],
        }
        expect_reject(client, task_db, t2, r1, "E_HANDOFF_STEP_REQUIRED", "R1_stepful_reviewer_pass_null_step")
        # R2: reviewer_pass real step
        r2 = dict(r1)
        r2["request_id"] = "req-rt2-vp-1"
        r2["step_id"] = step2
        vp2 = client.call("task.handoff", r2)
        RESULTS.append({
            "label": "R2_stepful_reviewer_pass_real_step",
            "ok": True,
            "replayed": vp2.get("replayed"),
            "status": vp2.get("status"),
        })
        print("POS R2", json.dumps(vp2, ensure_ascii=False, default=str)[:600], flush=True)
        # N6: adjudicator_returned step_id=null referencing step verdict -> E_REMEDIATION_VERDICT_STEP_MISMATCH
        n6 = {
            "task_id": t2, "from_role": "adjudicator", "outcome": "adjudicator_returned",
            "next_role": "executor", "next_action": "fix",
            "reason": "rt2 returned null step", "independence_requirement": "not_required",
            "request_id": "req-rt2-return-null", "step_id": None,
            "report_request_id": c2["report_request_id"],
            "evidence_path": c2["evidence_rel"], "evidence_hash": c2["evidence_hash"],
            "identity": ADJ,
            "lease_token": al2["token"], "fencing_counter": al2["fencing_counter"],
        }
        expect_reject(client, task_db, t2, n6, "E_REMEDIATION_VERDICT_STEP_MISMATCH", "N6_stepful_returned_null_step")
        # P3: adjudicator_returned real step -> ok + fix_defect created
        p3 = dict(n6)
        p3["request_id"] = "req-rt2-return-real"
        p3["step_id"] = step2
        returned = client.call("task.handoff", p3)
        RESULTS.append({
            "label": "P3_stepful_returned_real_step",
            "ok": True,
            "replayed": returned.get("replayed"),
            "status": returned.get("status"),
            "remediation_step_id": returned.get("remediation_step_id"),
        })
        print("POS P3", json.dumps(returned, ensure_ascii=False, default=str)[:600], flush=True)

        out = {
            "schema": "b5a-real-daemon-roundtrip/v1",
            "daemon_binary": DAEMON,
            "daemon_sha256": hashlib.sha256(open(DAEMON, "rb").read()).hexdigest(),
            "isolation": {
                "data_root": tmp,
                "userprofile_redirected": True,
                "shared_daemon_contacted": False,
                "snapshot_id": snapshot_id,
            },
            "results": RESULTS,
        }
        out_path = os.path.join(EVID, "logs", "40_daemon_roundtrip_results_r2.json")
        with open(out_path, "w", encoding="utf-8") as f:
            json.dump(out, f, ensure_ascii=False, indent=2, default=str)
        print("RESULTS_WRITTEN:", out_path, flush=True)
        strict_ok = True
        for r in RESULTS:
            lbl = r["label"]
            if lbl.startswith("N") or lbl.startswith("R1"):
                if not (r.get("rejected") and r.get("zero_db_delta") and r.get("zero_status_drift") and r.get("code_matches")):
                    strict_ok = False
            if lbl == "P1_stepful_accepted_real_step":
                if not (r.get("replayed") is False and r.get("status") == "review"):
                    strict_ok = False
            if lbl == "P2_stepful_accepted_replay":
                if not (r.get("replayed") is True and r.get("same_event_id") and r.get("same_status") and r.get("zero_db_delta_on_replay")):
                    strict_ok = False
            if lbl in ("R2_stepful_reviewer_pass_real_step", "P3_stepful_returned_real_step"):
                if not r.get("ok"):
                    strict_ok = False
        print("STRICT_OK:", strict_ok, flush=True)
        return 0 if strict_ok else 1
    finally:
        if proc is not None and proc.poll() is None:
            proc.terminate()
            try:
                proc.wait(timeout=10)
            except Exception:
                proc.kill()
        shutil.rmtree(tmp, ignore_errors=True)
        restore_w3_env()


if __name__ == "__main__":
    raise SystemExit(main())
