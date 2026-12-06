# -*- coding: utf-8 -*-
"""从 registry.db / graph.db 查 workspace 当前 snapshot_id（report 溯源用）。"""
import json
import os
import sqlite3

reg = sqlite3.connect(
    f"file:{os.path.expanduser('~/.callwarden/registry.db')}?mode=ro", uri=True
)
reg.row_factory = sqlite3.Row
ws = reg.execute(
    "SELECT * FROM daemon_workspaces WHERE workspace_instance_id = ?",
    ("4baea3ff12c2ea5c",),
).fetchone()
print(json.dumps(dict(ws) if ws else None, ensure_ascii=False, indent=1, default=str))
reg.close()

gdb = os.path.expanduser("~/.callwarden/graph.db")
if os.path.exists(gdb):
    conn = sqlite3.connect(f"file:{gdb}?mode=ro", uri=True)
    conn.row_factory = sqlite3.Row
    try:
        snaps = conn.execute(
            "SELECT id, repo_id, commit_sha, created_at FROM snapshots "
            "ORDER BY id DESC LIMIT 3"
        ).fetchall()
        print(json.dumps([dict(r) for r in snaps], ensure_ascii=False, indent=1, default=str))
    except sqlite3.OperationalError as exc:
        print(f"snapshots query: {exc}")
    conn.close()
