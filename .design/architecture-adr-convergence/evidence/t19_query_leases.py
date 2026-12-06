# -*- coding: utf-8 -*-
"""查 governance.db 租约表结构与活跃租约。"""
import json
import os
import sqlite3

conn = sqlite3.connect(
    f"file:{os.path.expanduser('~/.callwarden/governance.db')}?mode=ro", uri=True
)
conn.row_factory = sqlite3.Row
tables = [r[0] for r in conn.execute(
    "SELECT name FROM sqlite_master WHERE type='table' AND name LIKE '%lease%'"
).fetchall()]
print("tables:", tables)
for t in tables:
    cols = [r[1] for r in conn.execute(f"PRAGMA table_info({t})").fetchall()]
    print(t, "cols:", cols)
    try:
        rows = conn.execute(f"SELECT * FROM {t} ORDER BY rowid DESC LIMIT 5").fetchall()
        for r in rows:
            print(json.dumps(dict(r), ensure_ascii=False, default=str)[:500])
    except Exception as exc:  # noqa: BLE001
        print("query failed:", exc)
conn.close()
