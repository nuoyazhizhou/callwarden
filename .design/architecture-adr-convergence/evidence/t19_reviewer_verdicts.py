# -*- coding: utf-8 -*-
"""查任务 19 已有 verdict 事件。"""
import json
import sqlite3

TASK_ID = "T-1796110677931-37641a54"
GOV = r"C:\Users\wanpi\.callwarden\governance.db"

conn = sqlite3.connect(f"file:{GOV}?mode=ro", uri=True)
conn.row_factory = sqlite3.Row
rows = conn.execute(
    "SELECT verdict_id, step_id, phase, overall, submitted_at FROM task_verdict_events "
    "WHERE task_id=? ORDER BY id", (TASK_ID,)).fetchall()
print("count:", len(rows))
for r in rows:
    print(json.dumps(dict(r), ensure_ascii=False, default=str))
conn.close()
