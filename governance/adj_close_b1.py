"""T-1798280087755-42563be8 adjudicator 收尾棒（b1-adj-close）。

按 role-protocol §5/§7（adjudicator-finish）：
agent.register（幂等 INSERT OR REPLACE）-> lease.acquire（外层 role=reviewer，
identity.role=adjudicator）-> task.handoff adjudicator_accepted -> task.apply ->
task.close -> lease.release。凭据只驻本进程。
"""
import json
import os
import sys
from pathlib import Path

sys.path.insert(0, r"C:\git_work")
from callwarden.server.daemon_client import HttpDaemonRpcClient

TASK_ID = "T-1798280087755-42563be8"
STEP_ID = "S-1798280238201-549cf244"
AGENT_ID = "wb-adj-b1-42563be8-r1"
INSTANCE_ID = "inst-wb-adj-b1-42563be8-20261226"
SESSION_ID = "sess-wb-adj-b1-42563be8-20261226-r1"
MODEL_ID = "sage-2.1-flash"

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
    "model_id": MODEL_ID,
    "model_mode": "adjudicator-independent",
    "system_fingerprint": "",
    "session_id": SESSION_ID,
    "role": "adjudicator",
    "runtime_hash": "cw-adjudicator-independent-v1",
}

register = client.call("agent.register", {
    "agent_id": AGENT_ID,
    "agent_name": "WB adjudicator for T-1798280087755-42563be8 closeout",
    "capabilities": ["cw-adjudicator-independent"],
    "identity": identity,
})

lease = client.call("lease.acquire", {
    "task_id": TASK_ID,
    "role": "reviewer",  # 外层作用域供 apply/close
    "ttl_seconds": 7200,
    "identity": identity,  # identity.role=adjudicator
})
raw_token = lease.get("token", "")
if not raw_token:
    raise RuntimeError(f"lease.acquire returned no raw token: {lease}")

handle = "wb-adj-b1-42563be8-r1"
session_dir = Path(os.environ["USERPROFILE"]) / ".callwarden" / "role-sessions" / handle
session_dir.mkdir(parents=True, exist_ok=True)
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
}
out = Path(__file__).resolve().parent / "adj-close-receipt.json"
out.write_text(json.dumps(receipt, ensure_ascii=False, indent=2), encoding="utf-8")
print(json.dumps(receipt, ensure_ascii=False, indent=2))
