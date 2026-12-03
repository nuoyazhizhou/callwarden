//! 图谱库影响半径（tasks.md 15.2 / Req 8.3 / design §6.5 + §12 U-09）。
//!
//! 在 K 层 `resolved_edges` 上做 BFS 反向遍历（who calls this symbol），
//! 语义对齐 Python `db_impact.blast_radius`（layers 含第 0 层源符号、
//! total_impacted 含源符号、未知源符号返回空结构）。
//!
//! **置信度过滤（Req 8.3 / U-09）**：默认只走 `exact` / `import_resolved` 边，
//! `name_only` 边默认不参与影响半径；查询参数 `include_name_only=true` 时纳入。
//!
//! **caller 身份**：`resolved_edges` 的 caller 以 `(caller_parse_id,
//! caller_local_id)` 落值，经 `blob_symbols` 反查 `symbol_hash`；顶层调用
//! （caller_local_id=0，schema.rs 披露项）无符号身份，自然被 JOIN 排除，
//! 不参与传播。

use rusqlite::{params, Connection};
use std::collections::{HashSet, VecDeque};

/// 影响半径计算失败。
pub const E_IMPACT_FAILED: &str = "E_IMPACT_FAILED";

/// 影响半径错误。
#[derive(Debug, thiserror::Error)]
#[error("{code}: {message}")]
pub struct ImpactError {
    /// 稳定错误码
    pub code: String,
    /// 人读信息
    pub message: String,
}

impl ImpactError {
    fn db(err: rusqlite::Error) -> Self {
        Self {
            code: E_IMPACT_FAILED.to_string(),
            message: format!("影响半径计算失败: {err}"),
        }
    }
}

/// 影响半径单层结果。
#[derive(Debug, Clone, PartialEq)]
pub struct ImpactLayer {
    /// 层号（0 为源符号自身）
    pub depth: u32,
    /// 本层符号 hash（去重、升序）
    pub symbols: Vec<String>,
}

/// blast_radius 结果（对齐 Python `db_impact.blast_radius` 输出形状）。
#[derive(Debug, Clone, PartialEq)]
pub struct BlastRadiusReport {
    /// 源符号 hash
    pub source_hash: String,
    /// 请求的遍历深度
    pub depth: u32,
    /// 分层结果；第 0 层为源符号自身
    pub layers: Vec<ImpactLayer>,
    /// 影响符号总数（含源符号）
    pub total_impacted: usize,
}

/// 在 scope 内计算源符号的影响半径（BFS 反向遍历）。
///
/// - `scope_id`：限定在某个 resolution_scope 的边集内；
/// - `max_depth`：最大层数（0 表示只返回源符号自身一层）；
/// - `include_name_only`：false（默认）排除 `name_only` 边（U-09），true 纳入。
///
/// 源符号在任何 parse 中都不存在时返回空结构（layers 仅含空第 0 层、
/// total_impacted=0），与 Python 版「源符号不存在时返回空结构」一致。
pub fn blast_radius(
    conn: &Connection,
    scope_id: i64,
    source_hash: &str,
    max_depth: u32,
    include_name_only: bool,
) -> Result<BlastRadiusReport, ImpactError> {
    // 源符号存在性检查（对齐全 Python 版：未知源返回空结构）
    let exists: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM blob_symbols WHERE symbol_hash = ?1)",
            params![source_hash],
            |row| row.get::<_, i64>(0),
        )
        .map_err(ImpactError::db)?
        != 0;
    if !exists {
        return Ok(BlastRadiusReport {
            source_hash: source_hash.to_string(),
            depth: max_depth,
            layers: vec![ImpactLayer {
                depth: 0,
                symbols: Vec::new(),
            }],
            total_impacted: 0,
        });
    }

    let confidence_filter = if include_name_only {
        "re.confidence IN ('exact', 'import_resolved', 'name_only')"
    } else {
        "re.confidence IN ('exact', 'import_resolved')"
    };
    let sql = format!(
        "SELECT DISTINCT bs.symbol_hash
         FROM resolved_edges re
         JOIN blob_symbols bs
           ON bs.parse_id = re.caller_parse_id AND bs.local_id = re.caller_local_id
         WHERE re.scope_id = ?1
           AND re.callee_symbol_hash = ?2
           AND {confidence_filter}"
    );

    let mut layers: Vec<ImpactLayer> = vec![ImpactLayer {
        depth: 0,
        symbols: vec![source_hash.to_string()],
    }];
    let mut visited: HashSet<String> = HashSet::new();
    visited.insert(source_hash.to_string());
    let mut frontier: VecDeque<String> = VecDeque::new();
    frontier.push_back(source_hash.to_string());

    let mut stmt = conn.prepare(&sql).map_err(ImpactError::db)?;
    let mut depth: u32 = 0;
    while depth < max_depth && !frontier.is_empty() {
        let mut next: Vec<String> = Vec::new();
        for seed in &frontier {
            let rows = stmt
                .query_map(params![scope_id, seed], |row| row.get::<_, String>(0))
                .map_err(ImpactError::db)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(ImpactError::db)?;
            for h in rows {
                if visited.insert(h.clone()) {
                    next.push(h);
                }
            }
        }
        depth += 1;
        if next.is_empty() {
            break;
        }
        next.sort();
        layers.push(ImpactLayer {
            depth,
            symbols: next.clone(),
        });
        frontier = next.into_iter().collect();
    }

    let total_impacted: usize = layers.iter().map(|l| l.symbols.len()).sum();
    Ok(BlastRadiusReport {
        source_hash: source_hash.to_string(),
        depth: max_depth,
        layers,
        total_impacted,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::daemon::graph_store::schema::ensure_graph_schema;
    use rusqlite::params;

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

    #[allow(clippy::too_many_arguments)]
    fn insert_edge(
        conn: &Connection,
        scope_id: i64,
        caller_snapshot_id: i64,
        caller_path_id: i64,
        caller_parse_id: i64,
        caller_local_id: i64,
        callee_hash: &str,
        confidence: &str,
    ) {
        conn.execute(
            "INSERT INTO resolved_edges (scope_id, caller_snapshot_id, caller_path_id, caller_parse_id, caller_local_id, callee_symbol_hash, call_line, confidence)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1, ?7)",
            params![
                scope_id,
                caller_snapshot_id,
                caller_path_id,
                caller_parse_id,
                caller_local_id,
                callee_hash,
                confidence
            ],
        )
        .expect("insert edge");
    }

    fn open_scope(conn: &Connection, key: &str) -> i64 {
        conn.execute(
            "INSERT INTO resolution_scopes (kind, scope_key, member_snapshots, status)
             VALUES ('snapshot', ?1, '[1]', 'ready')",
            params![key],
        )
        .expect("insert scope");
        conn.last_insert_rowid()
    }

    #[test]
    fn blast_radius_excludes_name_only_by_default() {
        let conn = setup_conn();
        let snap = insert_snapshot(&conn, 1, "t1");
        let path = insert_path(&conn, "a.c");
        let parse = insert_parse(&conn, snap, path, 1);
        insert_symbol(&conn, parse, 1, "hash-caller", "caller");
        insert_symbol(&conn, parse, 2, "hash-source", "source");
        let scope = open_scope(&conn, "s");
        insert_edge(&conn, scope, snap, path, parse, 1, "hash-source", "exact");
        insert_edge(
            &conn,
            scope,
            snap,
            path,
            parse,
            1,
            "hash-source",
            "name_only",
        );

        let default_report =
            blast_radius(&conn, scope, "hash-source", 3, false).expect("blast radius");
        assert_eq!(default_report.layers.len(), 2);
        assert_eq!(default_report.layers[1].symbols, vec!["hash-caller"]);
        assert_eq!(default_report.total_impacted, 2);

        let with_name_only =
            blast_radius(&conn, scope, "hash-source", 3, true).expect("blast radius");
        assert_eq!(with_name_only.total_impacted, 2, "同一 caller 去重后不变");
    }

    #[test]
    fn blast_radius_walks_multiple_layers() {
        let conn = setup_conn();
        let snap = insert_snapshot(&conn, 1, "t1");
        let path = insert_path(&conn, "a.c");
        let parse = insert_parse(&conn, snap, path, 1);
        insert_symbol(&conn, parse, 1, "hash-a", "a");
        insert_symbol(&conn, parse, 2, "hash-b", "b");
        insert_symbol(&conn, parse, 3, "hash-c", "c");
        let scope = open_scope(&conn, "s");
        // c → b → a：a 的影响半径第 1 层 b、第 2 层 c
        insert_edge(&conn, scope, snap, path, parse, 2, "hash-a", "exact");
        insert_edge(
            &conn,
            scope,
            snap,
            path,
            parse,
            3,
            "hash-b",
            "import_resolved",
        );

        let report = blast_radius(&conn, scope, "hash-a", 3, false).expect("blast radius");
        assert_eq!(report.layers.len(), 3);
        assert_eq!(report.layers[0].symbols, vec!["hash-a"]);
        assert_eq!(report.layers[1].symbols, vec!["hash-b"]);
        assert_eq!(report.layers[2].symbols, vec!["hash-c"]);
        assert_eq!(report.total_impacted, 3);
    }

    #[test]
    fn blast_radius_respects_max_depth() {
        let conn = setup_conn();
        let snap = insert_snapshot(&conn, 1, "t1");
        let path = insert_path(&conn, "a.c");
        let parse = insert_parse(&conn, snap, path, 1);
        insert_symbol(&conn, parse, 1, "hash-a", "a");
        insert_symbol(&conn, parse, 2, "hash-b", "b");
        let scope = open_scope(&conn, "s");
        insert_edge(&conn, scope, snap, path, parse, 2, "hash-a", "exact");

        let report = blast_radius(&conn, scope, "hash-a", 0, false).expect("blast radius");
        assert_eq!(report.layers.len(), 1);
        assert_eq!(report.layers[0].symbols, vec!["hash-a"]);
        assert_eq!(report.total_impacted, 1);
    }

    #[test]
    fn blast_radius_unknown_source_returns_empty_structure() {
        let conn = setup_conn();
        let scope = open_scope(&conn, "s");
        let report = blast_radius(&conn, scope, "hash-ghost", 3, false).expect("blast radius");
        assert_eq!(report.layers.len(), 1);
        assert!(report.layers[0].symbols.is_empty());
        assert_eq!(report.total_impacted, 0);
    }

    #[test]
    fn blast_radius_respects_scope_boundary() {
        let conn = setup_conn();
        let snap = insert_snapshot(&conn, 1, "t1");
        let path = insert_path(&conn, "a.c");
        let parse = insert_parse(&conn, snap, path, 1);
        insert_symbol(&conn, parse, 1, "hash-caller", "caller");
        insert_symbol(&conn, parse, 2, "hash-source", "source");
        let scope_a = open_scope(&conn, "scope-a");
        let scope_b = open_scope(&conn, "scope-b");
        insert_edge(&conn, scope_a, snap, path, parse, 1, "hash-source", "exact");

        let report = blast_radius(&conn, scope_a, "hash-source", 3, false).expect("blast radius");
        assert_eq!(report.total_impacted, 2);
        let other = blast_radius(&conn, scope_b, "hash-source", 3, false).expect("blast radius");
        assert_eq!(other.total_impacted, 1, "scope_b 无边，只剩源符号");
    }
}
