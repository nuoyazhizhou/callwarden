# -*- coding: utf-8 -*-
"""查 task_events 中 reported 事件的 request_id。"""
import json
import os
import sqlite3

conn = sqlite3.connect(
    f"file:{os.path.expanduser('~/.callwarden/governance.db')}?mode=ro", uri=True
)
conn.row_factory = sqlite3.Row
rows = conn.execute(
    "SELECT event_id, request_id, step_id, snapshot_id FROM task_events "
    "WHERE task_id = ? AND reason_code = 'reported' "
    "ORDER BY event_id DESC LIMIT 5",
    ("T-1796110611001-a2144a64",),
).fetchall()
conn.close()
print(json.dumps([dict(r) for r in rows], ensure_ascii=False, indent=1, default=str))
