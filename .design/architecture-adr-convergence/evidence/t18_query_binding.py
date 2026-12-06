# -*- coding: utf-8 -*-
"""查任务 18 的 workspace binding 与 reconciliation alias。"""
import json
import os
import sqlite3

conn = sqlite3.connect(
    f"file:{os.path.expanduser('~/.callwarden/governance.db')}?mode=ro", uri=True
)
conn.row_factory = sqlite3.Row
TASK_ID = "T-1796110611001-a2144a64"
bindings = conn.execute(
    "SELECT b.*, c.workspace_instance_id AS capture_instance_id "
    "FROM task_workspace_bindings b "
    "LEFT JOIN workspace_authority_captures c "
    "ON c.workspace_capture_id = b.workspace_capture_id "
    "WHERE b.task_id = ?",
    (TASK_ID,),
).fetchall()
aliases = conn.execute(
    "SELECT task_db_instance_id, registry_instance_id, reconciliation_status "
    "FROM workspace_reconciliation_aliases ORDER BY rowid DESC LIMIT 20"
).fetchall()
conn.close()
print(json.dumps({
    "bindings": [dict(r) for r in bindings],
    "aliases": [dict(r) for r in aliases],
}, ensure_ascii=False, indent=1, default=str))
