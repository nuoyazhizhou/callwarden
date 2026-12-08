#!/usr/bin/env python3
"""CG-B2 precheck 补充：legacy calls 数据量 + impact/evolution/tests 对拍样本探测（只读）。"""
from __future__ import annotations

import json
import os
import sqlite3

GRAPH = os.path.expanduser("~/.callwarden/graph.db")
LEGACY = os.path.expanduser("~/.callwarden/callwarden.db")

out: dict = {}
l = sqlite3.connect(f"file:{LEGACY}?mode=ro", uri=True)
g = sqlite3.connect(f"file:{GRAPH}?mode=ro", uri=True)

# 1. legacy calls 规模（impact CSR 数据源）
out["legacy_calls"] = l.execute("SELECT COUNT(*) FROM calls").fetchone()[0]
out["legacy_calls_cross_file"] = l.execute(
    "SELECT COUNT(*) FROM calls WHERE is_cross_file=1").fetchone()[0]

# 2. legacy symbols 里取一个高入度符号作为 impact 对拍样本
row = l.execute(
    "SELECT s.symbol_hash, s.qualified_name, COUNT(c.id) AS indeg "
    "FROM symbols s JOIN calls c ON c.callee_id = s.id "
    "JOIN file_instances fi ON s.file_instance_id = fi.id "
    "WHERE fi.workspace_id = 1 GROUP BY s.id ORDER BY indeg DESC LIMIT 3"
).fetchall()
out["top_indegree_symbols"] = [tuple(r) for r in row]

# 3. blob_raw_calls 列结构（K 层调用边原始形态）
out["blob_raw_calls_cols"] = [r[1] for r in g.execute("PRAGMA table_info(blob_raw_calls)")]
out["resolved_edges_cols"] = [r[1] for r in g.execute("PRAGMA table_info(resolved_edges)")]

# 4. K 层 blob_symbols 有 symbol_hash 的样例与 legacy symbol_hash 交集
k_hashes = set(r[0] for r in g.execute(
    "SELECT DISTINCT symbol_hash FROM blob_symbols WHERE symbol_hash IS NOT NULL LIMIT 20000"))
out["k_distinct_symbol_hash_sample_size"] = len(k_hashes)
if row:
    sample_hash = row[0][0]
    out["sample_symbol_hash"] = sample_hash
    out["sample_in_k"] = sample_hash in k_hashes

# 5. blob_raw_calls 样本
out["blob_raw_calls_sample"] = [tuple(r) for r in g.execute(
    "SELECT * FROM blob_raw_calls LIMIT 2")]

# 6. legacy workspaces 表结构（影响 workspace 口径）
out["legacy_ws_cols"] = [r[1] for r in l.execute("PRAGMA table_info(workspaces)")]

l.close()
g.close()
print(json.dumps(out, ensure_ascii=False, indent=1, default=str))
