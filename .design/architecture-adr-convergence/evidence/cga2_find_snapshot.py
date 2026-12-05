# -*- coding: utf-8 -*-
"""只读查询指定任务的 snapshot_id（governance.db task_events）。"""
import json
import os
import sqlite3
import sys

TASK_ID = sys.argv[1] if len(sys.argv) > 1 else "T-1796108999469-6b442af4-sub-2"
DB = os.path.expanduser("~/.callwarden/governance.db")

conn = sqlite3.connect(f"file:{DB}?mode=ro", uri=True)
rows = conn.execute(
    "SELECT DISTINCT snapshot_id FROM task_events "
    "WHERE task_id = ? AND snapshot_id IS NOT NULL AND snapshot_id != ''",
    (TASK_ID,),
).fetchall()
conn.close()
print(json.dumps({"task_id": TASK_ID, "snapshots": [r[0] for r in rows]}, ensure_ascii=False))
