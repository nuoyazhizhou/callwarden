"""补跑 lease.release（带 role 参数）+ task.status 复读。"""
import json
import os
import sys
from pathlib import Path

sys.path.insert(0, r"C:\git_work")
from callwarden.server.daemon_client import HttpDaemonRpcClient

TASK_ID = "T-1797288387879-2e7ae880"
AGENT_ID = "wb-reviewer-t1797288-2e7a"
INSTANCE_ID = "inst-wb-reviewer-t1797288-2e7a-20261215"
SESSION_ID = "sess-wb-reviewer-t1797288-2e7a-20261215"

manifest = sorted(
    (Path(os.environ["USERPROFILE"]) / ".callwarden").glob("http-daemon.*.manifest.json"),
    key=lambda p: p.stat().st_mtime,
    reverse=True,
)[0]
endpoint = json.loads(manifest.read_text(encoding="utf-8"))["endpoint"]
client = HttpDaemonRpcClient(endpoint=endpoint, verify_health=False, validate_manifest=False)

session_dir = Path(os.environ["USERPROFILE"]) / ".callwarden" / "role-sessions" / AGENT_ID
credentials = json.loads((session_dir / "credentials.bin").read_text(encoding="utf-8"))

identity = {
    "agent_id": AGENT_ID,
    "agent_instance_id": INSTANCE_ID,
    "client_id": "workbuddy-local",
    "provider": "workbuddy",
    "model_id": "sage-2.1-flash",
    "model_mode": "reviewer-independent",
    "system_fingerprint": "",
    "session_id": SESSION_ID,
    "role": "reviewer",
    "runtime_hash": "cw-reviewer-independent-v1",
}

release = client.call("lease.release", {
    "task_id": TASK_ID,
    "role": "reviewer",
    "token": credentials["lease_token"],
    "identity": identity,
})
print("lease.release ok:", {k: release.get(k) for k in ("status", "fencing_counter", "released_at", "lease_id")})

final_status = client.call("task.status", {"task_id": TASK_ID})
proj = final_status.get("governance", {})
print("final projection:", json.dumps({
    "lifecycle_status": final_status.get("lifecycle_status"),
    "workflow_status": final_status.get("workflow_status"),
    "decision": proj.get("decision"),
    "action": proj.get("action"),
    "required_role": proj.get("required_role"),
    "next_role": proj.get("next_role"),
    "next_action": proj.get("next_action"),
    "review": proj.get("review"),
}, ensure_ascii=False))

# 更新回执
receipt_path = Path(__file__).resolve().parent / "reviewer-governance-receipt.json"
receipt = json.loads(receipt_path.read_text(encoding="utf-8"))
receipt["lease_release"] = release
receipt["final_task_status"] = final_status
receipt_path.write_text(json.dumps(receipt, ensure_ascii=False, indent=2), encoding="utf-8")
print("receipt updated:", receipt_path)
