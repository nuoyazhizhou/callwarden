# -*- coding: utf-8 -*-
"""查任务 18（阶段 3 检查点）的 steps 与事件状态。"""
import json
import os
import sqlite3

conn = sqlite3.connect(
    f"file:{os.path.expanduser('~/.callwarden/governance.db')}?mode=ro", uri=True
)
conn.row_factory = sqlite3.Row
TASK_ID = "T-1796110611001-a2144a64"
steps = conn.execute(
    "SELECT id, step_index, action, status, result FROM task_steps "
    "WHERE task_id = ? ORDER BY step_index",
    (TASK_ID,),
).fetchall()
events = conn.execute(
    "SELECT event_id, from_status, to_status, reason_code, step_id, snapshot_id "
    "FROM task_events WHERE task_id = ? ORDER BY monotonic_seq DESC LIMIT 10",
    (TASK_ID,),
).fetchall()
conn.close()
print(json.dumps({
    "steps": [dict(r) for r in steps],
    "recent_events": [dict(r) for r in events],
}, ensure_ascii=False, indent=1, default=str))
