# -*- coding: utf-8 -*-
"""从 daemon registry.db 读取任务 20 绑定 workspace 的权威 snapshot_id。"""
import json
import os
import sqlite3

REG = os.path.expanduser(r"~\.callwarden\daemon\registry.db")
INSTANCE = "4baea3ff12c2ea5c"  # task_workspace_bindings 捕获的 instance

conn = sqlite3.connect(f"file:{REG}?mode=ro", uri=True)
conn.row_factory = sqlite3.Row
tables = [r[0] for r in conn.execute(
    "SELECT name FROM sqlite_master WHERE type='table' ORDER BY name")]
print("tables:", tables)

for t in tables:
    cols = [c[1] for c in conn.execute(f"PRAGMA table_info({t})")]
    if any("snapshot" in c.lower() for c in cols) or "workspace" in t.lower():
        print(f"\n=== {t} 列: {cols} ===")
        try:
            rows = conn.execute(f"SELECT * FROM {t} LIMIT 6").fetchall()
            for r in rows:
                print(json.dumps(dict(r), ensure_ascii=False, default=str)[:700])
        except sqlite3.Error as e:
            print("  查询失败:", e)
conn.close()
