"""T-1797288387879-2e7ae880 executor 租约释放 + 终态回读。

handoff 已成功（见 handoff_task.py 首次运行的 daemon 侧结果）；本脚本补做
lease.release（需 role 参数）并回读任务终态与 handoff 事件留痕。
"""
import json
import os
import sys
from pathlib import Path

sys.path.insert(0, r"C:\git_work")
from callwarden.server.daemon_client import HttpDaemonRpcClient

TASK_ID = "T-1797288387879-2e7ae880"
AGENT_ID = "wb-executor-t1797288-2e7a"
INSTANCE_ID = "inst-wb-executor-t1797288-2e7a-20261214"
SESSION_ID = "sess-wb-executor-t1797288-2e7a-20261214"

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
    "model_mode": "executor-isolated",
    "system_fingerprint": "",
    "session_id": SESSION_ID,
    "role": "executor",
    "runtime_hash": "cw-executor-senior-engineer-v1",
}

release = client.call("lease.release", {
    "task_id": TASK_ID,
    "role": "executor",
    "token": credentials["lease_token"],
    "identity": identity,
})
final_status = client.call("task.status", {"task_id": TASK_ID})
events = client.call("task.events", {"task_id": TASK_ID, "limit": 50})
event_items = events.get("events") or events.get("items") or []
recent = [
    {k: e.get(k) for k in ("event_id", "reason_code", "from_status", "to_status", "request_id", "step_id")}
    for e in event_items[-8:]
]

receipt = {
    "task_id": TASK_ID,
    "lease_release": release,
    "final_task_status": final_status,
    "recent_events": recent,
}
out = Path(__file__).resolve().parent / "release-receipt.json"
out.write_text(json.dumps(receipt, ensure_ascii=False, indent=2), encoding="utf-8")
print(json.dumps(receipt, ensure_ascii=False, indent=2))
