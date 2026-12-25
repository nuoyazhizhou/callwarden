# -*- coding: utf-8 -*-
"""G4 Adjudicator 只读核验：全事件 reason_code 分布 + verdict 记录。"""
import json
import sys

for _p in (r"C:/git_work", r"C:/git_work/callwarden"):
    if _p not in sys.path:
        sys.path.insert(0, _p)

from server.daemon_client import HttpDaemonRpcClient  # noqa: E402

TASK = "T-1797907965241-611d28a2"
client = HttpDaemonRpcClient()

res = client.call("task.events", {"task_id": TASK})
events = res.get("events") or res.get("data") or res
if isinstance(events, dict):
    events = events.get("events", [])

print("total_events:", len(events))
print("reason_codes:", sorted({e.get("reason_code", "") for e in events}))
print("max_event_id:", max((e.get("event_id", 0) for e in events), default=None))

# verdict 查询：尝试若干只读方法
for method, params in [
    ("task.verdicts", {"task_id": TASK}),
    ("task.verdict.get", {"task_id": TASK, "verdict_id": "V-5ed054de3eab05bc67333281"}),
    ("collab.verdict.get", {"task_id": TASK}),
    ("task.verdict_list", {"task_id": TASK}),
]:
    try:
        r = client.call(method, params)
        print("OK", method, json.dumps(r, ensure_ascii=False, default=str)[:1500])
        break
    except Exception as exc:  # noqa: BLE001
        print("ERR", method, repr(exc)[:200])
