# -*- coding: utf-8 -*-
"""只读查询任务 steps 与 verdict 事件状态（governance.db）。"""
import json
import os
import sqlite3
import sys

TASK_ID = sys.argv[1] if len(sys.argv) > 1 else "T-1796108999469-6b442af4-sub-2"
DB = os.path.expanduser("~/.callwarden/governance.db")

conn = sqlite3.connect(f"file:{DB}?mode=ro", uri=True)
conn.row_factory = sqlite3.Row
steps = conn.execute(
    "SELECT id, step_index, action, status, result FROM task_steps "
    "WHERE task_id = ? ORDER BY step_index",
    (TASK_ID,),
).fetchall()
verdicts = conn.execute(
    "SELECT verdict_id, task_id, step_id, overall, phase, snapshot_id, submitted_at "
    "FROM task_verdict_events WHERE task_id = ? ORDER BY submitted_at",
    (TASK_ID,),
).fetchall()
events = conn.execute(
    "SELECT event_id, from_status, to_status, reason_code, step_id, snapshot_id, "
    "authoritative_timestamp FROM task_events "
    "WHERE task_id = ? ORDER BY monotonic_seq DESC LIMIT 12",
    (TASK_ID,),
).fetchall()
conn.close()
print(json.dumps({
    "task_id": TASK_ID,
    "steps": [dict(r) for r in steps],
    "verdicts": [dict(r) for r in verdicts],
    "recent_events": [dict(r) for r in events],
}, ensure_ascii=False, indent=1, default=str))
