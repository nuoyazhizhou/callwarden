#!/usr/bin/env python3
"""CG-B2 precheck 补充 3：K 层当前视图符号 hash 与 legacy 对齐性（只读）。"""
from __future__ import annotations

import json
import os
import sqlite3

GRAPH = os.path.expanduser("~/.callwarden/graph.db")
LEGACY = os.path.expanduser("~/.callwarden/callwarden.db")

out: dict = {}
l = sqlite3.connect(f"file:{LEGACY}?mode=ro", uri=True)
g = sqlite3.connect(f"file:{GRAPH}?mode=ro", uri=True)

out["k_snapshot_entries_cols"] = [r[1] for r in g.execute("PRAGMA table_info(snapshot_entries)")]

# 当前视图 = snapshot_entries(1) ⊕ overlay_entries(ws=1)：B1 冻结口径
cur = g.execute(
    "SELECT bs.symbol_hash, bs.name, bs.local_qualified_name, p.rel_path "
    "FROM blob_symbols bs "
    "JOIN blob_parses bp ON bs.parse_id = bp.parse_id "
    "JOIN snapshot_entries se ON se.blob_id = bp.blob_id "
    "JOIN paths p ON se.path_id = p.path_id "
    "WHERE se.snapshot_id = 1 AND bs.kind='function' LIMIT 5").fetchall()
out["k_current_samples"] = [tuple(r) for r in cur]

# K 当前视图活跃符号总数
out["k_current_symbols"] = g.execute(
    "SELECT COUNT(*) FROM blob_symbols bs "
    "JOIN blob_parses bp ON bs.parse_id = bp.parse_id "
    "JOIN snapshot_entries se ON se.blob_id = bp.blob_id "
    "WHERE se.snapshot_id = 1").fetchone()[0]
out["k_overlay_symbols"] = g.execute(
    "SELECT COUNT(*) FROM blob_symbols bs "
    "JOIN blob_parses bp ON bs.parse_id = bp.parse_id "
    "JOIN overlay_entries oe ON oe.blob_id = bp.blob_id "
    "WHERE oe.workspace_id = 1").fetchone()[0]

# 与 legacy 同 QN 比 hash（取 K 样本第 1 个）
if cur:
    name, lqn, rel = cur[0][1], cur[0][2], cur[0][3]
    out["k_sample"] = {"symbol_hash": cur[0][0], "name": name, "lqn": lqn, "rel": rel}
    lrows = l.execute(
        "SELECT s.symbol_hash, s.qualified_name, s.kind FROM symbols s "
        "JOIN file_instances fi ON s.file_instance_id=fi.id "
        "WHERE fi.workspace_id=1 AND fi.status!='archived' AND s.name=? LIMIT 3",
        (name,)).fetchall()
    out["legacy_same_name"] = [tuple(r) for r in lrows]

out["legacy_active_symbols_ws1"] = l.execute(
    "SELECT COUNT(*) FROM symbols s JOIN file_instances fi ON s.file_instance_id=fi.id "
    "WHERE fi.workspace_id=1 AND fi.status!='archived'").fetchone()[0]
out["legacy_active_files_ws1"] = l.execute(
    "SELECT COUNT(*) FROM file_instances WHERE workspace_id=1 AND status!='archived'").fetchone()[0]
out["legacy_fv_current"] = l.execute(
    "SELECT COUNT(*) FROM file_versions WHERE is_current=1").fetchone()[0]

l.close()
g.close()
print(json.dumps(out, ensure_ascii=False, indent=1, default=str))
