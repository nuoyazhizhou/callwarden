# -*- coding: utf-8 -*-
"""查任务 19 全部 task_events（step/report/handoff 事件 request_id）。"""
import json
import sqlite3

TASK_ID = "T-1796110677931-37641a54"
GOV = r"C:\Users\wanpi\.callwarden\governance.db"

conn = sqlite3.connect(f"file:{GOV}?mode=ro", uri=True)
conn.row_factory = sqlite3.Row
rows = conn.execute(
    "SELECT event_id, step_id, reason_code, role, request_id, evidence_path, "
    "from_status, to_status FROM task_events WHERE task_id=? "
    "ORDER BY monotonic_seq", (TASK_ID,)).fetchall()
for r in rows:
    print(json.dumps(dict(r), ensure_ascii=False, default=str)[:320])
conn.close()
