# -*- coding: utf-8 -*-
"""R4 Reviewer（第二棒）只读事件账本核验（不写任何治理状态）。"""
import json
import sys

for _p in (r"C:/git_work", r"C:/git_work/callwarden"):
    if _p not in sys.path:
        sys.path.insert(0, _p)

from server.daemon_client import HttpDaemonRpcClient  # noqa: E402

TASK = "T-1797389661962-e4366da8"
client = HttpDaemonRpcClient()

res = client.call("task.events", {"task_id": TASK})
events = res.get("events") or res.get("data") or res
if isinstance(events, dict):
    events = events.get("events", [])

out = []
for ev in events:
    eid = ev.get("event_id")
    if eid is not None and 25270 <= eid <= 25290:
        out.append(ev)

print(json.dumps(out, ensure_ascii=False, indent=2, default=str))
