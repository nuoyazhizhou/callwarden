"""Adjudicator 认领脚本：T-1798224762221-d28a77dc（独立裁决，全新五字段身份）。

agent.register -> lease.acquire(role=adjudicator)。token 立即落盘，
避免首轮响应丢失后重 acquire 冲突。
"""
import json
import os
import sys
from pathlib import Path

sys.path.insert(0, r"C:\git_work")
from callwarden.server.daemon_client import HttpDaemonRpcClient

TASK_ID = "T-1798224762221-d28a77dc"
AGENT_ID = "wb-adj-t1798224-r1"
INSTANCE_ID = "inst-wb-adj-t1798224-r1-20261225"
SESSION_ID = "sess-wb-adj-t1798224-r1-20261225"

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
    "model_mode": "adjudicator-independent",
    "system_fingerprint": "",
    "session_id": SESSION_ID,
    "role": "adjudicator",
    "runtime_hash": "cw-adjudicator-independent-v1",
}
register = client.call("agent.register", {
    "agent_id": AGENT_ID,
    "agent_name": "WB independent adjudicator for T-1798224762221-d28a77dc LEFTOVER5-R1",
    "capabilities": ["cw-adjudicator-independent"],
    "identity": identity,
})
lease = client.call("lease.acquire", {
    "task_id": TASK_ID,
    "role": "adjudicator",
    "ttl_seconds": 7200,
    "identity": identity,
})
raw_token = lease.get("token", "")
if not raw_token:
    raise RuntimeError(f"lease.acquire returned no raw token: {lease}")

handle = AGENT_ID
session_dir = Path(os.environ["USERPROFILE"]) / ".callwarden" / "role-sessions" / handle
session_dir.mkdir(parents=True, exist_ok=True)
(session_dir / "state.json").write_text(json.dumps({
    "role_worker_id": AGENT_ID,
    "role_instance_id": INSTANCE_ID,
    "role_session_id": SESSION_ID,
    "role": "adjudicator",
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
out = Path(__file__).resolve().parent / "claim-receipt-adjudicator.json"
out.write_text(json.dumps(receipt, ensure_ascii=False, indent=2), encoding="utf-8")
print(json.dumps(receipt, ensure_ascii=False, indent=2))
