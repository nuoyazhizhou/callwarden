# -*- coding: utf-8 -*-
"""按 ID 段查任务 19-24 任务卡（与任务 18 同期创建）。"""
import json
import os
import sqlite3

conn = sqlite3.connect(
    f"file:{os.path.expanduser('~/.callwarden/governance.db')}?mode=ro", uri=True
)
conn.row_factory = sqlite3.Row
rows = conn.execute(
    "SELECT id, title, status, parent_id FROM tasks "
    "WHERE id BETWEEN 'T-1796110611002' AND 'T-1796110620000' "
    "ORDER BY id"
).fetchall()
conn.close()
print(json.dumps([dict(r) for r in rows], ensure_ascii=False, indent=1, default=str))
