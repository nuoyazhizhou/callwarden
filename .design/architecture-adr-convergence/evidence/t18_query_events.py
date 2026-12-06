# -*- coding: utf-8 -*-
"""查任务 18 最近的 report 事件与持久化 report_request_id。"""
import json
import os
import sqlite3

conn = sqlite3.connect(
    f"file:{os.path.expanduser('~/.callwarden/governance.db')}?mode=ro", uri=True
)
conn.row_factory = sqlite3.Row
TASK_ID = "T-1796110611001-a2144a64"
events = conn.execute(
    "SELECT event_id, from_status, to_status, reason_code, step_id, snapshot_id "
    "FROM task_events "
    "WHERE task_id = ? ORDER BY monotonic_seq DESC LIMIT 8",
    (TASK_ID,),
).fetchall()
conn.close()
print(json.dumps([dict(r) for r in events], ensure_ascii=False, indent=1, default=str))
