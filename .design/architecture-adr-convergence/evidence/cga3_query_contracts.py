# -*- coding: utf-8 -*-
"""查 CG-A3 的 role contract 与 task contract hash（governance.db 只读）。"""
import json
import os
import sqlite3

DB = os.path.expanduser("~/.callwarden/governance.db")
TASK_ID = "T-1796108999469-6b442af4-sub-3"
LINEAGE = f"rcl-{TASK_ID}-reviewer"

conn = sqlite3.connect(f"file:{DB}?mode=ro", uri=True)
conn.row_factory = sqlite3.Row
try:
    for t in ("role_contracts", "role_contract_revisions"):
        cols = [c[1] for c in conn.execute(f"PRAGMA table_info({t})")]
        print(f"== {t} cols:", cols)
        if "role_contract_lineage_id" in cols:
            rows = conn.execute(
                f"SELECT * FROM {t} WHERE role_contract_lineage_id = ?", (LINEAGE,)
            ).fetchall()
        else:
            rows = conn.execute(f"SELECT * FROM {t} LIMIT 3").fetchall()
        for r in rows:
            print(json.dumps(dict(r), ensure_ascii=False, default=str)[:800])
    print("== task_contract_revisions")
    cols = [c[1] for c in conn.execute("PRAGMA table_info(task_contract_revisions)")]
    print("cols:", cols)
    rows = conn.execute(
        "SELECT * FROM task_contract_revisions WHERE task_id = ?", (TASK_ID,)
    ).fetchall()
    for r in rows:
        print(json.dumps(dict(r), ensure_ascii=False, default=str)[:800])
finally:
    conn.close()
