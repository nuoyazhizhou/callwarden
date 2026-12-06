# -*- coding: utf-8 -*-
"""只读查询任务 20 的 step 列表（governance.db）。"""
import json
import sqlite3

DB = r"C:\Users\wanpi\.callwarden\governance.db"
TASK_ID = "T-1796110768178-3a8e23cc"

conn = sqlite3.connect(f"file:{DB}?mode=ro", uri=True)
conn.row_factory = sqlite3.Row
cur = conn.execute(
    "SELECT * FROM task_steps WHERE task_id=? ORDER BY step_index", (TASK_ID,)
)
rows = [dict(r) for r in cur]
print(json.dumps(rows, ensure_ascii=False, indent=1, default=str))
conn.close()
