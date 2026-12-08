#!/usr/bin/env python3
"""查看 B1 任务事件序列（复刻 executor report 流程用）。"""
from __future__ import annotations

import json
import sys

sys.path.insert(0, "C:/git_work")

from callwarden.server.daemon_client import HttpDaemonRpcClient  # noqa: E402

c = HttpDaemonRpcClient()
ev = c.call("task.events", {"task_id": "T-1796716956556-75774dc0", "limit": 100})
for e in ev.get("events", []):
    print(e.get("event_id"), "|", e.get("from_status"), "->", e.get("to_status"),
          "|", e.get("reason_code"), "|", e.get("role"), "|",
          "snap:", e.get("snapshot_id"), "|",
          (e.get("reason") or "")[:110].replace("\n", " "))
