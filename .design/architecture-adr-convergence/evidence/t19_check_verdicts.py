# -*- coding: utf-8 -*-
"""任务 19 verdict 持久化核验（只读）：task_verdict_events 表。"""
import json
import os
import sqlite3

conn = sqlite3.connect(
    f"file:{os.path.expanduser('~/.callwarden/governance.db')}?mode=ro", uri=True
)
conn.row_factory = sqlite3.Row
TASK_ID = "T-1796110677931-37641a54"

tables = [r[0] for r in conn.execute("SELECT name FROM sqlite_master WHERE type='table'")]
out = {"tables_with_verdict": [t for t in tables if "verdict" in t]}
for t in out["tables_with_verdict"]:
    cols = [r[1] for r in conn.execute(f"PRAGMA table_info({t})")]
    out[t] = {"cols": cols}
    if "task_id" in cols:
        order_col = "event_id" if "event_id" else cols[0]
        rows = conn.execute(f"SELECT * FROM {t} WHERE task_id = ?", (TASK_ID,)).fetchall()
        out[t]["rows"] = [dict(r) for r in rows]
conn.close()
print(json.dumps(out, ensure_ascii=False, indent=1, default=str))
