"""CG-B2 test 步骤：生产只读探针（零写入）。

用途：证明 CG-B2 四个切面在当前生产数据面下必然回落 legacy 读路径
（K 层数据缺口），即「生产态切换差异 = 0、服务连续、行为不变」。

只读约束：两个库均以 `file:...?mode=ro` URI 打开，禁止任何写操作。

运行：python .design/architecture-adr-convergence/evidence/cg_b2_test_probe.py
"""

from __future__ import annotations

import os
import sqlite3
import sys
from pathlib import Path


def ro_connect(path: Path) -> sqlite3.Connection:
    uri = f"file:{path.as_posix()}?mode=ro"
    return sqlite3.connect(uri, uri=True)


def table_exists(conn: sqlite3.Connection, name: str) -> bool:
    row = conn.execute(
        "SELECT 1 FROM sqlite_master WHERE type='table' AND name=?", (name,)
    ).fetchone()
    return row is not None


def scalar(conn: sqlite3.Connection, sql: str) -> int:
    return int(conn.execute(sql).fetchone()[0])


def main() -> int:
    home = Path(os.environ.get("USERPROFILE") or Path.home())
    graph_db = home / ".callwarden" / "graph.db"
    legacy_db = home / ".callwarden" / "callwarden.db"
    print(f"graph.db  = {graph_db} (exists={graph_db.exists()})")
    print(f"legacy.db = {legacy_db} (exists={legacy_db.exists()})")
    if not graph_db.exists():
        print("FAIL: graph.db 不存在（K 层不可用 ⇒ 切面全部回落，差异 0）")
        return 0

    g = ro_connect(graph_db)
    k_edges = scalar(g, "SELECT COUNT(*) FROM resolved_edges")
    k_scopes = scalar(g, "SELECT COUNT(*) FROM resolution_scopes")
    k_file_versions = scalar(g, "SELECT COUNT(*) FROM file_versions")
    k_symbol_versions = scalar(g, "SELECT COUNT(*) FROM file_symbol_versions")
    k_test_runs = scalar(g, "SELECT COUNT(*) FROM test_runs")
    k_has_relations = table_exists(g, "test_case_relations")
    g.close()

    print("\n[K 层数据面]")
    print(f"  resolved_edges      = {k_edges}")
    print(f"  resolution_scopes   = {k_scopes}")
    print(f"  file_versions       = {k_file_versions}")
    print(f"  file_symbol_versions= {k_symbol_versions}")
    print(f"  test_runs           = {k_test_runs}")
    print(f"  test_case_relations = {'存在' if k_has_relations else '不存在'}")

    results: list[tuple[str, bool, str]] = []

    # 1) impact：无 ready scope 或无 edges ⇒ impact_report 返回 Ok(None) 回落
    results.append(
        (
            "impact 回落条件（edges=0）",
            k_edges == 0,
            f"resolved_edges={k_edges}（0 ⇒ has_edges=false ⇒ Ok(None)）",
        )
    )

    # 2) tests：K 无 test_runs/test_case_relations 且 legacy 亦空 ⇒ 三 mode 空形状
    legacy_runs = 0
    legacy_relations = 0
    if legacy_db.exists():
        l = ro_connect(legacy_db)
        if table_exists(l, "test_runs"):
            legacy_runs = scalar(l, "SELECT COUNT(*) FROM test_runs")
        if table_exists(l, "test_case_relations"):
            legacy_relations = scalar(l, "SELECT COUNT(*) FROM test_case_relations")
        l.close()
    results.append(
        (
            "tests 空等价条件（两边恒空）",
            k_test_runs == 0 and legacy_runs == 0 and legacy_relations == 0,
            f"K test_runs={k_test_runs} / legacy test_runs={legacy_runs} "
            f"test_case_relations={legacy_relations}",
        )
    )

    # 3) defect_correlation：K file_symbol_versions=0 ⇒ Ok(None) 回落
    results.append(
        (
            "defect_correlation 回落条件（版本行=0）",
            k_symbol_versions == 0,
            f"file_symbol_versions={k_symbol_versions}（0 ⇒ Ok(None)）",
        )
    )

    # 4) churn：K file_versions=0 ⇒ 过滤后空 ⇒ Ok(None) 回落
    results.append(
        (
            "churn 回落条件（版本行=0）",
            k_file_versions == 0,
            f"file_versions={k_file_versions}（0 ⇒ by_file 为空 ⇒ Ok(None)）",
        )
    )

    print("\n[回落判定]")
    failed = 0
    for name, ok, detail in results:
        print(f"  [{'PASS' if ok else 'FAIL'}] {name}: {detail}")
        if not ok:
            failed += 1
    print(f"\n结论：{'PASS' if failed == 0 else 'FAIL'}（{len(results) - failed}/{len(results)}）")
    return 0 if failed == 0 else 1


if __name__ == "__main__":
    sys.exit(main())
