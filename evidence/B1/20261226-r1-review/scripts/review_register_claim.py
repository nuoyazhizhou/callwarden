"""T-1798280087755-42563be8 reviewer 注册/租约/领取脚本（b1-reviewer，独立五字段身份）。

按 role-protocol：agent.register -> lease.acquire(role=reviewer) -> task.claim。
contract_claim 与 Role Contract rcr-T-1798280087755-42563be8-reviewer-r1 逐字一致
（skill_id="none"、skill_version=""、prompt_hash 取 daemon 读回值）。
"""
import json
import os
import sys
from pathlib import Path

sys.path.insert(0, r"C:\git_work")
from callwarden.server.daemon_client import HttpDaemonRpcClient
from callwarden.server.daemon_protocol import DaemonRemoteError

TASK_ID = "T-1798280087755-42563be8"
STEP_ID = "S-1798280238201-549cf244"
AGENT_ID = "wb-rev-b1-42563be8-r1"
INSTANCE_ID = "inst-wb-rev-b1-42563be8-20261226"
SESSION_ID = "sess-wb-rev-b1-42563be8-20261226-r1"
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
    "agent_name": "WB independent reviewer b1-reviewer for T-1798280087755-42563be8",
    "capabilities": ["cw-reviewer-independent"],
    "identity": identity,
})
handle = AGENT_ID
session_dir = Path(os.environ["USERPROFILE"]) / ".callwarden" / "role-sessions" / handle
creds_path = session_dir / "credentials.bin"
try:
    lease = client.call("lease.acquire", {
        "task_id": TASK_ID,
        "role": "reviewer",
        "ttl_seconds": 7200,
        "identity": identity,
    })
except DaemonRemoteError as exc:
    if "E_LEASE_ACTIVE_EXISTS" not in str(exc):
        raise
    # 首轮已取得且未过期的租约：复用本地凭据，不重复获取
    creds = json.loads(creds_path.read_text(encoding="utf-8"))
    lease = {
        "token": creds["lease_token"],
        "fencing_counter": creds["fencing_counter"],
        "lease_id": creds.get("lease_id", ""),
        "expires_at": creds.get("expires_at", 0),
        "role": "reviewer",
        "task_id": TASK_ID,
        "reused_from_credentials": True,
    }
raw_token = lease.get("token", "")
if not raw_token:
    raise RuntimeError(f"lease.acquire returned no raw token: {lease}")
claim = None
claim_error = None
try:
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
except Exception as exc:  # 记录原始错误，不伪造 claim 成功
    claim_error = f"{type(exc).__name__}: {exc}"

handle = AGENT_ID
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
    "step_id": STEP_ID,
    "register": {k: register.get(k) for k in ("agent_id", "status", "agent_instance_id", "session_id", "role")},
    "lease": {k: lease.get(k) for k in ("lease_id", "fencing_counter", "acquired_at", "expires_at", "role", "task_id")},
    "claim": claim,
    "claim_error": claim_error,
    "role_session_handle": handle,
}
out = Path(__file__).resolve().parent / "r01_register_lease_claim.json"
out.write_text(json.dumps(receipt, ensure_ascii=False, indent=2), encoding="utf-8")
print(json.dumps(receipt, ensure_ascii=False, indent=2))
