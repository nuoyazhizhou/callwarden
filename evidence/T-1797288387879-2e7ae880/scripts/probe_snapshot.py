"""T-1797288387879-2e7ae880 前置探测：寻找同 workspace 最近 report 的 snapshot_id。

只读 RPC：workspace.status -> task.list(workspace_id) -> task.events。
"""
import json
import os
import sys
from pathlib import Path

sys.path.insert(0, r"C:\git_work")
from callwarden.server.daemon_client import HttpDaemonRpcClient

TASK_ID = "T-1797288387879-2e7ae880"
WORKSPACE_INSTANCE = "4baea3ff12c2ea5c"

manifest = sorted(
    (Path(os.environ["USERPROFILE"]) / ".callwarden").glob("http-daemon.*.manifest.json"),
    key=lambda p: p.stat().st_mtime,
    reverse=True,
)[0]
endpoint = json.loads(manifest.read_text(encoding="utf-8"))["endpoint"]
client = HttpDaemonRpcClient(endpoint=endpoint, verify_health=False, validate_manifest=False)

ws = client.call("workspace.status", {"workspace_instance_id": WORKSPACE_INSTANCE})
print("workspace.status:", json.dumps(ws, ensure_ascii=False))
ws_id = ws.get("task_db_workspace_id")
print("task_db_workspace_id:", ws_id)

listing = client.call("task.list", {"workspace_id": ws_id, "limit": 20})
items = listing.get("tasks") or listing.get("items") or []
print("task.list count:", len(items))
for t in items:
    print("-", t.get("task_id") or t.get("id"), t.get("status"), (t.get("title") or "")[:36])

# 对最近几个任务查 reported 事件的 snapshot_id
for t in items[:8]:
    tid = t.get("task_id") or t.get("id")
    if not tid:
        continue
    try:
        ev = client.call("task.events", {"task_id": tid, "limit": 100})
    except Exception as exc:
        print(f"  {tid}: events 查询失败 {exc}")
        continue
    events = ev.get("events") or ev.get("items") or []
    snaps = [
        (e.get("event_id"), e.get("reason_code"), e.get("snapshot_id"))
        for e in events
        if e.get("reason_code") == "reported" and e.get("snapshot_id")
    ]
    if snaps:
        print(f"  {tid}: {snaps[-3:]}")
