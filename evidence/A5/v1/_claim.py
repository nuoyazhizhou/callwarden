"""Executor 认领脚本：T-1798254669712-9c7367bc（REQ-01 P0-1 A5 route_matrix 测试修复）。

按 role-protocol：agent.register -> lease.acquire(role=implementer) -> task.claim。
身份五元组一次性定死（agent.register 为 INSERT OR REPLACE，禁止二次变更）。
Role Contract rcr-T-1798254669712-9c7367bc-executor-r1：
  skill_id=cw-executor-senior-engineer、skill_version=1、
  prompt_hash=sha256:705520c2…（cw.aprime.executor.startup.v5，daemon bundle 读回一致）。
明文 lease token 仅写入 ~/.callwarden/role-sessions/（仓外），不落仓内证据。
"""
import json
import os
import sys
from pathlib import Path

sys.path.insert(0, r"C:\git_work")
from callwarden.server.daemon_client import HttpDaemonRpcClient

TASK_ID = "T-1798254669712-9c7367bc"
STEP_ID = "S-1798254737171-e8bebb68"
AGENT_ID = "wb-exec-t1798254-r1"
INSTANCE_ID = "inst-wb-exec-t1798254-r1-20261225"
SESSION_ID = "sess-wb-exec-t1798254-r1-20261225"
PROMPT_HASH = "sha256:705520c23d40aafb3d509b167381291daba41b06377c26871c3938d3b24efbed"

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
    "model_mode": "executor-implementer",
    "system_fingerprint": "",
    "session_id": SESSION_ID,
    "role": "executor",
    "runtime_hash": "cw-executor-implementer-v1",
}
register = client.call("agent.register", {
    "agent_id": AGENT_ID,
    "agent_name": "WB executor for T-1798254669712-9c7367bc A5 route_matrix tests",
    "capabilities": ["cw-executor-implementer"],
    "identity": identity,
})
lease = client.call("lease.acquire", {
    "task_id": TASK_ID,
    "role": "implementer",
    "ttl_seconds": 7200,
    "identity": identity,
})
raw_token = lease.get("token", "")
if not raw_token:
    raise RuntimeError(f"lease.acquire returned no raw token: {lease}")
claim = client.call("task.claim", {
    "task_id": TASK_ID,
    "agent_session_id": SESSION_ID,
    "identity": identity,
    "lease_token": raw_token,
    "fencing_counter": lease["fencing_counter"],
    "contract_claim": {
        "skill_id": "cw-executor-senior-engineer",
        "skill_version": "1",
        "prompt_hash": PROMPT_HASH,
    },
})

handle = AGENT_ID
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
    "token_storage": str(session_dir / "credentials.bin"),
}
out = Path(__file__).resolve().parent / "claim-receipt.json"
out.write_text(json.dumps(receipt, ensure_ascii=False, indent=2), encoding="utf-8")
print(json.dumps(receipt, ensure_ascii=False, indent=2))
