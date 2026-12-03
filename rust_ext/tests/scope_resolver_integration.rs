//! 跨仓库调用解析集成测试（tasks.md 15.3 / CP-22 / Req 8.1、8.3、19.6）
//!
//! 多仓库 C fixture：engine repo（repo 1，`src/main.c`）与 unit repo
//! （repo 2，`hal/uart.c`）。engine 通过 `#include "hal/uart.h"` 调用
//! unit 的 `uart_send`（经 .h→.c 伴生映射命中）；另有一个**无 import 证据**
//! 的同名跨仓库调用 `helper`。
//!
//! - **CP-22（Req 8.1、19.6）**：∀ `confidence ∈ {exact, import_resolved}`
//!   的跨 repo 边 e：caller 所在 parse 的 imports 中存在一项解析到 callee
//!   所在的 repo 与路径。等价断言：跨 repo 边若非 `name_only`，必有
//!   import 证据（本 fixture 中 `uart_send` 边为 import_resolved 且 caller
//!   parse 确有 `hal/uart.h` import 行）；
//! - **Req 8.3 / U-09**：`name_only` 边默认不参与影响半径，参数可开。

use callwarden_core::daemon::graph_store::schema::ensure_graph_schema;
use callwarden_core::daemon::graph_store::{open_scope, resolve_scope, SCOPE_KIND_PROJECT};
use callwarden_core::daemon::impact::blast_radius;
use rusqlite::{params, Connection};

fn setup_conn() -> Connection {
    let conn = Connection::open_in_memory().expect("open");
    ensure_graph_schema(&conn).expect("schema");
    conn
}

fn insert_snapshot(conn: &Connection, repo_id: i64, tree_sha: &str) -> i64 {
    conn.execute(
        "INSERT INTO snapshots (repo_id, commit_sha, tree_sha, manifest_hash, ignore_rules_hash, created_at)
         VALUES (?1, NULL, ?2, 'm', 'i', 1.0)
         ON CONFLICT(repo_id, tree_sha, ignore_rules_hash) DO NOTHING",
        params![repo_id, tree_sha],
    )
    .expect("insert snapshot");
    conn.query_row(
        "SELECT snapshot_id FROM snapshots
         WHERE repo_id = ?1 AND tree_sha = ?2 AND ignore_rules_hash = 'i'",
        params![repo_id, tree_sha],
        |r| r.get(0),
    )
    .expect("snapshot id")
}

fn insert_path(conn: &Connection, rel_path: &str) -> i64 {
    conn.execute(
        "INSERT INTO paths (rel_path) VALUES (?1) ON CONFLICT(rel_path) DO NOTHING",
        params![rel_path],
    )
    .expect("insert path");
    conn.query_row(
        "SELECT path_id FROM paths WHERE rel_path = ?1",
        params![rel_path],
        |r| r.get(0),
    )
    .expect("path id")
}

fn insert_parse(conn: &Connection, snapshot_id: i64, path_id: i64, blob_id: i64) -> i64 {
    conn.execute(
        "INSERT INTO snapshot_entries (snapshot_id, path_id, blob_id, mode) VALUES (?1, ?2, ?3, 0)",
        params![snapshot_id, path_id, blob_id],
    )
    .expect("insert entry");
    conn.execute(
        "INSERT INTO blob_parses (blob_id, language, parser_fingerprint, status)
         VALUES (?1, 'c', 'fp', 'ok')
         ON CONFLICT(blob_id, language, parser_fingerprint) DO NOTHING",
        params![blob_id],
    )
    .expect("insert parse");
    conn.query_row(
        "SELECT parse_id FROM blob_parses WHERE blob_id = ?1 AND language = 'c' AND parser_fingerprint = 'fp'",
        params![blob_id],
        |r| r.get(0),
    )
    .expect("parse id")
}

fn insert_symbol(conn: &Connection, parse_id: i64, local_id: i64, hash: &str, name: &str) {
    conn.execute(
        "INSERT INTO blob_symbols (parse_id, local_id, symbol_hash, name, local_qualified_name, kind, visibility, start_line, end_line, start_col, end_col, signature, depth)
         VALUES (?1, ?2, ?3, ?4, ?4, 'function', 'public', 1, 2, 0, 0, '', 0)",
        params![parse_id, local_id, hash, name],
    )
    .expect("insert symbol");
}

fn insert_call(
    conn: &Connection,
    parse_id: i64,
    caller_local_id: i64,
    callee_text: &str,
    line: i64,
    ordinal: i64,
) {
    conn.execute(
        "INSERT INTO blob_raw_calls (parse_id, caller_local_id, callee_text, call_line, call_ordinal)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![parse_id, caller_local_id, callee_text, line, ordinal],
    )
    .expect("insert call");
}

fn insert_import(conn: &Connection, parse_id: i64, import_text: &str, kind: &str) {
    conn.execute(
        "INSERT INTO blob_imports (parse_id, import_text, import_kind) VALUES (?1, ?2, ?3)",
        params![parse_id, import_text, kind],
    )
    .expect("insert import");
}

/// (caller_symbol_hash, callee_symbol_hash, confidence) 全量边表。
fn edges_of(conn: &Connection, scope_id: i64) -> Vec<(String, String, String)> {
    let mut stmt = conn
        .prepare(
            "SELECT cs.symbol_hash, ce.symbol_hash, re.confidence
             FROM resolved_edges re
             JOIN blob_symbols cs ON cs.parse_id = re.caller_parse_id AND cs.local_id = re.caller_local_id
             JOIN blob_symbols ce ON ce.parse_id = re.callee_parse_id AND ce.local_id = re.callee_local_id
             WHERE re.scope_id = ?1
             ORDER BY cs.symbol_hash, ce.symbol_hash",
        )
        .expect("prepare edges");
    let rows = stmt
        .query_map(params![scope_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })
        .expect("query edges");
    rows.collect::<Result<Vec<_>, _>>().expect("edge rows")
}

/// fixture 成员：repo 1 engine（src/main.c），repo 2 unit（hal/uart.c）。
/// 返回 (scope_id, snap_engine, snap_unit, parse_main, parse_uart)。
fn build_fixture(conn: &Connection) -> (i64, i64, i64, i64, i64) {
    let snap_engine = insert_snapshot(conn, 1, "tree-engine");
    let snap_unit = insert_snapshot(conn, 2, "tree-unit");

    let main_path = insert_path(conn, "src/main.c");
    let parse_main = insert_parse(conn, snap_engine, main_path, 1);
    insert_symbol(conn, parse_main, 1, "hash-main", "main");
    insert_symbol(conn, parse_main, 2, "hash-util-fn", "util_fn");
    insert_import(conn, parse_main, "hal/uart.h", "include");
    // 同文件 exact、跨仓库 import 证据、跨仓库同名无证据
    insert_call(conn, parse_main, 1, "util_fn", 5, 1);
    insert_call(conn, parse_main, 1, "uart_send", 10, 2);
    insert_call(conn, parse_main, 1, "helper", 11, 3);

    let uart_path = insert_path(conn, "hal/uart.c");
    let parse_uart = insert_parse(conn, snap_unit, uart_path, 2);
    insert_symbol(conn, parse_uart, 1, "hash-uart-send", "uart_send");

    // helper 放在未被 import 的文件：无任何 import 证据的同名跨仓库调用
    let helper_path = insert_path(conn, "hal/helper.c");
    let parse_helper = insert_parse(conn, snap_unit, helper_path, 3);
    insert_symbol(conn, parse_helper, 1, "hash-helper", "helper");

    let scope = open_scope(
        conn,
        SCOPE_KIND_PROJECT,
        "project:42",
        &[snap_engine, snap_unit],
    )
    .expect("open scope")
    .scope_id;
    (scope, snap_engine, snap_unit, parse_main, parse_uart)
}

#[test]
fn cross_repo_call_with_import_evidence_is_resolved() {
    let conn = setup_conn();
    let (scope, _snap_engine, _snap_unit, parse_main, _parse_uart) = build_fixture(&conn);
    resolve_scope(&conn, scope).expect("resolve");

    let edges = edges_of(&conn, scope);
    // 跨仓库 uart_send 边存在且为 import_resolved（有证据）
    let uart_edge = edges
        .iter()
        .find(|(_, callee, _)| callee == "hash-uart-send")
        .expect("uart_send 边应存在");
    assert_eq!(uart_edge.0, "hash-main", "caller 是 main");
    assert_eq!(uart_edge.2, "import_resolved", "有 import 证据的跨仓库边");

    // CP-22 证据存在性：caller parse 的 imports 中确有指向 callee 仓库
    // 路径的一项（hal/uart.h → hal/uart.c 伴生映射，映射逻辑由单元测试覆盖）
    let has_evidence: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM blob_imports WHERE parse_id = ?1 AND import_text = 'hal/uart.h')",
            params![parse_main],
            |r| r.get::<_, i64>(0),
        )
        .expect("evidence check")
        != 0;
    assert!(
        has_evidence,
        "caller parse 必须有指向 callee 仓库路径的 import"
    );

    // 无 import 证据的跨仓库同名调用 → name_only
    let helper_edge = edges
        .iter()
        .find(|(_, callee, _)| callee == "hash-helper")
        .expect("helper 边应存在");
    assert_eq!(helper_edge.2, "name_only", "无证据跨仓库同名边");

    // 同文件调用 → exact
    let util_edge = edges
        .iter()
        .find(|(_, callee, _)| callee == "hash-util-fn")
        .expect("util_fn 边应存在");
    assert_eq!(util_edge.2, "exact", "同文件命中为 exact");
}

/// CP-22 守卫：∀ 跨 repo 边若 confidence ∈ {exact, import_resolved}，
/// caller parse 必有 import 证据行（fixture 上可判定的等价形式）。
#[test]
fn every_evidenced_cross_repo_edge_has_import_row() {
    let conn = setup_conn();
    let (scope, snap_engine, snap_unit, _parse_main, _parse_uart) = build_fixture(&conn);
    resolve_scope(&conn, scope).expect("resolve");

    // parse_id → repo_id（经 blob → snapshot_entries → snapshots；
    // fixture 中每个 blob 只属于一个 snapshot）
    let mut parse_repo: std::collections::HashMap<i64, i64> = std::collections::HashMap::new();
    {
        let mut stmt = conn
            .prepare(
                "SELECT bp.parse_id, s.repo_id
                 FROM blob_parses bp
                 JOIN snapshot_entries se ON se.blob_id = bp.blob_id
                 JOIN snapshots s ON s.snapshot_id = se.snapshot_id",
            )
            .expect("prepare parse repo");
        let rows = stmt
            .query_map([], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)))
            .expect("query parse repo");
        for (parse_id, repo_id) in rows.collect::<Result<Vec<_>, _>>().expect("rows") {
            parse_repo.insert(parse_id, repo_id);
        }
    }
    assert_eq!(
        parse_repo
            .values()
            .copied()
            .collect::<std::collections::HashSet<_>>(),
        [1, 2].into_iter().collect::<std::collections::HashSet<_>>(),
        "fixture 自检：两个成员 repo 均有 parse"
    );
    let _ = (snap_engine, snap_unit);

    let edges: Vec<(String, String, i64, i64, String)> = {
        let mut stmt = conn
            .prepare(
                "SELECT cs.symbol_hash, ce.symbol_hash,
                        re.caller_parse_id, re.callee_parse_id, re.confidence
                 FROM resolved_edges re
                 JOIN blob_symbols cs ON cs.parse_id = re.caller_parse_id AND cs.local_id = re.caller_local_id
                 JOIN blob_symbols ce ON ce.parse_id = re.callee_parse_id AND ce.local_id = re.callee_local_id
                 WHERE re.scope_id = ?1",
            )
            .expect("prepare");
        let rows = stmt
            .query_map(params![scope], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, i64>(2)?,
                    row.get::<_, i64>(3)?,
                    row.get::<_, String>(4)?,
                ))
            })
            .expect("query");
        rows.collect::<Result<Vec<_>, _>>().expect("rows")
    };
    assert!(
        edges.len() >= 3,
        "fixture 至少产出 3 条边，实际 {}",
        edges.len()
    );

    for (caller, callee, caller_parse, callee_parse, confidence) in &edges {
        let caller_repo = parse_repo.get(caller_parse).copied().expect("caller repo");
        let callee_repo = parse_repo.get(callee_parse).copied().expect("callee repo");
        if caller_repo != callee_repo {
            // 跨 repo 边：name_only（无证据）或 import_resolved（有证据）；
            // 不可能 exact（同文件 = 同 parse = 同 repo）
            assert_ne!(
                confidence, "exact",
                "跨 repo 边不可能同文件命中（{caller}→{callee}）"
            );
            if confidence == "import_resolved" {
                let has_import: bool = conn
                    .query_row(
                        "SELECT EXISTS(SELECT 1 FROM blob_imports WHERE parse_id = ?1)",
                        params![caller_parse],
                        |r| r.get::<_, i64>(0),
                    )
                    .expect("import check")
                    != 0;
                assert!(
                    has_import,
                    "CP-22：跨 repo import_resolved 边 {caller}→{callee} 缺 import 证据"
                );
            }
        }
    }
}

/// Req 8.3 / U-09：name_only 边默认不参与影响半径，参数可开。
#[test]
fn name_only_edge_excluded_from_impact_by_default() {
    let conn = setup_conn();
    let (scope, _snap_engine, _snap_unit, _parse_main, _parse_uart) = build_fixture(&conn);
    resolve_scope(&conn, scope).expect("resolve");

    // helper：唯一 caller 边是 name_only → 默认排除
    let default_report = blast_radius(&conn, scope, "hash-helper", 3, false).expect("blast radius");
    assert_eq!(
        default_report.total_impacted, 1,
        "name_only 边默认不参与影响半径（只剩源符号）"
    );
    let with_name_only = blast_radius(&conn, scope, "hash-helper", 3, true).expect("blast radius");
    assert_eq!(with_name_only.total_impacted, 2, "参数开启后纳入 main");

    // uart_send：import_resolved 边默认参与
    let uart_report = blast_radius(&conn, scope, "hash-uart-send", 3, false).expect("blast radius");
    assert_eq!(uart_report.total_impacted, 2, "源符号 + main");
}
