# -*- coding: utf-8 -*-
"""只读核验任务 20 全部 step 状态。"""
import sqlite3

GOV = r"C:\Users\wanpi\.callwarden\governance.db"
TASK_ID = "T-1796110768178-3a8e23cc"

conn = sqlite3.connect(f"file:{GOV}?mode=ro", uri=True)
try:
    rows = conn.execute(
        "SELECT id, step_index, action, status FROM task_steps "
        "WHERE task_id = ? ORDER BY step_index", (TASK_ID,)
    ).fetchall()
    for sid, idx, action, status in rows:
        print(f"[{idx}] {sid} {status}  {action}")
finally:
    conn.close()
