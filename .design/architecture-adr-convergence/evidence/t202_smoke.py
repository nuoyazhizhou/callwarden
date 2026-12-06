# -*- coding: utf-8 -*-
"""20.2 冒烟验证：本地 Python 路径初始化 + GraphStore 恒定降级。"""
import os
import sys
import tempfile

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))

from callwarden.db import CodeGraphDB

root = tempfile.mkdtemp(prefix="t202_smoke_")
db_path = os.path.join(root, "smoke.db")
db = CodeGraphDB(db_path, workspace_root=root)

# 1. schema 版本应为 SCHEMA_VERSION（纯 Python 迁移路径）
ver = db._get_current_version()
from callwarden.db.schema import SCHEMA_VERSION
assert ver == SCHEMA_VERSION, f"version={ver}, expected {SCHEMA_VERSION}"
print(f"1. schema version OK: {ver}")

# 2. _get_graph_store 恒定返回 None
store = db._get_graph_store()
assert store is None, f"expected None, got {store!r}"
print("2. _get_graph_store returns None OK")

# 3. SQL 降级路径可用：符号查询（空库应返回空结果而非异常）
rows = db.search_symbols("nonexistent_symbol_xyz")
assert isinstance(rows, list) and len(rows) == 0, f"unexpected: {rows!r}"
print("3. SQL fallback query OK")

# 4. 辅助 schema 幂等补齐生效（抽查 role_workers / guardrail_findings.workspace_id）
cur = db.conn.execute(
    "SELECT name FROM sqlite_master WHERE type='table' AND name='role_workers'")
assert cur.fetchone(), "role_workers missing"
cur = db.conn.execute("PRAGMA table_info(workspaces)")
cols = {row[1] for row in cur.fetchall()}
assert "runtime_policy" in cols, "workspaces.runtime_policy missing"
print("4. aux schema + compat columns OK")

db.close()
print("SMOKE PASS")
