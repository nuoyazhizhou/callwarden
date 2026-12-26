"""Reviewer 认领脚本：T-1798224762221-d28a77dc（独立评审，全新五字段身份）。

按 role-protocol：agent.register -> lease.acquire(role=reviewer) -> task.claim。
与 executor（wb-exec-t1798224-r1 / inst-...-20261225b / sess-...-20261225b）完全不同。
"""
import json
import os
import sys
from pathlib import Path

sys.path.insert(0, r"C:\git_work")
from callwarden.server.daemon_client import HttpDaemonRpcClient

TASK_ID = "T-1798224762221-d28a77dc"
AGENT_ID = "wb-rev-t1798224-r1"
INSTANCE_ID = "inst-wb-rev-t1798224-r1-20261225b"
SESSION_ID = "sess-wb-rev-t1798224-r1-20261225b"
PROMPT_HASH = "sha256:04a5f1f91eaef03b6b0fd4301c918ccdedf24af1ea7b15eb5e24062f3195d0c3"

manifest = sorted(
    (Path(os.environ["USERPROFILE"]) / ".callwarden").glob("http-daemon.*.manifest.json"),
    key=lambda p: p.stat().st_mtime,
    reverse=True,
)[0]
endpoint = json.loads(manifest.read_text(encoding="utf-8"))["endpoint"]
client = HttpDaemonRpcClient(endpoint=endpoint, verify_health=False, validate_manifest=False)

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
register = client.call("agent.register", {
    "agent_id": AGENT_ID,
    "agent_name": "WB independent reviewer for T-1798224762221-d28a77dc LEFTOVER5-R1",
    "capabilities": ["cw-reviewer-independent"],
    "identity": identity,
})
lease = client.call("lease.acquire", {
    "task_id": TASK_ID,
    "role": "reviewer",
    "ttl_seconds": 7200,
    "identity": identity,
})
raw_token = lease.get("token", "")
if not raw_token:
    raise RuntimeError(f"lease.acquire returned no raw token: {lease}")
# 任务已由末步 report 自动推进 review 状态（task.claim 会报 task_conflict），
# reviewer 按 A′ 环直接 lease.acquire -> get_role_view -> verdict.submit。

handle = "wb-rev-t1798224-r1"
session_dir = Path(os.environ["USERPROFILE"]) / ".callwarden" / "role-sessions" / handle
session_dir.mkdir(parents=True, exist_ok=True)
(session_dir / "state.json").write_text(json.dumps({
    "role_worker_id": AGENT_ID,
    "role_instance_id": INSTANCE_ID,
    "role_session_id": SESSION_ID,
    "role": "reviewer",
    "task_id": TASK_ID,
    "endpoint": endpoint,
    "credential_storage": "credentials.bin",
}, ensure_ascii=False, indent=2), encoding="utf-8")
(session_dir / "credentials.bin").write_text(json.dumps({
    "lease_token": raw_token,
    "fencing_counter": lease["fencing_counter"],
    "lease_id": lease.get("lease_id", ""),
    "expires_at": lease.get("expires_at", 0),
}, ensure_ascii=False), encoding="utf-8")

receipt = {
    "task_id": TASK_ID,
    "register": {k: register.get(k) for k in ("agent_id", "status", "agent_instance_id", "session_id", "role")},
    "lease": {k: lease.get(k) for k in ("lease_id", "fencing_counter", "acquired_at", "expires_at", "role", "task_id")},
    "role_session_handle": handle,
}
out = Path(__file__).resolve().parent / "claim-receipt-reviewer.json"
out.write_text(json.dumps(receipt, ensure_ascii=False, indent=2), encoding="utf-8")
print(json.dumps(receipt, ensure_ascii=False, indent=2))
