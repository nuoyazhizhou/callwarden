# -*- coding: utf-8 -*-
"""查任务 18 的合同与 role contract（verdict.submit 需要）。"""
import json
import os
import sqlite3

conn = sqlite3.connect(
    f"file:{os.path.expanduser('~/.callwarden/governance.db')}?mode=ro", uri=True
)
conn.row_factory = sqlite3.Row
TASK_ID = "T-1796110611001-a2144a64"
tables = [r[0] for r in conn.execute(
    "SELECT name FROM sqlite_master WHERE type='table' AND (name LIKE '%contract%')"
).fetchall()]
out = {"tables": tables}
for t in tables:
    cols = [r[1] for r in conn.execute(f"PRAGMA table_info({t})").fetchall()]
    out[t] = {"columns": cols}
    idcol = "task_id" if "task_id" in cols else None
    if idcol:
        rows = conn.execute(
            f"SELECT * FROM {t} WHERE {idcol} = ? ORDER BY rowid DESC LIMIT 4",
            (TASK_ID,),
        ).fetchall()
        out[t]["rows"] = [dict(r) for r in rows]
conn.close()
print(json.dumps(out, ensure_ascii=False, indent=1, default=str))
