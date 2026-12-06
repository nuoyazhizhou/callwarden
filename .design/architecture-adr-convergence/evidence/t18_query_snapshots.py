# -*- coding: utf-8 -*-
"""查任务 18 携带 snapshot_id 的近期事件（report 的 review_input_snapshot 溯源用）。"""
import json
import os
import sqlite3

conn = sqlite3.connect(
    f"file:{os.path.expanduser('~/.callwarden/governance.db')}?mode=ro", uri=True
)
conn.row_factory = sqlite3.Row
rows = conn.execute(
    "SELECT event_id, from_status, to_status, step_id, snapshot_id "
    "FROM task_events "
    "WHERE task_id = ? AND IFNULL(snapshot_id,'') != '' "
    "ORDER BY monotonic_seq DESC LIMIT 8",
    ("T-1796110611001-a2144a64",),
).fetchall()
print(json.dumps([dict(r) for r in rows], ensure_ascii=False, indent=1, default=str))
conn.close()
