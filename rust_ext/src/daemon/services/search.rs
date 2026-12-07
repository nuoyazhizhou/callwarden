//! `cw search` 的本地查询与兼容输出。

use rusqlite::{params, Connection, Row};
use serde_json::{json, Map, Value};

/// 从当前快照搜索符号。
///
/// 查询语义与 Python `db_query.search_symbols` 的最终 LIKE 路径一致：
/// workspace 隔离、归档文件过滤、kind 可选过滤，以及稳定排序。
pub fn query_local_search(
    conn: &Connection,
    workspace_id: i64,
    query: &str,
    kind: Option<&str>,
    limit: usize,
) -> Result<Value, String> {
    if limit == 0 {
        return Ok(Value::Array(Vec::new()));
    }

    // CG-C2（决策 3）：graph.db 无 symbols/symbols_fts，改走 blob_symbols FTS5 trigram
    if table_present(conn, "blob_symbols") {
        return query_graph_search(conn, query, kind, limit);
    }

    if let Ok(fts_query) = build_fts_query(query) {
        if let Ok(value) = query_local_search_fts(conn, workspace_id, &fts_query, kind, limit) {
            return Ok(value);
        }
    }
    query_local_search_like(conn, workspace_id, query, kind, limit)
}

/// 目标库是否含指定表（graph.db 与 legacy 单库的分派依据）。
pub fn table_present(conn: &Connection, name: &str) -> bool {
    conn.query_row(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
        [name],
        |row| row.get::<_, i64>(0),
    )
    .map(|count| count > 0)
    .unwrap_or(false)
}

/// graph.db 符号搜索（`codegraph-cutover-plan.md` §9 决策 3）。
///
/// - 索引：`blob_symbols_fts`（FTS5 trigram，external-content）；
/// - 可见集：每个 repo 最新 snapshot 的 `snapshot_entries` ∪ `overlay_entries`
///   （`blob_id IS NOT NULL`），经 `blob_parses(status='ok')` 关联 `blob_symbols`；
/// - `build_fts_query` 对 CJK / <3 字符返回 Err ⇒ 沿用 legacy 语义走 LIKE 回退；
/// - 输出列序与 [`search_row_to_json`] 对齐（`module_path` 由 `rel_path` 派生）。
pub fn query_graph_search(
    conn: &Connection,
    query: &str,
    kind: Option<&str>,
    limit: usize,
) -> Result<Value, String> {
    if limit == 0 {
        return Ok(Value::Array(Vec::new()));
    }

    // 可见集 CTE：最新快照 + 未提交 overlay（blob_id NULL 表示路径已删除）
    let visible = "
        WITH visible AS (
            SELECT e.path_id AS path_id, e.blob_id AS blob_id
            FROM snapshot_entries e
            JOIN snapshots sn ON sn.snapshot_id = e.snapshot_id
            WHERE sn.snapshot_id = (
                SELECT MAX(s2.snapshot_id) FROM snapshots s2 WHERE s2.repo_id = sn.repo_id
            )
            UNION
            SELECT o.path_id AS path_id, o.blob_id AS blob_id
            FROM overlay_entries o
            WHERE o.blob_id IS NOT NULL
        )
    ";
    let select_cols = "
        SELECT DISTINCT
            bs.local_qualified_name,
            '' AS module_path,
            bs.start_line,
            bs.end_line,
            bs.depth,
            bs.name,
            bs.kind,
            COALESCE(bs.signature, ''),
            0,
            p.rel_path
    ";

    if let Ok(fts_query) = build_fts_query(query) {
        let base = format!(
            "{visible}{select_cols}
             FROM blob_symbols_fts f
             JOIN blob_symbols bs ON bs.rowid = f.rowid
             JOIN blob_parses bp ON bp.parse_id = bs.parse_id AND bp.status = 'ok'
             JOIN visible v ON v.blob_id = bp.blob_id
             JOIN paths p ON p.path_id = v.path_id
             WHERE blob_symbols_fts MATCH ?1"
        );
        if let Ok(value) = run_graph_query(conn, &base, kind, limit, &fts_query) {
            return Ok(value);
        }
    }

    // CJK / <3 字符：LIKE 回退（与 legacy query_local_search_like 同语义）
    let pattern = format!("%{query}%");
    let base = format!(
        "{visible}{select_cols}
         FROM blob_symbols bs
         JOIN blob_parses bp ON bp.parse_id = bs.parse_id AND bp.status = 'ok'
         JOIN visible v ON v.blob_id = bp.blob_id
         JOIN paths p ON p.path_id = v.path_id
         WHERE (bs.name LIKE ?1 OR bs.local_qualified_name LIKE ?1)"
    );
    run_graph_query(conn, &base, kind, limit, &pattern)
}

/// 执行 graph 搜索 SQL，按 kind/limit 追加谓词与稳定排序。
fn run_graph_query(
    conn: &Connection,
    base_sql: &str,
    kind: Option<&str>,
    limit: usize,
    first_param: &str,
) -> Result<Value, String> {
    let mut values: Vec<rusqlite::types::Value> = vec![rusqlite::types::Value::Text(
        first_param.to_string(),
    )];
    let sql = if let Some(kind) = kind {
        values.push(rusqlite::types::Value::Text(kind.to_string()));
        values.push(rusqlite::types::Value::Integer(limit as i64));
        format!(
            "{base_sql}
             AND bs.kind = ?2
             ORDER BY bs.kind, bs.depth DESC, p.rel_path, bs.start_line
             LIMIT ?3"
        )
    } else {
        values.push(rusqlite::types::Value::Integer(limit as i64));
        format!(
            "{base_sql}
             ORDER BY bs.kind, bs.depth DESC, p.rel_path, bs.start_line
             LIMIT ?2"
        )
    };
    let mut stmt = conn
        .prepare(&sql)
        .map_err(|error| format!("cannot prepare graph symbol search: {error}"))?;
    let mapped = stmt
        .query_map(
            rusqlite::params_from_iter(values.iter()),
            search_row_to_json,
        )
        .map_err(|error| format!("cannot query graph symbols: {error}"))?;
    let mut rows = Vec::new();
    for row in mapped {
        let mut value =
            row.map_err(|error| format!("cannot read graph symbol search row: {error}"))?;
        fill_module_path(&mut value);
        rows.push(value);
    }
    Ok(Value::Array(rows))
}

/// 由 `file_path` 派生 legacy 同款 `module_path`（去扩展名、路径分隔符转点）。
fn fill_module_path(value: &mut Value) {
    let Some(object) = value.as_object_mut() else {
        return;
    };
    let file_path = object
        .get("file_path")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .replace('\\', "/");
    let stem = match file_path.rfind('.') {
        Some(index) if index > 0 => &file_path[..index],
        _ => file_path.as_str(),
    };
    object.insert(
        "module_path".to_string(),
        Value::String(stem.replace('/', ".")),
    );
}

fn query_local_search_fts(
    conn: &Connection,
    workspace_id: i64,
    query: &str,
    kind: Option<&str>,
    limit: usize,
) -> Result<Value, String> {
    let base_sql = "
        SELECT DISTINCT
            s.qualified_name,
            s.module_path,
            s.start_line,
            s.end_line,
            s.depth,
            s.name,
            s.kind,
            COALESCE(s.signature, ''),
            COALESCE(s.has_comment, 0),
            fi.rel_path
        FROM symbols_fts
        JOIN symbols s ON s.id = symbols_fts.rowid
        JOIN file_instances fi ON s.file_instance_id = fi.id
        WHERE fi.workspace_id = ?1
          AND fi.status != 'archived'
          AND symbols_fts MATCH ?2
    ";
    query_search_rows(conn, base_sql, workspace_id, query, kind, limit)
}

fn query_local_search_like(
    conn: &Connection,
    workspace_id: i64,
    query: &str,
    kind: Option<&str>,
    limit: usize,
) -> Result<Value, String> {
    let pattern = format!("%{query}%");
    let base_sql = "
        SELECT
            s.qualified_name,
            s.module_path,
            s.start_line,
            s.end_line,
            s.depth,
            s.name,
            s.kind,
            COALESCE(s.signature, ''),
            COALESCE(s.has_comment, 0),
            fi.rel_path
        FROM symbols s
        JOIN file_instances fi ON s.file_instance_id = fi.id
        WHERE fi.workspace_id = ?1
          AND fi.status != 'archived'
          AND (s.qualified_name LIKE ?2 OR s.name LIKE ?2)
    ";
    query_search_rows(conn, base_sql, workspace_id, &pattern, kind, limit)
}

fn query_search_rows(
    conn: &Connection,
    base_sql: &str,
    workspace_id: i64,
    query: &str,
    kind: Option<&str>,
    limit: usize,
) -> Result<Value, String> {
    let mut rows = Vec::new();
    if let Some(kind) = kind {
        let sql = format!(
            "{base_sql}
             AND s.kind = ?3
             ORDER BY s.kind, s.depth DESC, fi.rel_path, s.start_line
             LIMIT ?4"
        );
        let mut stmt = conn
            .prepare(&sql)
            .map_err(|error| format!("cannot prepare local symbol search: {error}"))?;
        let mapped = stmt
            .query_map(
                params![workspace_id, query, kind, limit as i64],
                search_row_to_json,
            )
            .map_err(|error| format!("cannot query local symbols: {error}"))?;
        for row in mapped {
            rows.push(
                row.map_err(|error| format!("cannot read local symbol search row: {error}"))?,
            );
        }
    } else {
        let sql = format!(
            "{base_sql}
             ORDER BY s.kind, s.depth DESC, fi.rel_path, s.start_line
             LIMIT ?3"
        );
        let mut stmt = conn
            .prepare(&sql)
            .map_err(|error| format!("cannot prepare local symbol search: {error}"))?;
        let mapped = stmt
            .query_map(
                params![workspace_id, query, limit as i64],
                search_row_to_json,
            )
            .map_err(|error| format!("cannot query local symbols: {error}"))?;
        for row in mapped {
            rows.push(
                row.map_err(|error| format!("cannot read local symbol search row: {error}"))?,
            );
        }
    }

    Ok(Value::Array(rows))
}

fn build_fts_query(query: &str) -> Result<String, String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    for character in query.chars() {
        if character.is_ascii_alphanumeric() || character == '_' {
            current.push(character);
        } else if !current.is_empty() {
            tokens.push(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    let valid = tokens
        .into_iter()
        .filter(|token| token.chars().count() >= 3)
        .map(|token| format!("\"{token}\""))
        .collect::<Vec<_>>();
    if valid.is_empty() {
        return Err("all tokens shorter than 3 chars".to_string());
    }
    Ok(valid.join(" "))
}

fn search_row_to_json(row: &Row<'_>) -> rusqlite::Result<Value> {
    Ok(json!({
        "qualified_name": row.get::<_, String>(0)?,
        "module_path": row.get::<_, String>(1)?,
        "start_line": row.get::<_, i64>(2)?,
        "end_line": row.get::<_, i64>(3)?,
        "depth": row.get::<_, i64>(4)?,
        "name": row.get::<_, String>(5)?,
        "kind": row.get::<_, String>(6)?,
        "signature": row.get::<_, String>(7)?,
        "has_comment": row.get::<_, i64>(8)? != 0,
        "file_path": row.get::<_, String>(9)?,
    }))
}

/// 统一 daemon GraphStore 与本地 SQLite 的字段名和缺省字段。
pub fn normalize_search_results(value: Value) -> Result<Value, String> {
    let values = value
        .as_array()
        .ok_or_else(|| "search result must be a JSON array".to_string())?;
    let mut normalized = Vec::with_capacity(values.len());

    for item in values {
        let mut object = item
            .as_object()
            .cloned()
            .ok_or_else(|| "search result item must be a JSON object".to_string())?;
        if !object.contains_key("file_path") {
            let file_path = object
                .get("file_rel_path")
                .cloned()
                .unwrap_or_else(|| Value::String(String::new()));
            object.insert("file_path".to_string(), file_path);
        }
        object
            .entry("signature".to_string())
            .or_insert_with(|| Value::String(String::new()));
        object
            .entry("has_comment".to_string())
            .or_insert(Value::Bool(false));
        normalized.push(Value::Object(object));
    }
    Ok(Value::Array(normalized))
}

/// 按 Python `cw search` 的默认中文输出格式渲染结果。
pub fn format_search_output(
    value: &Value,
    query: &str,
    kind: Option<&str>,
    limit: usize,
) -> Result<String, String> {
    let symbols = value
        .as_array()
        .ok_or_else(|| "search result must be a JSON array".to_string())?;
    let kind_info = kind
        .map(|value| format!("（类型: {value}）"))
        .unwrap_or_default();
    let mut lines = vec![
        format!(
            "搜索结果: '{query}' {kind_info}（共 {} 个，显示前 {} 个）:",
            symbols.len(),
            limit.min(symbols.len())
        ),
        String::new(),
    ];

    for (index, symbol) in symbols.iter().take(limit).enumerate() {
        let object = symbol
            .as_object()
            .ok_or_else(|| "search result item must be a JSON object".to_string())?;
        let depth = json_i64(object, "depth")?;
        let depth = if depth >= 0 {
            depth.to_string()
        } else {
            "?".to_string()
        };
        let has_comment = json_boolish(object, "has_comment");
        let comment_mark = if has_comment { "✓" } else { " " };
        let symbol_kind = json_str(object, "kind")?;
        let qualified_name = json_str(object, "qualified_name")?;
        let file_path = json_str(object, "file_path")?;
        let start_line = json_i64(object, "start_line")?;
        lines.push(format!(
            "  [{:3}] depth={:>3} [{comment_mark}] {:8} {qualified_name}",
            index + 1,
            depth,
            symbol_kind
        ));
        lines.push(format!("         {file_path}:{start_line}"));

        let signature = object
            .get("signature")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .chars()
            .take(50)
            .collect::<String>();
        if !signature.is_empty() {
            lines.push(format!("         {signature}"));
        }
    }

    if symbols.len() >= limit {
        lines.push(String::new());
        lines.push("... 用 --search-limit N 调整显示数量".to_string());
    }
    Ok(lines.join("\n"))
}

fn json_str<'a>(object: &'a Map<String, Value>, key: &str) -> Result<&'a str, String> {
    object
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("search result field {key:?} must be a string"))
}

fn json_i64(object: &Map<String, Value>, key: &str) -> Result<i64, String> {
    object
        .get(key)
        .and_then(Value::as_i64)
        .ok_or_else(|| format!("search result field {key:?} must be an integer"))
}

fn json_boolish(object: &Map<String, Value>, key: &str) -> bool {
    match object.get(key) {
        Some(Value::Bool(value)) => *value,
        Some(Value::Number(value)) => value.as_i64().unwrap_or_default() != 0,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> (Connection, i64) {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "
            CREATE TABLE file_instances (
                id INTEGER PRIMARY KEY,
                workspace_id INTEGER NOT NULL,
                rel_path TEXT NOT NULL,
                status TEXT NOT NULL
            );
            CREATE TABLE symbols (
                id INTEGER PRIMARY KEY,
                file_instance_id INTEGER NOT NULL,
                qualified_name TEXT NOT NULL,
                module_path TEXT NOT NULL,
                start_line INTEGER NOT NULL,
                end_line INTEGER NOT NULL,
                depth INTEGER NOT NULL,
                name TEXT NOT NULL,
                kind TEXT NOT NULL,
                signature TEXT,
                has_comment INTEGER
            );
            INSERT INTO file_instances VALUES
                (1, 7, 'a.py', 'active'),
                (2, 8, 'other.py', 'active'),
                (3, 7, 'archived.py', 'archived');
            INSERT INTO symbols VALUES
                (1, 1, 'a.alpha', 'a', 1, 3, 0, 'alpha', 'fn', 'alpha()', 1),
                (2, 1, 'a.AlphaType', 'a', 5, 8, -1, 'AlphaType', 'class', '', 0),
                (3, 2, 'other.alpha', 'other', 1, 2, 0, 'alpha', 'fn', '', 0),
                (4, 3, 'archived.alpha', 'archived', 1, 2, 0, 'alpha', 'fn', '', 0);
            ",
        )
        .unwrap();
        (conn, 7)
    }

    #[test]
    fn local_search_is_workspace_scoped_and_stably_sorted() {
        let (conn, workspace_id) = fixture();
        let result = query_local_search(&conn, workspace_id, "alpha", None, 50).unwrap();
        let rows = result.as_array().unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0]["qualified_name"], "a.AlphaType");
        assert_eq!(rows[1]["qualified_name"], "a.alpha");
        assert_eq!(rows[1]["file_path"], "a.py");
    }

    #[test]
    fn local_search_applies_kind_and_limit() {
        let (conn, workspace_id) = fixture();
        let result = query_local_search(&conn, workspace_id, "alpha", Some("fn"), 1).unwrap();
        let rows = result.as_array().unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["qualified_name"], "a.alpha");
    }

    #[test]
    fn daemon_results_receive_compatibility_fields() {
        let value = json!([{
            "qualified_name": "a.alpha",
            "kind": "fn",
            "depth": 0,
            "start_line": 1,
            "file_rel_path": "a.py"
        }]);
        let normalized = normalize_search_results(value).unwrap();
        assert_eq!(normalized[0]["file_path"], "a.py");
        assert_eq!(normalized[0]["signature"], "");
        assert_eq!(normalized[0]["has_comment"], false);
    }

    #[test]
    fn output_matches_python_layout() {
        let value = json!([{
            "qualified_name": "a.alpha",
            "kind": "fn",
            "depth": 0,
            "start_line": 1,
            "file_path": "a.py",
            "signature": "alpha()",
            "has_comment": true
        }]);
        let output = format_search_output(&value, "alpha", Some("fn"), 50).unwrap();
        assert!(output.starts_with("搜索结果: 'alpha' （类型: fn）（共 1 个，显示前 1 个）:\n\n"));
        assert!(output.contains("[✓] fn       a.alpha"));
        assert!(output.contains("a.py:1"));
        assert!(output.ends_with("alpha()"));
    }

    #[test]
    fn fts_query_matches_python_token_filtering() {
        assert_eq!(
            build_fts_query("alpha::beta-xy").unwrap(),
            "\"alpha\" \"beta\""
        );
        assert!(build_fts_query("a::xy").is_err());
        assert!(build_fts_query("中文").is_err());
    }

    // ============================================
    // CG-C2：graph.db FTS5 trigram 检索
    // ============================================

    /// graph K 层 fixture：最新 snapshot(repo 1) 含 a.py/other.py，与 legacy
    /// `fixture()` 同一批符号（archived.py 不进快照，等价 legacy 的 status 过滤）。
    fn graph_fixture() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        crate::daemon::graph_store::schema::ensure_graph_schema(&conn).expect("graph schema");
        conn.execute_batch(
            "
            INSERT INTO snapshots
                (snapshot_id, repo_id, commit_sha, tree_sha, manifest_hash,
                 ignore_rules_hash, created_at)
            VALUES (1, 1, 'c1', 't1', 'm1', 'r1', 1.0);
            INSERT INTO paths (path_id, rel_path) VALUES
                (1, 'a.py'), (2, 'other.py');
            INSERT INTO snapshot_entries VALUES
                (1, 1, 10, 33188), (1, 2, 20, 33188);
            INSERT INTO blob_parses
                (parse_id, blob_id, language, parser_fingerprint, status)
            VALUES (1, 10, 'python', 'fp', 'ok'), (2, 20, 'python', 'fp', 'ok');
            INSERT INTO blob_symbols VALUES
                (1, 1, 'h1', 'alpha', 'a.alpha', NULL, 'fn', 'public',
                 1, 3, 0, 0, 'alpha()', 0),
                (1, 2, 'h2', 'GammaType', 'a.GammaType', NULL, 'class', 'public',
                 5, 8, 0, 0, '', -1),
                (2, 1, 'h3', 'alpha', 'other.alpha', NULL, 'fn', 'public',
                 1, 2, 0, 0, '', 0);
            ",
        )
        .expect("graph fixture");
        conn
    }

    fn key_set(value: &Value) -> std::collections::BTreeSet<(String, String, i64)> {
        value
            .as_array()
            .expect("数组")
            .iter()
            .map(|row| {
                (
                    row["file_path"].as_str().unwrap_or_default().to_string(),
                    row["qualified_name"].as_str().unwrap_or_default().to_string(),
                    row["start_line"].as_i64().unwrap_or_default(),
                )
            })
            .collect()
    }

    /// 同构语料：legacy（symbols + symbols_fts unicode61）与 graph（K 层 + FTS5 trigram）
    /// 各 300 个互不为子串的符号，用于度量“同 token 语义”下的 Top-N 命中集合差异。
    fn comparable_corpora(count: usize) -> (Connection, Connection, i64) {
        let legacy = Connection::open_in_memory().unwrap();
        legacy
            .execute_batch(
                "CREATE TABLE file_instances (
                    id INTEGER PRIMARY KEY,
                    workspace_id INTEGER NOT NULL,
                    rel_path TEXT NOT NULL,
                    status TEXT NOT NULL
                );
                CREATE TABLE symbols (
                    id INTEGER PRIMARY KEY,
                    file_instance_id INTEGER NOT NULL,
                    qualified_name TEXT NOT NULL,
                    module_path TEXT NOT NULL,
                    start_line INTEGER NOT NULL,
                    end_line INTEGER NOT NULL,
                    depth INTEGER NOT NULL,
                    name TEXT NOT NULL,
                    kind TEXT NOT NULL,
                    signature TEXT,
                    has_comment INTEGER
                );
                CREATE VIRTUAL TABLE symbols_fts USING fts5(
                    name, qualified_name,
                    content='symbols', content_rowid='id', tokenize='unicode61'
                );",
            )
            .unwrap();
        let graph = Connection::open_in_memory().unwrap();
        crate::daemon::graph_store::schema::ensure_graph_schema(&graph).expect("graph schema");
        graph
            .execute_batch("INSERT INTO snapshots VALUES (1, 1, 'c', 't', 'm', 'r', 1.0)")
            .unwrap();

        let files = (count + 9) / 10;
        for file_index in 0..files {
            let rel_path = format!("f{file_index:03}.rs");
            legacy
                .execute(
                    "INSERT INTO file_instances (id, workspace_id, rel_path, status)
                     VALUES (?1, 7, ?2, 'active')",
                    rusqlite::params![file_index as i64 + 1, rel_path],
                )
                .unwrap();
            graph
                .execute(
                    "INSERT INTO paths (path_id, rel_path) VALUES (?1, ?2)",
                    rusqlite::params![file_index as i64 + 1, rel_path],
                )
                .unwrap();
            graph
                .execute(
                    "INSERT INTO snapshot_entries VALUES (1, ?1, ?2, 33188)",
                    rusqlite::params![file_index as i64 + 1, file_index as i64 + 1000],
                )
                .unwrap();
            graph
                .execute(
                    "INSERT INTO blob_parses
                        (parse_id, blob_id, language, parser_fingerprint, status)
                     VALUES (?1, ?2, 'rust', 'fp', 'ok')",
                    rusqlite::params![file_index as i64 + 1, file_index as i64 + 1000],
                )
                .unwrap();
        }
        for index in 0..count {
            let name = format!("sym_{index:04}");
            let file_index = index / 10;
            let line = index % 10 + 1;
            let kind = if index % 3 == 0 { "class" } else { "fn" };
            legacy
                .execute(
                    "INSERT INTO symbols
                        (id, file_instance_id, qualified_name, module_path,
                         start_line, end_line, depth, name, kind, signature, has_comment)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?5, 0, ?6, ?7, '', 0)",
                    rusqlite::params![
                        index as i64 + 1,
                        file_index as i64 + 1,
                        format!("f{file_index:03}.{name}"),
                        format!("f{file_index:03}"),
                        line as i64,
                        name,
                        kind
                    ],
                )
                .unwrap();
            graph
                .execute(
                    "INSERT INTO blob_symbols
                        (parse_id, local_id, symbol_hash, name, local_qualified_name,
                         kind, visibility, start_line, end_line, start_col, end_col,
                         signature, depth)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'public', ?7, ?7, 0, 0, '', 0)",
                    rusqlite::params![
                        file_index as i64 + 1,
                        (index % 10) as i64 + 1,
                        format!("h{index:04}"),
                        name,
                        format!("f{file_index:03}.{name}"),
                        kind,
                        line as i64
                    ],
                )
                .unwrap();
        }
        legacy
            .execute_batch("INSERT INTO symbols_fts(symbols_fts) VALUES('rebuild')")
            .unwrap();
        (legacy, graph, 7)
    }

    /// 验收：graph 与 legacy 的 Top-N 命中集合差异 ≤1%（300 符号 × 7 查询，Top-20）
    #[test]
    fn graph_search_top_n_matches_legacy_within_one_percent() {
        let (legacy, graph, workspace_id) = comparable_corpora(300);
        let queries = [
            "sym", "sym_0005", "sym_0042", "sym_0099", "sym_0150", "sym_0271", "sym_0299",
        ];
        let mut total_union = 0usize;
        let mut total_diff = 0usize;
        for query in queries {
            let legacy_rows = query_local_search(&legacy, workspace_id, query, None, 20).unwrap();
            let graph_rows = query_local_search(&graph, workspace_id, query, None, 20).unwrap();
            let legacy_set = key_set(&legacy_rows);
            let graph_set = key_set(&graph_rows);
            assert!(!legacy_set.is_empty(), "query {query} legacy 不应为空");
            let union: std::collections::BTreeSet<_> =
                legacy_set.union(&graph_set).cloned().collect();
            let diff: std::collections::BTreeSet<_> = legacy_set
                .symmetric_difference(&graph_set)
                .cloned()
                .collect();
            total_union += union.len();
            total_diff += diff.len();
        }
        let ratio = total_diff as f64 / total_union as f64;
        assert!(
            ratio <= 0.01,
            "Top-N 聚合差异 {ratio}（diff={total_diff}, union={total_union}）超过 1%"
        );
    }

    /// trigram 子串能力（决策 3 的增强面，不计入“同 token 语义”差异）：
    /// legacy unicode61 只匹配完整 token，trigram 可命中任意 ≥3 字符子串。
    #[test]
    fn graph_search_trigram_matches_substring_beyond_legacy_tokens() {
        let (legacy, workspace_id) = fixture();
        // legacy 生产形态：symbols_fts（unicode61，整 token 匹配）
        legacy
            .execute_batch(
                "CREATE VIRTUAL TABLE symbols_fts USING fts5(
                    name, qualified_name,
                    content='symbols', content_rowid='id', tokenize='unicode61'
                );
                INSERT INTO symbols_fts(symbols_fts) VALUES('rebuild');",
            )
            .unwrap();
        let graph = graph_fixture();
        let legacy_rows = query_local_search(&legacy, workspace_id, "lph", None, 20).unwrap();
        let graph_rows = query_local_search(&graph, workspace_id, "lph", None, 20).unwrap();
        assert!(
            legacy_rows.as_array().unwrap().is_empty(),
            "legacy token 检索不匹配子串"
        );
        assert_eq!(graph_rows.as_array().unwrap().len(), 2, "trigram 必须命中子串");
    }

    /// graph：kind 过滤与稳定排序对齐 legacy
    #[test]
    fn graph_search_applies_kind_and_stable_order() {
        let conn = graph_fixture();
        let result = query_graph_search(&conn, "alpha", Some("class"), 20).unwrap();
        let rows = result.as_array().unwrap();
        assert_eq!(rows.len(), 0, "class 符号名不含 alpha");

        let result = query_graph_search(&conn, "Gamma", Some("class"), 20).unwrap();
        let rows = result.as_array().unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["qualified_name"], "a.GammaType");

        let result = query_graph_search(&conn, "alpha", None, 20).unwrap();
        let rows = result.as_array().unwrap();
        assert_eq!(rows.len(), 2);
        // 排序 kind 升序 + rel_path + start_line
        assert_eq!(rows[0]["qualified_name"], "a.alpha");
        assert_eq!(rows[1]["qualified_name"], "other.alpha");
        // module_path 由 rel_path 派生
        assert_eq!(rows[0]["module_path"], "a");
        assert_eq!(rows[1]["file_path"], "other.py");
    }

    /// CJK 与 <3 字符：build_fts_query Err → LIKE 回退（不得返回空）
    #[test]
    fn graph_search_cjk_and_short_terms_use_like_fallback() {
        let conn = graph_fixture();
        conn.execute_batch(
            "INSERT INTO paths (path_id, rel_path) VALUES (5, 'cjk.py');
             INSERT INTO snapshot_entries VALUES (1, 5, 50, 33188);
             INSERT INTO blob_parses
                 (parse_id, blob_id, language, parser_fingerprint, status)
             VALUES (5, 50, 'python', 'fp', 'ok');
             INSERT INTO blob_symbols VALUES
                 (5, 1, 'h5', '中文函数', 'cjk.中文函数', NULL, 'fn', 'public',
                  1, 2, 0, 0, 'def 中文函数()', 0),
                 (5, 2, 'h6', 'id_util', 'cjk.id_util', NULL, 'fn', 'public',
                  3, 4, 0, 0, 'def id_util()', 0);",
        )
        .expect("CJK fixture");

        let cjk = query_local_search(&conn, 7, "中文", None, 20).unwrap();
        let rows = cjk.as_array().unwrap();
        assert_eq!(rows.len(), 1, "CJK 必须走 LIKE 且命中");
        assert_eq!(rows[0]["qualified_name"], "cjk.中文函数");

        let short = query_local_search(&conn, 7, "id", None, 20).unwrap();
        assert!(
            short
                .as_array()
                .unwrap()
                .iter()
                .any(|row| row["qualified_name"] == "cjk.id_util"),
            "<3 字符必须走 LIKE 且命中"
        );
    }

    /// overlay（未提交改动）必须进入可见集
    #[test]
    fn graph_search_includes_overlay_entries() {
        let conn = graph_fixture();
        conn.execute_batch(
            "INSERT INTO paths (path_id, rel_path) VALUES (4, 'overlay.py');
             INSERT INTO overlay_entries
                 (workspace_id, path_id, blob_id, observed_mtime_ns, observed_size)
             VALUES (7, 4, 40, 0, 0);
             INSERT INTO blob_parses
                 (parse_id, blob_id, language, parser_fingerprint, status)
             VALUES (4, 40, 'python', 'fp', 'ok');
             INSERT INTO blob_symbols VALUES
                 (4, 1, 'h4', 'alpha_overlay', 'overlay.alpha_overlay', NULL,
                  'fn', 'public', 1, 1, 0, 0, 'alpha_overlay()', 0);",
        )
        .expect("overlay fixture");
        let result = query_local_search(&conn, 7, "alpha_overlay", None, 20).unwrap();
        let rows = result.as_array().unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["file_path"], "overlay.py");
    }
}
