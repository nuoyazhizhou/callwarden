# -*- coding: utf-8 -*-
"""只读查询任务 19 的 step 列表与最近 events（governance.db）。"""
import json
import sqlite3

DB = r"C:\Users\wanpi\.callwarden\governance.db"
TASK_ID = "T-1796110677931-37641a54"

conn = sqlite3.connect(f"file:{DB}?mode=ro", uri=True)
conn.row_factory = sqlite3.Row
cur = conn.execute(
    "SELECT id, step_index, action, status, result FROM task_steps "
    "WHERE task_id=? ORDER BY step_index", (TASK_ID,)
)
for r in cur:
    d = dict(r)
    result = d.pop("result") or ""
    print(json.dumps(d, ensure_ascii=False))
    if result:
        print("  result:", result[:600].replace("\n", " "))

# 租约状态
leases = conn.execute(
    "SELECT * FROM task_leases WHERE task_id=? ORDER BY id DESC LIMIT 3",
    (TASK_ID,)).fetchall()
print("\n=== 最近租约 ===")
for r in leases:
    print(json.dumps(dict(r), ensure_ascii=False, default=str)[:500])
conn.close()
