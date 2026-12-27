"""A7 Adjudicator protected apply/close (r3) — single controlled process.

Outer lease scope = reviewer (daemon authorization.lease_role for adjudication),
inner identity.role = adjudicator (this agent's registered identity). The CLI
generic lease wrapper fills identity.role from --role and therefore cannot
express this split; this script calls the daemon lease.acquire / task.apply /
task.close / lease.release RPCs directly, keeping all protection on.

Sequence: recheck -> lease.acquire(reviewer scope) -> task.apply -> readback
(applied_pending_close) -> task.close -> readback (closed/completed) ->
lease.release -> final readback.

The raw token stays in this process; it is never printed or persisted.
"""

import json
import subprocess
import sys
from pathlib import Path

sys.path.insert(0, r"C:\git_work")
from callwarden.server.daemon_client import HttpDaemonRpcClient  # noqa: E402

TASK_ID = "T-1798280087759-9ebb7489"
STEP_ID = "S-1798280240379-d6738288"
WS_INST = "4baea3ff12c2ea5c"
CANONICAL = r"C:/git_work/callwarden"
EV = Path(r"C:/git_work/callwarden/evidence/A7/r3-20261226-adjudicator")

IDENTITY = {
    "agent_id": "wb-adj-a7-r1",
    "agent_instance_id": "inst-wb-adj-a7-r1-20261226",
    "session_id": "sess-wb-adj-a7-r1-20261226-r1",
    "model_id": "custom-local:Xing4.1-Preview",
    "role": "adjudicator",
    "client_id": "workbuddy-local",
    "provider": "workbuddy",
    "model_mode": "adjudicator-final-adjudication",
    "runtime_hash": "cw-adjudicator-a7-r3-20261226-v1",
}

DISPATCH_ID = "DISP-A7-20261226-R1-ADJ1"
SCOPE_ROLE = "reviewer"
ACCEPTED_HANDOFF_EVENT = "he-352af45745b2e96304e6507e"
ACCEPTED_HANDOFF_REQUEST = "rq-T-1798280087759-9ebb7489-adj-handoff-1"

PROJ_KEYS = (
    "lifecycle_status", "workflow_status", "current_role", "next_role", "next_action",
    "decision", "action", "required_role", "step_id", "review", "blocking_reasons",
)


def read_action():
    raw = subprocess.run(
        ["cw", "task", "next-action", TASK_ID, "--workspace-instance-id", WS_INST, "--json"],
        cwd=CANONICAL, capture_output=True, text=True, encoding="utf-8", errors="replace",
    )
    if raw.returncode != 0:
        raise RuntimeError(f"next-action rc={raw.returncode}: {raw.stderr[:400]} {raw.stdout[:400]}")
    return json.loads(raw.stdout)


def pick(p):
    out = {k: p.get(k) for k in PROJ_KEYS}
    out["status"] = p.get("status")
    ih = p.get("inbound_handoff") or {}
    out["inbound_handoff"] = {k: ih.get(k) for k in ("handoff_event_id", "from_role", "target_role", "outcome", "request_id")}
    return out


def sanitize(obj):
    if isinstance(obj, dict):
        return {k: sanitize(v) for k, v in obj.items() if k not in ("token", "lease_token", "raw_token")}
    if isinstance(obj, list):
        return [sanitize(x) for x in obj]
    return obj


receipt = {
    "dispatch_id": DISPATCH_ID,
    "task_id": TASK_ID,
    "step_id": STEP_ID,
    "outer_lease_scope_role": SCOPE_ROLE,
    "identity": {k: IDENTITY[k] for k in ("agent_id", "agent_instance_id", "session_id", "model_id", "role")},
    "entry_route": "direct daemon HTTP RPC lease.acquire/task.apply/task.close/lease.release (CLI generic lease wrapper cannot split outer scope role from identity.role); all protection on",
    "accepted_handoff_event": ACCEPTED_HANDOFF_EVENT,
    "accepted_handoff_request": ACCEPTED_HANDOFF_REQUEST,
}
client = HttpDaemonRpcClient()
raw_token = ""
try:
    p0 = read_action()
    receipt["projection_before"] = pick(p0)
    assert p0["lifecycle_status"] == "review" and p0["decision"] == "READY" and p0["action"] == "ADJUDICATE", p0.get("action")
    assert p0["authorization"]["lease_role"] == "reviewer", p0["authorization"]
    ih = p0.get("inbound_handoff") or {}
    assert ih.get("handoff_event_id") == ACCEPTED_HANDOFF_EVENT and ih.get("outcome") == "adjudicator_accepted", ih
    print("RECHECK:", p0["lifecycle_status"], p0["workflow_status"], p0["decision"], p0["action"], "lease_role=", p0["authorization"]["lease_role"], "accepted_handoff=", ih.get("handoff_event_id"), flush=True)

    lease = client.call("lease.acquire", {
        "task_id": TASK_ID,
        "role": SCOPE_ROLE,
        "ttl_seconds": 1800,
        "identity": IDENTITY,
        "request_id": "rq-T-1798280087759-9ebb7489-adj-lease-acquire-rcv-1",
    })
    raw_token = lease.get("token", "")
    assert raw_token, f"lease.acquire returned no token: {sorted(lease.keys())}"
    fencing = lease["fencing_counter"]
    receipt["lease_acquire"] = {k: lease.get(k) for k in ("lease_id", "role", "fencing_counter", "expires_at", "acquired_at")}
    receipt["lease_acquire"]["holder_identity_sent"] = {k: IDENTITY[k] for k in ("agent_id", "agent_instance_id", "session_id", "model_id", "role")}
    print("LEASE_ACQUIRE:", json.dumps(receipt["lease_acquire"], ensure_ascii=False), flush=True)

    apply_res = client.call("task.apply", {
        "task_id": TASK_ID,
        "lease_token": raw_token,
        "fencing_counter": fencing,
        "identity": IDENTITY,
        "request_id": "rq-T-1798280087759-9ebb7489-adj-apply-1",
    })
    receipt["apply_response"] = sanitize(apply_res)
    print("APPLY:", json.dumps(receipt["apply_response"], ensure_ascii=False)[:1000], flush=True)

    p1 = read_action()
    receipt["projection_after_apply"] = pick(p1)
    print("PROJECTION_AFTER_APPLY:", json.dumps(receipt["projection_after_apply"], ensure_ascii=False), flush=True)

    if p1.get("lifecycle_status") == "applied":
        close_res = client.call("task.close", {
            "task_id": TASK_ID,
            "lease_token": raw_token,
            "fencing_counter": fencing,
            "identity": IDENTITY,
            "request_id": "rq-T-1798280087759-9ebb7489-adj-close-1",
        })
        receipt["close_response"] = sanitize(close_res)
        print("CLOSE:", json.dumps(receipt["close_response"], ensure_ascii=False)[:1000], flush=True)
    else:
        receipt["close_response"] = {"skipped": "lifecycle_status after apply is not 'applied'", "observed": p1.get("lifecycle_status")}
        print("CLOSE_SKIPPED:", receipt["close_response"], flush=True)

    p2 = read_action()
    receipt["projection_after_close"] = pick(p2)
    print("PROJECTION_AFTER_CLOSE:", json.dumps(receipt["projection_after_close"], ensure_ascii=False), flush=True)
except Exception as exc:  # noqa: BLE001
    receipt["error"] = {"type": type(exc).__name__, "message": str(exc)[:2000]}
    print("ERROR:", receipt["error"], flush=True)
finally:
    if raw_token:
        try:
            rel = client.call("lease.release", {
                "task_id": TASK_ID,
                "role": SCOPE_ROLE,
                "token": raw_token,
                "identity": IDENTITY,
                "request_id": "rq-T-1798280087759-9ebb7489-adj-lease-release-rcv-1",
            })
            receipt["lease_release"] = sanitize(rel)
            print("LEASE_RELEASE:", json.dumps(receipt["lease_release"], ensure_ascii=False), flush=True)
        except Exception as exc:  # noqa: BLE001
            receipt["lease_release_error"] = {"type": type(exc).__name__, "message": str(exc)[:1000]}
            print("RELEASE_ERROR:", receipt["lease_release_error"], flush=True)
        try:
            p3 = read_action()
            receipt["projection_final"] = pick(p3)
            receipt["projection_final_full"] = p3
            print("PROJECTION_FINAL:", json.dumps(receipt["projection_final"], ensure_ascii=False), flush=True)
        except Exception as exc:  # noqa: BLE001
            receipt["projection_final_error"] = str(exc)[:500]

receipt["token_redaction"] = "raw lease token 仅本进程内存使用，未打印、未落盘、未写入 argv"
(EV / "a50_apply_close_receipt.json").write_text(json.dumps(receipt, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
print("RECEIPT_WRITTEN:", str(EV / "a50_apply_close_receipt.json"), flush=True)
pf = receipt.get("projection_final") or {}
ok = (
    "error" not in receipt
    and "lease_release_error" not in receipt
    and pf.get("lifecycle_status") == "closed"
    and pf.get("workflow_status") == "completed"
)
sys.exit(0 if ok else 1)
