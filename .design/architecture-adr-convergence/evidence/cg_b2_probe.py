#!/usr/bin/env python3
"""CG-B2 precheck：只读探测 graph.db（K 层）三族数据可用性与 legacy 对拍基线。"""
from __future__ import annotations

import json
import os
import sqlite3
import sys

GRAPH = os.path.expanduser("~/.callwarden/graph.db")
LEGACY = os.path.expanduser("~/.callwarden/callwarden.db")

K_TABLES = [
    "paths", "snapshot_entries", "overlay_entries", "blobs",
    "blob_symbols", "blob_raw_calls", "resolved_edges", "resolution_scopes",
    "file_versions", "file_symbol_versions", "call_versions", "comments",
    "test_runs", "test_case_relations", "semgrep_findings",
    "defect_patterns", "defect_fixes", "symbol_summaries", "archived_files",
]


def q(conn: sqlite3.Connection, sql: str, args=()):
    try:
        cur = conn.execute(sql, args)
        rows = cur.fetchall()
        return {"ok": True, "rows": [tuple(r) for r in rows[:5]], "count": None}
    except sqlite3.Error as e:
        return {"ok": False, "error": str(e)}


def table_count(conn: sqlite3.Connection, name: str):
    try:
        cur = conn.execute(f"SELECT COUNT(*) FROM {name}")
        return cur.fetchone()[0]
    except sqlite3.Error as e:
        return f"ERR:{e}"


def main() -> int:
    out: dict = {"graph": GRAPH, "exists": os.path.exists(GRAPH)}
    if not out["exists"]:
        print(json.dumps(out, ensure_ascii=False))
        return 1
    g = sqlite3.connect(f"file:{GRAPH}?mode=ro", uri=True)
    out["k_table_counts"] = {t: table_count(g, t) for t in K_TABLES}

    # resolved_edges 样本（K 层调用边）
    out["resolved_edges_sample"] = q(
        g, "SELECT caller_symbol_hash, callee_symbol_hash, callee_name, edge_kind "
           "FROM resolved_edges LIMIT 3")
    # blob_symbols 列结构
    out["blob_symbols_cols"] = [r[1] for r in g.execute("PRAGMA table_info(blob_symbols)")]
    out["test_runs_cols"] = [r[1] for r in g.execute("PRAGMA table_info(test_runs)")]
    out["file_versions_cols"] = [r[1] for r in g.execute("PRAGMA table_info(file_versions)")]
    out["snapshots"] = q(g, "SELECT snapshot_id, created_at FROM snapshots ORDER BY snapshot_id")
    g.close()

    out["legacy_exists"] = os.path.exists(LEGACY)
    if out["legacy_exists"]:
        l = sqlite3.connect(f"file:{LEGACY}?mode=ro", uri=True)
        out["legacy_table_counts"] = {
            t: table_count(l, t)
            for t in ["symbols", "file_versions", "test_case_relations", "test_runs",
                      "semgrep_findings", "defect_fixes", "defect_patterns",
                      "file_instances", "symbol_contents"]
        }
        out["legacy_workspaces"] = q(l, "SELECT workspace_id, root_path FROM workspaces LIMIT 5")
        l.close()
    print(json.dumps(out, ensure_ascii=False, indent=1, default=str))
    return 0


if __name__ == "__main__":
    sys.exit(main())
