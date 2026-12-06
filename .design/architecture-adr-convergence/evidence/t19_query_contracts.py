# -*- coding: utf-8 -*-
"""查任务 19 的合同与 role contract（verdict.submit 需要）。"""
import json
import os
import sqlite3

conn = sqlite3.connect(
    f"file:{os.path.expanduser('~/.callwarden/governance.db')}?mode=ro", uri=True
)
conn.row_factory = sqlite3.Row
TASK_ID = "T-1796110677931-37641a54"
out = {}
for t in ["task_contract_revisions", "task_role_contracts"]:
    try:
        cols = [r[1] for r in conn.execute(f"PRAGMA table_info({t})").fetchall()]
        idcol = "task_id" if "task_id" in cols else None
        if idcol:
            rows = conn.execute(
                f"SELECT * FROM {t} WHERE {idcol} = ? ORDER BY rowid DESC LIMIT 6",
                (TASK_ID,),
            ).fetchall()
            out[t] = {"columns": cols, "rows": [dict(r) for r in rows]}
    except Exception as e:  # noqa: BLE001
        out[t] = {"error": str(e)}
conn.close()
print(json.dumps(out, ensure_ascii=False, indent=1, default=str))
