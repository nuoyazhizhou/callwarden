# -*- coding: utf-8 -*-
"""查任务 19 的 reviewer role contract revision hash。"""
import json
import os
import sqlite3

conn = sqlite3.connect(
    f"file:{os.path.expanduser('~/.callwarden/governance.db')}?mode=ro", uri=True
)
conn.row_factory = sqlite3.Row
rows = conn.execute(
    "SELECT role_contract_revision_id, revision, role_contract_hash "
    "FROM role_contract_revisions WHERE role_contract_lineage_id = ? "
    "ORDER BY revision DESC",
    ("rcl-T-1796110677931-37641a54-reviewer",),
).fetchall()
conn.close()
print(json.dumps([dict(r) for r in rows], ensure_ascii=False, indent=1, default=str))
