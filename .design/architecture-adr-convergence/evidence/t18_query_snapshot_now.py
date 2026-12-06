# -*- coding: utf-8 -*-
"""查 daemon 实际使用的 registry（~/.callwarden/daemon/registry.db）当前 snapshot_id。"""
import json
import os
import sqlite3

path = os.path.expanduser("~/.callwarden/daemon/registry.db")
conn = sqlite3.connect(f"file:{path}?mode=ro", uri=True)
conn.row_factory = sqlite3.Row
rows = conn.execute(
    "SELECT * FROM daemon_workspaces WHERE workspace_instance_id='4baea3ff12c2ea5c'"
).fetchall()
conn.close()
print(json.dumps([dict(r) for r in rows], ensure_ascii=False, indent=1, default=str))
