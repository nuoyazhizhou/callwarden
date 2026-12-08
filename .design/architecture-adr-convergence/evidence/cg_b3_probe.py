#!/usr/bin/env python3
"""CG-B3 precheck：只读探测五族（orphan/heatmap/comment-coverage/top-callers/deepest）
所需的 K 层数据面与 legacy 基线。所有连接均为 file:...?mode=ro，零写入。"""
from __future__ import annotations

import json
import os
import sqlite3
import sys

GRAPH = os.path.expanduser("~/.callwarden/graph.db")
LEGACY = os.path.expanduser("~/.callwarden/callwarden.db")

K_TABLES = [
    "paths", "snapshot_entries", "overlay_entries", "blobs", "blob_parses",
    "blob_symbols", "blob_raw_calls", "resolved_edges", "resolution_scopes",
    "file_versions", "file_symbol_versions", "call_versions", "comments",
    "symbol_summaries", "file_instance_map",
]


def table_count(conn: sqlite3.Connection, name: str):
    try:
        return conn.execute(f"SELECT COUNT(*) FROM {name}").fetchone()[0]
    except sqlite3.Error as e:
        return f"ERR:{e}"


def cols(conn: sqlite3.Connection, name: str):
    try:
        return [r[1] for r in conn.execute(f"PRAGMA table_info({name})")]
    except sqlite3.Error as e:
        return f"ERR:{e}"


def q(conn: sqlite3.Connection, sql: str, args=()):
    try:
        rows = conn.execute(sql, args).fetchall()
        return [tuple(r) for r in rows[:8]]
    except sqlite3.Error as e:
        return f"ERR:{e}"


def main() -> int:
    out: dict = {"graph": GRAPH, "graph_exists": os.path.exists(GRAPH)}
    if out["graph_exists"]:
        g = sqlite3.connect(f"file:{GRAPH}?mode=ro", uri=True)
        out["k_table_counts"] = {t: table_count(g, t) for t in K_TABLES}
        out["blob_symbols_cols"] = cols(g, "blob_symbols")
        out["blob_raw_calls_cols"] = cols(g, "blob_raw_calls")
        out["comments_cols"] = cols(g, "comments")
        out["resolved_edges_cols"] = cols(g, "resolved_edges")
        out["blob_symbols_kinds"] = q(
            g, "SELECT kind, COUNT(*) FROM blob_symbols GROUP BY kind ORDER BY 2 DESC")
        out["blob_symbols_depth"] = q(
            g, "SELECT depth, COUNT(*) FROM blob_symbols GROUP BY depth ORDER BY 2 DESC")
        out["comments_sample"] = q(g, "SELECT * FROM comments LIMIT 3")
        out["snapshots"] = q(g, "SELECT snapshot_id, created_at FROM snapshots ORDER BY snapshot_id")
        g.close()

    out["legacy_exists"] = os.path.exists(LEGACY)
    if out["legacy_exists"]:
        l = sqlite3.connect(f"file:{LEGACY}?mode=ro", uri=True)
        out["legacy_table_counts"] = {
            t: table_count(l, t)
            for t in ["file_instances", "file_versions", "file_symbol_versions",
                      "call_versions", "symbols", "symbol_contents", "coverage_data"]
        }
        out["legacy_symbol_contents_cols"] = cols(l, "symbol_contents")
        out["legacy_workspaces"] = q(
            l, "SELECT workspace_id, root_path FROM workspaces ORDER BY workspace_id")
        out["legacy_kind_dist"] = q(
            l, "SELECT sc.kind, sc.has_comment, COUNT(*) FROM symbol_contents sc "
               "GROUP BY sc.kind, sc.has_comment ORDER BY 3 DESC")
        # 当前态基线：按 workspace 统计五族底层行数
        out["legacy_current_fv_by_ws"] = q(
            l, "SELECT fi.workspace_id, COUNT(*) FROM file_versions fv "
               "JOIN file_instances fi ON fv.file_instance_id = fi.id "
               "WHERE fv.is_current = 1 GROUP BY fi.workspace_id")
        out["legacy_current_calls_by_ws"] = q(
            l, "SELECT fi.workspace_id, COUNT(*) FROM call_versions cv "
               "JOIN file_versions fv ON cv.file_version_id = fv.id "
               "JOIN file_instances fi ON fv.file_instance_id = fi.id "
               "WHERE fv.is_current = 1 GROUP BY fi.workspace_id")
        out["legacy_current_syms_by_ws"] = q(
            l, "SELECT fi.workspace_id, sc.kind, COUNT(*) FROM file_symbol_versions fsv "
               "JOIN file_versions fv ON fsv.file_version_id = fv.id "
               "JOIN file_instances fi ON fv.file_instance_id = fi.id "
               "JOIN symbol_contents sc ON fsv.symbol_hash = sc.content_hash "
               "WHERE fv.is_current = 1 GROUP BY fi.workspace_id, sc.kind ORDER BY 3 DESC")
        l.close()
    print(json.dumps(out, ensure_ascii=False, indent=1, default=str))
    return 0


if __name__ == "__main__":
    sys.exit(main())
