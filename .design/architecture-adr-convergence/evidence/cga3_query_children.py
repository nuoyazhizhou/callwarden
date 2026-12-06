# -*- coding: utf-8 -*-
"""查 A 组父任务的子任务状态（governance.db 只读）。"""
import json
import os
import sqlite3

conn = sqlite3.connect(
    f"file:{os.path.expanduser('~/.callwarden/governance.db')}?mode=ro", uri=True
)
conn.row_factory = sqlite3.Row
cols = [c[1] for c in conn.execute("PRAGMA table_info(tasks)")]
print("tasks cols:", [c for c in cols if "id" in c or "parent" in c])
rows = conn.execute(
    "SELECT id, title, status FROM tasks "
    "WHERE parent_id = ? ORDER BY id",
    ("T-1796108999469-6b442af4",),
).fetchall()
for r in rows:
    print(dict(r))
conn.close()
