# -*- coding: utf-8 -*-
"""查 CG-A3 reviewer role contract hash。"""
import os
import sqlite3

conn = sqlite3.connect(
    f"file:{os.path.expanduser('~/.callwarden/governance.db')}?mode=ro", uri=True
)
rows = conn.execute(
    "SELECT role_contract_revision_id, revision, role_contract_hash "
    "FROM role_contract_revisions WHERE role_contract_lineage_id = ?",
    ("rcl-T-1796108999469-6b442af4-sub-3-reviewer",),
).fetchall()
for r in rows:
    print(r)
conn.close()
