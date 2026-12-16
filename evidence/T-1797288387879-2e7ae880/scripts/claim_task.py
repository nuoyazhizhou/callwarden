"""T-1797288387879-2e7ae880 executor 领卡脚本（隔离会话本人注册）。

按 role-protocol：agent.register -> lease.acquire -> task.claim，
contract_claim 与 Role Contract rcl-T-1797288387879-2e7ae880-executor 逐字段一致。
凭据只落入本任务 role-sessions 目录，不回传。
"""
import json
import os
import sys
from pathlib import Path

sys.path.insert(0, r"C:\git_work")
from callwarden.server.daemon_client import HttpDaemonRpcClient

TASK_ID = "T-1797288387879-2e7ae880"
STEP_ID = "S-1797288387893-2f573434"
AGENT_ID = "wb-executor-t1797288-2e7a"
INSTANCE_ID = "inst-wb-executor-t1797288-2e7a-20261214"
SESSION_ID = "sess-wb-executor-t1797288-2e7a-20261214"
PROMPT_HASH = "sha256:bdae65f57cc8d1a632bfcdb4be80f4b7574845c2cb01f1cfc762899f481e8155"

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
    "model_mode": "executor-isolated",
    "system_fingerprint": "",
    "session_id": SESSION_ID,
    "role": "executor",
    "runtime_hash": "cw-executor-senior-engineer-v1",
}
register = client.call("agent.register", {
    "agent_id": AGENT_ID,
    "agent_name": "WB isolated executor for T-1797288387879-2e7ae880",
    "capabilities": ["cw-executor-senior-engineer"],
    "identity": identity,
})
lease = client.call("lease.acquire", {
    "task_id": TASK_ID,
    "role": "executor",
    "ttl_seconds": 7200,
    "identity": identity,
})
raw_token = lease.get("token", "")
if not raw_token:
    raise RuntimeError("lease.acquire returned no raw token")
claim = client.call("task.claim", {
    "task_id": TASK_ID,
    "agent_session_id": SESSION_ID,
    "identity": identity,
    "lease_token": raw_token,
    "fencing_counter": lease["fencing_counter"],
    "contract_claim": {
        "skill_id": "none",
        "skill_version": "",
        "prompt_hash": PROMPT_HASH,
    },
})

handle = "wb-executor-t1797288-2e7a"
session_dir = Path(os.environ["USERPROFILE"]) / ".callwarden" / "role-sessions" / handle
session_dir.mkdir(parents=True, exist_ok=True)
(session_dir / "state.json").write_text(json.dumps({
    "role_worker_id": AGENT_ID,
    "role_instance_id": INSTANCE_ID,
    "role_session_id": SESSION_ID,
    "role": "executor",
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
    "step_id": STEP_ID,
    "register": {k: register.get(k) for k in ("agent_id", "status", "agent_instance_id", "session_id", "role")},
    "lease": {k: lease.get(k) for k in ("lease_id", "fencing_counter", "acquired_at", "expires_at", "role", "task_id")},
    "claim": claim,
    "role_session_handle": handle,
}
out = Path(__file__).resolve().parent / "claim-receipt.json"
out.write_text(json.dumps(receipt, ensure_ascii=False, indent=2), encoding="utf-8")
print(json.dumps(receipt, ensure_ascii=False, indent=2))
