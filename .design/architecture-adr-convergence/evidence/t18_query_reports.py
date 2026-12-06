# -*- coding: utf-8 -*-
"""查 reports 表任务 18 最近持久化的 report_request_id。"""
import json
import os
import sqlite3

conn = sqlite3.connect(
    f"file:{os.path.expanduser('~/.callwarden/governance.db')}?mode=ro", uri=True
)
conn.row_factory = sqlite3.Row
tables = [r[0] for r in conn.execute(
    "SELECT name FROM sqlite_master WHERE type='table' AND name LIKE '%report%'"
).fetchall()]
out = {"report_tables": tables}
for t in tables:
    cols = [r[1] for r in conn.execute(f"PRAGMA table_info({t})").fetchall()]
    out[t] = {"columns": cols}
    if "task_id" in cols:
        rows = conn.execute(
            f"SELECT * FROM {t} WHERE task_id = ? "
            "ORDER BY rowid DESC LIMIT 3",
            ("T-1796110611001-a2144a64",),
        ).fetchall()
        out[t]["rows"] = [dict(r) for r in rows]
conn.close()
print(json.dumps(out, ensure_ascii=False, indent=1, default=str))
