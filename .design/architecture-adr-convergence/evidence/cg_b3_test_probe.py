#!/usr/bin/env python3
"""CG-B3 五族回落验证（只读）：证明生产态 K 层不可等价产出 ⇒ 五族全部回落
legacy，因此「对拍差异 0」由构造保证。

判定与 `rust_ext/src/daemon/graph_store/view_api.rs` 的 CG-B3 实现同构：
- top_callers / call_heatmap / orphan_symbols：需要 base snapshot 的 ready
  resolution scope（`kind='snapshot' AND scope_key='snapshot:<base>' AND status='ready'`）
  且边集非空；
- deepest_functions：需要视图内存在 `blob_symbols.depth >= 0`；
- comment_coverage：恒回落（结构缺口 G-B3-3，K 无解析期注释列）。

同时给出 legacy 侧五族基线（只读），用于证明「legacy 有数据 ⇒ 必须回落才等价」。
"""
from __future__ import annotations

import json
import os
import sqlite3
import sys

GRAPH = os.path.expanduser("~/.callwarden/graph.db")
LEGACY = os.path.expanduser("~/.callwarden/callwarden.db")
WORKSPACE_ID = 1  # legacy workspace: callwarden（c:/git_work/callwarden, is_active=1）


def ro(path: str) -> sqlite3.Connection:
    conn = sqlite3.connect(f"file:{path}?mode=ro", uri=True)
    conn.execute("PRAGMA query_only = ON")
    return conn


def one(conn: sqlite3.Connection, sql: str, args=()):
    return conn.execute(sql, args).fetchone()[0]


def main() -> int:
    out: dict = {}
    g = ro(GRAPH)

    snapshots = [r[0] for r in g.execute("SELECT snapshot_id FROM snapshots ORDER BY snapshot_id")]
    out["k_snapshots"] = snapshots
    # 门控 1：任何 snapshot 是否已有 ready scope
    out["k_ready_scopes"] = [
        list(r)
        for r in g.execute(
            "SELECT kind, scope_key, status FROM resolution_scopes WHERE status = 'ready'"
        )
    ]
    out["k_resolved_edges"] = one(g, "SELECT COUNT(*) FROM resolved_edges")
    out["k_max_symbol_depth"] = one(g, "SELECT COALESCE(MAX(depth), -1) FROM blob_symbols")
    out["k_symbol_depth_ge0"] = one(g, "SELECT COUNT(*) FROM blob_symbols WHERE depth >= 0")
    out["k_comments"] = one(g, "SELECT COUNT(*) FROM comments")
    g.close()

    l = ro(LEGACY)
    out["legacy_workspace"] = list(
        l.execute("SELECT id, name, root_path, is_active FROM workspaces WHERE id = ?1", (WORKSPACE_ID,))
    )
    out["legacy_current_file_versions"] = one(
        l,
        "SELECT COUNT(*) FROM file_versions fv JOIN file_instances fi ON fv.file_instance_id = fi.id "
        "WHERE fi.workspace_id = ?1 AND fv.is_current = 1",
        (WORKSPACE_ID,),
    )
    out["legacy_current_calls"] = one(
        l,
        "SELECT COUNT(*) FROM call_versions cv JOIN file_versions fv ON cv.file_version_id = fv.id "
        "JOIN file_instances fi ON fv.file_instance_id = fi.id "
        "WHERE fi.workspace_id = ?1 AND fv.is_current = 1 AND cv.callee_qualified != ''",
        (WORKSPACE_ID,),
    )
    out["legacy_top_callers_rows"] = one(
        l,
        "SELECT COUNT(*) FROM (SELECT cv.callee_qualified FROM call_versions cv "
        "JOIN file_versions fv ON cv.file_version_id = fv.id "
        "JOIN file_instances fi ON fv.file_instance_id = fi.id "
        "WHERE fi.workspace_id = ?1 AND fv.is_current = 1 "
        "AND cv.callee_qualified != '' AND cv.caller_qualified != '' "
        "GROUP BY cv.callee_qualified)",
        (WORKSPACE_ID,),
    )
    out["legacy_heatmap_groups"] = one(
        l,
        "SELECT COUNT(*) FROM (SELECT fsv.module_path FROM call_versions cv "
        "JOIN file_versions fv ON cv.file_version_id = fv.id "
        "JOIN file_instances fi ON fv.file_instance_id = fi.id "
        "JOIN file_symbol_versions fsv ON fsv.qualified_name = cv.callee_qualified "
        "AND fsv.file_version_id = fv.id "
        "WHERE fi.workspace_id = ?1 AND fv.is_current = 1 "
        "AND cv.callee_qualified != '' AND fsv.module_path != '' "
        "GROUP BY fsv.module_path)",
        (WORKSPACE_ID,),
    )
    out["legacy_orphan_fn_rows"] = one(
        l,
        "SELECT COUNT(*) FROM (SELECT DISTINCT fsv.qualified_name FROM file_symbol_versions fsv "
        "JOIN file_versions fv ON fsv.file_version_id = fv.id "
        "JOIN file_instances fi ON fv.file_instance_id = fi.id "
        "JOIN symbol_contents sc ON fsv.symbol_hash = sc.content_hash "
        "WHERE fi.workspace_id = ?1 AND fv.is_current = 1 AND sc.kind = 'fn' "
        "AND fsv.qualified_name NOT IN (SELECT DISTINCT cv.callee_qualified FROM call_versions cv "
        "  JOIN file_versions fv2 ON cv.file_version_id = fv2.id "
        "  JOIN file_instances fi2 ON fv2.file_instance_id = fi2.id "
        "  WHERE fi2.workspace_id = ?1 AND fv2.is_current = 1 "
        "  AND cv.callee_qualified != '' AND cv.caller_qualified != ''))",
        (WORKSPACE_ID,),
    )
    out["legacy_deepest_fn_rows"] = one(
        l,
        "SELECT COUNT(*) FROM (SELECT DISTINCT fsv.qualified_name FROM file_symbol_versions fsv "
        "JOIN file_versions fv ON fsv.file_version_id = fv.id "
        "JOIN file_instances fi ON fv.file_instance_id = fi.id "
        "JOIN symbol_contents sc ON fsv.symbol_hash = sc.content_hash "
        "WHERE fi.workspace_id = ?1 AND fv.is_current = 1 AND sc.kind = 'fn' AND fsv.depth >= 0)",
        (WORKSPACE_ID,),
    )
    out["legacy_comment_coverage_total"] = one(
        l,
        "SELECT COUNT(*) FROM (SELECT DISTINCT fsv.qualified_name || '@' || fi.rel_path "
        "FROM file_symbol_versions fsv JOIN file_versions fv ON fsv.file_version_id = fv.id "
        "JOIN file_instances fi ON fv.file_instance_id = fi.id "
        "WHERE fi.workspace_id = ?1 AND fv.is_current = 1 "
        "AND (fsv.is_deleted = 0 OR fsv.is_deleted IS NULL))",
        (WORKSPACE_ID,),
    )
    out["legacy_comment_coverage_commented"] = one(
        l,
        "SELECT COUNT(*) FROM (SELECT DISTINCT fsv.qualified_name || '@' || fi.rel_path "
        "FROM file_symbol_versions fsv JOIN file_versions fv ON fsv.file_version_id = fv.id "
        "JOIN file_instances fi ON fv.file_instance_id = fi.id "
        "JOIN symbol_contents sc ON fsv.symbol_hash = sc.content_hash "
        "WHERE fi.workspace_id = ?1 AND fv.is_current = 1 AND sc.has_comment != 0 "
        "AND (fsv.is_deleted = 0 OR fsv.is_deleted IS NULL))",
        (WORKSPACE_ID,),
    )
    l.close()

    # ---- 五族回落判定（与 Rust 实现同构） ----
    k_ready = len(out["k_ready_scopes"]) > 0
    k_edges = out["k_resolved_edges"] > 0
    k_depth = out["k_symbol_depth_ge0"] > 0
    decisions = {
        "top_callers": "fallback" if not (k_ready and k_edges) else "k_native",
        "call_heatmap": "fallback" if not (k_ready and k_edges) else "k_native",
        "orphan_symbols": "fallback" if not (k_ready and k_edges) else "k_native",
        "deepest_functions": "fallback" if not k_depth else "k_native",
        "comment_coverage": "fallback",  # 结构缺口 G-B3-3
    }
    out["decisions"] = decisions
    out["legacy_non_empty"] = {
        "top_callers": out["legacy_top_callers_rows"] > 0,
        "call_heatmap": out["legacy_heatmap_groups"] > 0,
        "orphan_symbols": out["legacy_orphan_fn_rows"] > 0,
        "deepest_functions": out["legacy_deepest_fn_rows"] > 0,
        "comment_coverage": out["legacy_comment_coverage_total"] > 0,
    }
    out["all_fallback"] = all(v == "fallback" for v in decisions.values())
    out["diff_zero_by_construction"] = out["all_fallback"]
    out["verdict"] = "PASS" if out["all_fallback"] else "FAIL"
    print(json.dumps(out, ensure_ascii=False, indent=1, default=str))
    return 0 if out["all_fallback"] else 1


if __name__ == "__main__":
    sys.exit(main())
