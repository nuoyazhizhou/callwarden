"""T-1797288387879-2e7ae880 reviewer 认领脚本（独立评审官柯明察，全新五字段身份）。

按 role-protocol：agent.register -> lease.acquire(role=reviewer) -> task.claim，
contract_claim 与 Role Contract rcr-T-1797288387879-2e7ae880-reviewer-r1 逐字段一致
（skill_id=none、skill_version=""、prompt_hash 取 daemon 读回值）。
与 executor（wb-executor-t1797288-2e7a / inst-wb-executor-t1797288-2e7a-20261214 /
sess-wb-executor-t1797288-2e7a-20261214）完全不同。
"""
import json
import os
import sys
from pathlib import Path

sys.path.insert(0, r"C:\git_work")
from callwarden.server.daemon_client import HttpDaemonRpcClient

TASK_ID = "T-1797288387879-2e7ae880"
STEP_ID = "S-1797288387893-2f573434"
AGENT_ID = "wb-reviewer-t1797288-2e7a"
INSTANCE_ID = "inst-wb-reviewer-t1797288-2e7a-20261215"
SESSION_ID = "sess-wb-reviewer-t1797288-2e7a-20261215"
PROMPT_HASH = "sha256:3adafdad4369812a02376ce09782bf57f2ab192e3455ee24d7c9f51b64d90814"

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
    "agent_name": "WB independent reviewer Ke Mingcha for T-1797288387879-2e7ae880",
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

handle = "wb-reviewer-t1797288-2e7a"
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
    "role_session_handle": handle,
}
out = Path(__file__).resolve().parent / "claim-receipt.json"
out.write_text(json.dumps(receipt, ensure_ascii=False, indent=2), encoding="utf-8")
print(json.dumps(receipt, ensure_ascii=False, indent=2))
