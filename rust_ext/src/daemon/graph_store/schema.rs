//! 图谱库 `graph.db` schema（tasks.md 12.1 / design §5.6）
//!
//! 设计基线：`.kiro/specs/architecture-adr-convergence/design.md` §5.6「图谱库表」。
//! Requirements 覆盖：
//! - **4.1 / 4.6**：graph.db 存放 Layer_K 与 Layer_H 表；对 repos / workspaces
//!   **只按整数值引用、不声明指向治理库的外键**（与
//!   [`crate::daemon::governance_store::graph_access::ensure_no_governance_foreign_keys`]
//!   守卫配套，测试钉住）；
//! - **6.3**：`blob_parses` 对 `(blob_id, language, parser_fingerprint)` 建唯一
//!   约束，写入时阻止重复解析行（并发竞争由该约束兜底）。
//!
//! ## 表清单
//!
//! - **K 层（§5.6 的 12 张新表）**：`snapshots`、`paths`、`snapshot_entries`
//!   （WITHOUT ROWID）、`overlay_entries`、`blobs`、`git_oid_cache`、
//!   `blob_parses`、`blob_symbols`、`blob_raw_calls`、`blob_imports`、
//!   `resolution_scopes`、`resolved_edges`。
//! - **H 层（11 张既有表）**：列定义与旧单库 `db/schema.py` 逐列一致
//!   （`file_versions`、`file_symbol_versions`、`call_versions`、`comments`、
//!   `symbol_summaries`、`symbol_embeddings`、`symbol_rationale`、`test_runs`、
//!   `defect_patterns`、`defect_fixes`、`archived_files`），二级索引随迁。
//!
//! ## 决策披露（交 12.3 / Planner 复核）
//!
//! 1. **全库无外键**：旧 H 表 DDL 中指向 `file_contents` / `symbol_contents` /
//!   `file_instances` / `workspaces` / `symbols` 的 FOREIGN KEY 声明不迁移——
//!   目标 K 模型（§5.6）替换了这些表，H 层数据迁移（tasks.md 12.3）按
//!   design B2 规则以 `content_hash` / `symbol_hash` 为连接键，外键一律降级为
//!   **值引用**（列全部保留）。H→H 的 `defect_fixes.pattern_id →
//!   defect_patterns` 同样按值引用处理，保持「graph.db 零外键」单规则。
//! 2. **resolved_edges 列编码**：design §5.6 以结构化伪代码给出
//!   `SymbolRef` / `ExternalRef`，本模块将其具体化为列（caller_* /
//!   callee_symbol_hash XOR callee_external_text + confidence CHECK）；
//!   12.4（跨仓库调用解析）装配时若需调整列属其合同。
//! 3. **member_snapshots**：`List OF Integer` 以 JSON 数组文本存储
//!   （`"[1,2,3]"`），解析在视图层。
//! 4. **ENUM**：design 的 ENUM 以 SQLite `CHECK` 约束表达。

use rusqlite::{Connection, OptionalExtension};

// ============================================
// 错误
// ============================================

/// graph.db schema 初始化失败。
pub const E_GRAPH_SCHEMA_FAILED: &str = "E_GRAPH_SCHEMA_FAILED";

/// schema 初始化错误。
#[derive(Debug, thiserror::Error)]
#[error("{code}: {message}")]
pub struct GraphSchemaError {
    /// 稳定错误码
    pub code: String,
    /// 人读信息
    pub message: String,
}

impl GraphSchemaError {
    fn from_sql(err: rusqlite::Error) -> Self {
        Self {
            code: E_GRAPH_SCHEMA_FAILED.to_string(),
            message: format!("graph.db schema 初始化失败: {err}"),
        }
    }
}

// ============================================
// 表清单
// ============================================

/// K 层表（design §5.6 的 12 张，创建顺序即依赖语义顺序）。
pub const GRAPH_K_TABLES: &[&str] = &[
    "snapshots",
    "paths",
    "snapshot_entries",
    "overlay_entries",
    "blobs",
    "git_oid_cache",
    "blob_parses",
    "blob_symbols",
    "blob_raw_calls",
    "blob_imports",
    "resolution_scopes",
    "resolved_edges",
];

/// H 层表（列与旧库一致，外键降级为值引用，见模块决策披露 1）。
pub const H_LAYER_TABLES: &[&str] = &[
    "file_versions",
    "file_symbol_versions",
    "call_versions",
    "comments",
    "symbol_summaries",
    "symbol_embeddings",
    "symbol_rationale",
    "test_runs",
    "defect_patterns",
    "defect_fixes",
    "archived_files",
];

// ============================================
// DDL：K 层（design §5.6 逐字段）
// ============================================

/// K 层 DDL（顺序敏感：无外键故仅逻辑顺序）。
pub const K_TABLE_DDL: &[&str] = &[
    // Snapshot：同一 tree 在同一规则下只生成一次
    "CREATE TABLE IF NOT EXISTS snapshots (
        snapshot_id INTEGER PRIMARY KEY,
        repo_id INTEGER NOT NULL,
        commit_sha TEXT,
        tree_sha TEXT NOT NULL,
        manifest_hash TEXT NOT NULL,
        ignore_rules_hash TEXT NOT NULL,
        created_at REAL NOT NULL,
        UNIQUE(repo_id, tree_sha, ignore_rules_hash)
    )",
    // PathName：路径字符串驻留，节省清单体积
    "CREATE TABLE IF NOT EXISTS paths (
        path_id INTEGER PRIMARY KEY,
        rel_path TEXT NOT NULL UNIQUE
    )",
    // SnapshotEntry：WITHOUT ROWID，清单主键
    "CREATE TABLE IF NOT EXISTS snapshot_entries (
        snapshot_id INTEGER NOT NULL,
        path_id INTEGER NOT NULL,
        blob_id INTEGER NOT NULL,
        mode INTEGER NOT NULL,
        PRIMARY KEY(snapshot_id, path_id)
    ) WITHOUT ROWID",
    // OverlayEntry：workspace 未提交改动；blob_id NULL 表示路径被删除
    "CREATE TABLE IF NOT EXISTS overlay_entries (
        workspace_id INTEGER NOT NULL,
        path_id INTEGER NOT NULL,
        blob_id INTEGER,
        observed_mtime_ns INTEGER NOT NULL,
        observed_size INTEGER NOT NULL,
        PRIMARY KEY(workspace_id, path_id)
    )",
    // Blob：规范化内容 SHA-256 去重（与 file_contents.content_hash 同口径）
    "CREATE TABLE IF NOT EXISTS blobs (
        blob_id INTEGER PRIMARY KEY,
        blob_hash TEXT NOT NULL UNIQUE,
        size INTEGER NOT NULL,
        total_lines INTEGER NOT NULL
    )",
    // GitOidCache：git OID → blob 免读文件查找缓存
    "CREATE TABLE IF NOT EXISTS git_oid_cache (
        hash_algo TEXT NOT NULL CHECK (hash_algo IN ('sha1', 'sha256')),
        git_oid TEXT NOT NULL,
        canon_rules_version TEXT NOT NULL,
        blob_id INTEGER NOT NULL,
        PRIMARY KEY(hash_algo, git_oid, canon_rules_version)
    )",
    // BlobParse：一个 blob 在一个语言与解析器版本下只解析一次（Req 6.3）
    // failure_reason：Req 6.6「status=failed 时记录原因」的落点（design §5.6
    // 结构体未列此列，按 Req 6.6 补充，见 step#1 披露——交 12.3/Planner 复核）。
    "CREATE TABLE IF NOT EXISTS blob_parses (
        parse_id INTEGER PRIMARY KEY,
        blob_id INTEGER NOT NULL,
        language TEXT NOT NULL,
        parser_fingerprint TEXT NOT NULL,
        status TEXT NOT NULL CHECK (status IN ('ok', 'failed', 'skipped_too_large')),
        failure_reason TEXT,
        UNIQUE(blob_id, language, parser_fingerprint)
    )",
    // BlobSymbol：blob 内稳定序号（按出现顺序）
    "CREATE TABLE IF NOT EXISTS blob_symbols (
        parse_id INTEGER NOT NULL,
        local_id INTEGER NOT NULL,
        symbol_hash TEXT NOT NULL,
        name TEXT NOT NULL,
        local_qualified_name TEXT NOT NULL,
        lexical_parent_local_id INTEGER,
        kind TEXT NOT NULL,
        visibility TEXT NOT NULL,
        start_line INTEGER NOT NULL,
        end_line INTEGER NOT NULL,
        start_col INTEGER NOT NULL,
        end_col INTEGER NOT NULL,
        signature TEXT NOT NULL,
        depth INTEGER NOT NULL,
        PRIMARY KEY(parse_id, local_id)
    )",
    // BlobRawCall：未解析的调用点；caller_local_id NULL 表示顶层调用
    "CREATE TABLE IF NOT EXISTS blob_raw_calls (
        parse_id INTEGER NOT NULL,
        caller_local_id INTEGER,
        callee_text TEXT NOT NULL,
        call_line INTEGER NOT NULL,
        call_ordinal INTEGER NOT NULL,
        PRIMARY KEY(parse_id, call_line, call_ordinal)
    )",
    // BlobImport
    "CREATE TABLE IF NOT EXISTS blob_imports (
        parse_id INTEGER NOT NULL,
        import_text TEXT NOT NULL,
        import_kind TEXT NOT NULL,
        PRIMARY KEY(parse_id, import_text, import_kind)
    )",
    // ResolutionScope：调用解析范围；member_snapshots 为 JSON 数组文本
    "CREATE TABLE IF NOT EXISTS resolution_scopes (
        scope_id INTEGER PRIMARY KEY,
        kind TEXT NOT NULL CHECK (kind IN ('snapshot', 'workspace_live', 'project')),
        scope_key TEXT NOT NULL UNIQUE,
        member_snapshots TEXT NOT NULL DEFAULT '[]',
        status TEXT NOT NULL CHECK (status IN ('building', 'ready', 'stale'))
    )",
    // ResolvedEdge：design SymbolRef / ExternalRef 的列编码（见披露 2）
    "CREATE TABLE IF NOT EXISTS resolved_edges (
        scope_id INTEGER NOT NULL,
        caller_snapshot_id INTEGER,
        caller_path_id INTEGER NOT NULL,
        caller_parse_id INTEGER NOT NULL,
        caller_local_id INTEGER NOT NULL,
        callee_symbol_hash TEXT,
        callee_path_id INTEGER,
        callee_parse_id INTEGER,
        callee_local_id INTEGER,
        callee_external_text TEXT,
        call_line INTEGER NOT NULL,
        confidence TEXT NOT NULL CHECK (confidence IN ('exact', 'import_resolved', 'name_only')),
        CHECK ((callee_symbol_hash IS NOT NULL) OR (callee_external_text IS NOT NULL))
    )",
];

// ============================================
// DDL：桥接层（legacy file_instance_id → K 层 path_id）
// ============================================

/// `file_instance_map` 桥接表 DDL（cutover-plan §9 决策 1 逐字，不得改写）。
///
/// 语义：每 `(workspace_id, path_id)` 一个当前 legacy 实例；`file_versions`
/// **不扩列**（H 层「列与旧库逐列一致」为冻结决策，见 `migrate_h_layer` 不漂移单测）。
pub const FILE_INSTANCE_MAP_DDL: &[&str] = &[
    "CREATE TABLE IF NOT EXISTS file_instance_map (
        file_instance_id INTEGER PRIMARY KEY,
        workspace_id     INTEGER NOT NULL,
        path_id          INTEGER NOT NULL,
        archived         INTEGER NOT NULL DEFAULT 0,
        UNIQUE (workspace_id, path_id)
    )",
    "CREATE INDEX IF NOT EXISTS idx_fim_ws_path ON file_instance_map (workspace_id, path_id)",
];

// ============================================
// DDL：H 层（列与旧库一致；外键降级为值引用，见披露 1）
// ============================================

/// H 层 DDL（含旧库二级索引）。
pub const H_TABLE_DDL: &[&str] = &[
    "CREATE TABLE IF NOT EXISTS comments (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        symbol_hash TEXT NOT NULL,
        comment_type TEXT DEFAULT 'doc',
        content TEXT DEFAULT '',
        created_at REAL NOT NULL
    )",
    "CREATE INDEX IF NOT EXISTS idx_comments_hash ON comments(symbol_hash)",
    "CREATE TABLE IF NOT EXISTS file_versions (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        file_instance_id INTEGER NOT NULL,
        version_num INTEGER NOT NULL,
        content_hash TEXT NOT NULL,
        mtime REAL NOT NULL,
        total_lines INTEGER DEFAULT 0,
        parsed_at REAL NOT NULL,
        is_current INTEGER DEFAULT 1,
        is_deleted INTEGER DEFAULT 0,
        commit_hash TEXT DEFAULT '',
        ast_cache BLOB DEFAULT NULL
    )",
    "CREATE INDEX IF NOT EXISTS idx_file_versions_instance ON file_versions(file_instance_id)",
    "CREATE INDEX IF NOT EXISTS idx_file_versions_hash ON file_versions(content_hash)",
    "CREATE INDEX IF NOT EXISTS idx_file_versions_current ON file_versions(is_current)",
    "CREATE INDEX IF NOT EXISTS idx_file_versions_commit ON file_versions(commit_hash)",
    "CREATE TABLE IF NOT EXISTS file_symbol_versions (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        file_version_id INTEGER NOT NULL,
        symbol_hash TEXT NOT NULL,
        qualified_name TEXT NOT NULL,
        start_line INTEGER NOT NULL,
        end_line INTEGER NOT NULL,
        module_path TEXT DEFAULT '',
        depth INTEGER DEFAULT -1,
        is_deleted INTEGER DEFAULT 0
    )",
    "CREATE INDEX IF NOT EXISTS idx_file_symbol_versions_file ON file_symbol_versions(file_version_id)",
    "CREATE INDEX IF NOT EXISTS idx_file_symbol_versions_hash ON file_symbol_versions(symbol_hash)",
    "CREATE INDEX IF NOT EXISTS idx_file_symbol_versions_qualified ON file_symbol_versions(qualified_name)",
    "CREATE TABLE IF NOT EXISTS call_versions (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        file_version_id INTEGER NOT NULL,
        caller_qualified TEXT NOT NULL,
        caller_hash TEXT DEFAULT '',
        callee_name TEXT NOT NULL,
        callee_module TEXT DEFAULT '',
        callee_qualified TEXT DEFAULT '',
        callee_file TEXT DEFAULT '',
        call_line INTEGER DEFAULT 0,
        is_cross_file INTEGER DEFAULT 0
    )",
    "CREATE INDEX IF NOT EXISTS idx_call_versions_file ON call_versions(file_version_id)",
    "CREATE INDEX IF NOT EXISTS idx_call_versions_caller ON call_versions(caller_qualified)",
    "CREATE INDEX IF NOT EXISTS idx_call_versions_callee_current ON call_versions(callee_qualified, file_version_id) WHERE caller_qualified != ''",
    "CREATE TABLE IF NOT EXISTS symbol_summaries (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        symbol_hash TEXT NOT NULL,
        summary TEXT NOT NULL,
        model TEXT DEFAULT 'manual',
        version INTEGER NOT NULL DEFAULT 1,
        is_current INTEGER NOT NULL DEFAULT 1,
        created_at REAL NOT NULL
    )",
    "CREATE INDEX IF NOT EXISTS idx_summaries_hash ON symbol_summaries(symbol_hash)",
    "CREATE INDEX IF NOT EXISTS idx_summaries_current ON symbol_summaries(is_current)",
    "CREATE TABLE IF NOT EXISTS symbol_embeddings (
        symbol_hash TEXT PRIMARY KEY,
        embedding BLOB NOT NULL,
        model_version TEXT NOT NULL DEFAULT 'jina-v2-base-code',
        dim INTEGER NOT NULL DEFAULT 768,
        embedded_at REAL NOT NULL
    )",
    "CREATE INDEX IF NOT EXISTS idx_embeddings_model ON symbol_embeddings(model_version)",
    "CREATE TABLE IF NOT EXISTS symbol_rationale (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        file_version_id INTEGER NOT NULL,
        file_instance_id INTEGER NOT NULL DEFAULT 0,
        symbol_hash TEXT NOT NULL DEFAULT '',
        qualified_name TEXT NOT NULL DEFAULT '',
        line INTEGER NOT NULL DEFAULT 0,
        prefix TEXT NOT NULL DEFAULT '',
        text TEXT NOT NULL DEFAULT ''
    )",
    "CREATE INDEX IF NOT EXISTS idx_symbol_rationale_version_qualified ON symbol_rationale(file_version_id, qualified_name)",
    "CREATE INDEX IF NOT EXISTS idx_symbol_rationale_hash ON symbol_rationale(symbol_hash)",
    "CREATE TABLE IF NOT EXISTS test_runs (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        workspace_id INTEGER NOT NULL,
        test_fn_id INTEGER NOT NULL,
        test_name TEXT NOT NULL,
        test_class TEXT DEFAULT '',
        test_file TEXT DEFAULT '',
        status TEXT NOT NULL,
        duration_ms REAL DEFAULT 0,
        error_message TEXT DEFAULT '',
        error_type TEXT DEFAULT '',
        ci_run_id TEXT DEFAULT '',
        ci_url TEXT DEFAULT '',
        run_at REAL NOT NULL
    )",
    "CREATE INDEX IF NOT EXISTS idx_test_runs_workspace ON test_runs(workspace_id, run_at)",
    "CREATE INDEX IF NOT EXISTS idx_test_runs_test ON test_runs(test_fn_id, run_at)",
    "CREATE INDEX IF NOT EXISTS idx_test_runs_status ON test_runs(status, run_at)",
    "CREATE INDEX IF NOT EXISTS idx_test_runs_ci ON test_runs(ci_run_id)",
    "CREATE TABLE IF NOT EXISTS defect_patterns (
        pattern_id TEXT PRIMARY KEY,
        category TEXT NOT NULL,
        description TEXT NOT NULL,
        detection_rule TEXT DEFAULT '',
        fix_template TEXT DEFAULT '',
        severity TEXT DEFAULT 'warn',
        learned_from TEXT DEFAULT '',
        case_count INTEGER DEFAULT 0,
        created_at REAL NOT NULL
    )",
    "CREATE INDEX IF NOT EXISTS idx_defect_patterns_category ON defect_patterns(category)",
    "CREATE INDEX IF NOT EXISTS idx_defect_patterns_severity ON defect_patterns(severity)",
    "CREATE TABLE IF NOT EXISTS defect_fixes (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        pattern_id TEXT,
        symbol_hash TEXT DEFAULT '',
        before_hash TEXT DEFAULT '',
        after_hash TEXT DEFAULT '',
        fix_diff TEXT DEFAULT '',
        effectiveness REAL DEFAULT 0.0,
        created_at REAL NOT NULL
    )",
    "CREATE INDEX IF NOT EXISTS idx_defect_fixes_pattern ON defect_fixes(pattern_id)",
    "CREATE INDEX IF NOT EXISTS idx_defect_fixes_symbol ON defect_fixes(symbol_hash)",
    "CREATE TABLE IF NOT EXISTS archived_files (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        file_instance_id INTEGER NOT NULL,
        workspace_id INTEGER NOT NULL,
        rel_path TEXT NOT NULL,
        abs_path TEXT NOT NULL,
        content_hash TEXT DEFAULT '',
        symbol_count INTEGER DEFAULT 0,
        call_count INTEGER DEFAULT 0,
        archive_reason TEXT DEFAULT '',
        archived_at REAL NOT NULL
    )",
    "CREATE INDEX IF NOT EXISTS idx_archived_files_instance ON archived_files(file_instance_id)",
    "CREATE INDEX IF NOT EXISTS idx_archived_files_workspace ON archived_files(workspace_id)",
    "CREATE INDEX IF NOT EXISTS idx_archived_files_path ON archived_files(rel_path)",
    "CREATE INDEX IF NOT EXISTS idx_archived_files_hash ON archived_files(content_hash)",
];

// ============================================
// DDL：FTS5 trigram 检索（codegraph-cutover-plan §9 决策 3，CG-C2）
// ============================================

/// FTS5 trigram 全文索引 DDL（external-content，源表 `blob_symbols`）。
///
/// - `content='blob_symbols'` + `content_rowid='rowid'`：external-content，
///   索引不复制正文；`blob_symbols` 是普通 rowid 表（复合主键 `(parse_id,
///   local_id)`，非 WITHOUT ROWID）；
/// - `tokenize='trigram'`：按 3 字符滑窗建索引，支持 ASCII 子串与 CJK；
/// - 三个触发器保持索引与源表同步（external-content 的 `'delete'` 命令需回写旧值）；
/// - `graph_fts_state` 记录一次性回填标记（存量库升级时避免每次 open 全量 rebuild）。
pub const GRAPH_FTS_DDL: &[&str] = &[
    "CREATE VIRTUAL TABLE IF NOT EXISTS blob_symbols_fts USING fts5(
        name, local_qualified_name, signature,
        content='blob_symbols', content_rowid='rowid', tokenize='trigram'
    )",
    "CREATE TRIGGER IF NOT EXISTS blob_symbols_fts_ai AFTER INSERT ON blob_symbols BEGIN
        INSERT INTO blob_symbols_fts(rowid, name, local_qualified_name, signature)
        VALUES (new.rowid, new.name, new.local_qualified_name, new.signature);
    END",
    "CREATE TRIGGER IF NOT EXISTS blob_symbols_fts_ad AFTER DELETE ON blob_symbols BEGIN
        INSERT INTO blob_symbols_fts(blob_symbols_fts, rowid, name, local_qualified_name, signature)
        VALUES ('delete', old.rowid, old.name, old.local_qualified_name, old.signature);
    END",
    "CREATE TRIGGER IF NOT EXISTS blob_symbols_fts_au AFTER UPDATE ON blob_symbols BEGIN
        INSERT INTO blob_symbols_fts(blob_symbols_fts, rowid, name, local_qualified_name, signature)
        VALUES ('delete', old.rowid, old.name, old.local_qualified_name, old.signature);
        INSERT INTO blob_symbols_fts(rowid, name, local_qualified_name, signature)
        VALUES (new.rowid, new.name, new.local_qualified_name, new.signature);
    END",
    "CREATE TABLE IF NOT EXISTS graph_fts_state (
        index_name TEXT PRIMARY KEY,
        source_rows INTEGER NOT NULL,
        rebuilt_at REAL NOT NULL
    )",
];

/// FTS 索引名（`graph_fts_state.index_name` 主键）。
pub const BLOB_SYMBOLS_FTS_INDEX: &str = "blob_symbols_fts";

/// 全量重建 FTS 索引（存量库在创建虚表后一次性回填）。
pub fn rebuild_blob_symbols_fts(conn: &Connection) -> Result<(), GraphSchemaError> {
    conn.execute_batch("INSERT INTO blob_symbols_fts(blob_symbols_fts) VALUES('rebuild')")
        .map_err(GraphSchemaError::from_sql)?;
    let rows: i64 = conn
        .query_row("SELECT COUNT(*) FROM blob_symbols", [], |row| row.get(0))
        .map_err(GraphSchemaError::from_sql)?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0);
    conn.execute(
        "INSERT OR REPLACE INTO graph_fts_state(index_name, source_rows, rebuilt_at)
         VALUES (?1, ?2, ?3)",
        rusqlite::params![BLOB_SYMBOLS_FTS_INDEX, rows, now],
    )
    .map_err(GraphSchemaError::from_sql)?;
    Ok(())
}

// ============================================
// 初始化
// ============================================

/// 在给定连接上初始化 graph.db schema（`IF NOT EXISTS` 幂等）。
///
/// 不设置 journal_mode / synchronous——由打开方按部署策略决定。
pub fn ensure_graph_schema(conn: &Connection) -> Result<(), GraphSchemaError> {
    for ddl in K_TABLE_DDL
        .iter()
        .chain(FILE_INSTANCE_MAP_DDL.iter())
        .chain(H_TABLE_DDL.iter())
        .chain(GRAPH_FTS_DDL.iter())
    {
        conn.execute_batch(ddl)
            .map_err(GraphSchemaError::from_sql)?;
    }
    // 存量库一次性回填：FTS 虚表刚创建时索引为空，而 blob_symbols 已有行。
    // 有 `graph_fts_state` 标记后不再重建（后续写入由触发器同步）。
    let marked: Option<i64> = conn
        .query_row(
            "SELECT source_rows FROM graph_fts_state WHERE index_name = ?1",
            [BLOB_SYMBOLS_FTS_INDEX],
            |row| row.get(0),
        )
        .optional()
        .map_err(GraphSchemaError::from_sql)?;
    if marked.is_none() {
        rebuild_blob_symbols_fts(conn)?;
    }
    Ok(())
}

/// 列出已存在的 schema 表名（sqlite_master，按名排序）。
pub fn existing_tables(conn: &Connection) -> Result<Vec<String>, GraphSchemaError> {
    let mut stmt = conn
        .prepare(
            "SELECT name FROM sqlite_master
             WHERE type = 'table' AND name NOT LIKE 'sqlite\\_%' ESCAPE '\\'
             ORDER BY name",
        )
        .map_err(GraphSchemaError::from_sql)?;
    let names = stmt
        .query_map([], |row| row.get::<_, String>(0))
        .map_err(GraphSchemaError::from_sql)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(GraphSchemaError::from_sql)?;
    Ok(names)
}

// ============================================
// 单元测试
// ============================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::daemon::governance_store::graph_access::ensure_no_governance_foreign_keys;
    use rusqlite::OpenFlags;

    fn mem_db() -> Connection {
        Connection::open_in_memory().expect("内存库")
    }

    /// 全部 12 K + 11 H 表创建且幂等
    #[test]
    fn ensure_creates_all_tables_idempotently() {
        let conn = mem_db();
        ensure_graph_schema(&conn).expect("首次初始化");
        ensure_graph_schema(&conn).expect("重复初始化必须幂等");
        let tables = existing_tables(&conn).expect("列表");
        for t in GRAPH_K_TABLES.iter().chain(H_LAYER_TABLES.iter()) {
            assert!(tables.iter().any(|n| n == t), "表 {t} 必须存在");
        }
        // CG-C2（决策 3）：额外 1 张 FTS5 虚表（另有影子表）+ 1 张回填标记表
        assert!(
            tables.iter().any(|n| n == BLOB_SYMBOLS_FTS_INDEX),
            "FTS5 虚表必须存在"
        );
        assert!(tables.iter().any(|n| n == "graph_fts_state"));
        assert!(
            tables.len() > GRAPH_K_TABLES.len() + H_LAYER_TABLES.len(),
            "FTS5 虚表/影子表/标记表必须计入"
        );
    }

    /// CG-B0（决策 1）：file_instance_map 建表、唯一约束与索引
    #[test]
    fn file_instance_map_ddl_unique_and_index() {
        let conn = mem_db();
        ensure_graph_schema(&conn).expect("初始化");
        // 索引存在（唯一约束的自动索引 + 显式 idx_fim_ws_path）
        let idx_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master
                 WHERE type = 'index' AND tbl_name = 'file_instance_map'
                   AND name IN ('sqlite_autoindex_file_instance_map_1', 'idx_fim_ws_path')",
                [],
                |row| row.get(0),
            )
            .expect("索引清单");
        assert_eq!(idx_count, 2, "UNIQUE 自动索引 + idx_fim_ws_path 必须都存在");
        // archived 默认 0
        conn.execute(
            "INSERT INTO file_instance_map (file_instance_id, workspace_id, path_id)
             VALUES (11, 1, 101)",
            [],
        )
        .expect("插入映射");
        let archived: i64 = conn
            .query_row(
                "SELECT archived FROM file_instance_map WHERE file_instance_id = 11",
                [],
                |row| row.get(0),
            )
            .expect("archived 默认值");
        assert_eq!(archived, 0, "archived 必须 DEFAULT 0");
        // UNIQUE(workspace_id, path_id)：同 workspace 同 path 拒绝第二行
        let dup = conn.execute(
            "INSERT INTO file_instance_map (file_instance_id, workspace_id, path_id)
             VALUES (12, 1, 101)",
            [],
        );
        assert!(dup.is_err(), "UNIQUE(workspace_id, path_id) 必须拒绝重复");
        // 同 path 不同 workspace 允许（跨 workspace 维度）
        conn.execute(
            "INSERT INTO file_instance_map (file_instance_id, workspace_id, path_id, archived)
             VALUES (13, 2, 101, 1)",
            [],
        )
        .expect("不同 workspace 允许同 path");
        // 同 workspace 不同 path 允许
        conn.execute(
            "INSERT INTO file_instance_map (file_instance_id, workspace_id, path_id)
             VALUES (14, 1, 102)",
            [],
        )
        .expect("同 workspace 不同 path 允许");
    }

    /// FTS5 触发器：insert/update/delete 与源表同步（external-content）
    #[test]
    fn fts_triggers_keep_index_in_sync() {
        let conn = mem_db();
        ensure_graph_schema(&conn).expect("初始化");
        let count = |conn: &Connection, term: &str| -> i64 {
            conn.query_row(
                "SELECT COUNT(*) FROM blob_symbols_fts WHERE blob_symbols_fts MATCH ?1",
                [term],
                |row| row.get(0),
            )
            .expect("FTS 查询")
        };
        conn.execute_batch(
            "INSERT INTO blob_parses (blob_id, language, parser_fingerprint, status)
             VALUES (10, 'rust', 'fp-1', 'ok');
             INSERT INTO blob_symbols
                 (parse_id, local_id, symbol_hash, name, local_qualified_name,
                  kind, visibility, start_line, end_line, start_col, end_col,
                  signature, depth)
             VALUES (1, 1, 'h1', 'alpha_fn', 'm.alpha_fn', 'function', 'public',
                     1, 2, 0, 0, 'fn alpha_fn()', 0);",
        )
        .expect("插入符号");
        assert_eq!(count(&conn, "\"alpha_fn\""), 1, "insert 触发器必须建索引");

        conn.execute(
            "UPDATE blob_symbols
             SET name = 'beta_fn', local_qualified_name = 'm.beta_fn', signature = 'fn beta_fn()'
             WHERE parse_id = 1 AND local_id = 1",
            [],
        )
        .expect("更新符号");
        assert_eq!(count(&conn, "\"alpha_fn\""), 0, "update 必须删除旧索引项");
        assert_eq!(count(&conn, "\"beta_fn\""), 1, "update 必须写入新索引项");

        conn.execute("DELETE FROM blob_symbols WHERE parse_id = 1 AND local_id = 1", [])
            .expect("删除符号");
        assert_eq!(count(&conn, "\"beta_fn\""), 0, "delete 必须移除索引项");
    }

    /// trigram 支持 ASCII 子串（3 字符以上）匹配
    #[test]
    fn fts_trigram_matches_substring() {
        let conn = mem_db();
        ensure_graph_schema(&conn).expect("初始化");
        conn.execute_batch(
            "INSERT INTO blob_parses (blob_id, language, parser_fingerprint, status)
             VALUES (10, 'rust', 'fp-1', 'ok');
             INSERT INTO blob_symbols
                 (parse_id, local_id, symbol_hash, name, local_qualified_name,
                  kind, visibility, start_line, end_line, start_col, end_col,
                  signature, depth)
             VALUES (1, 1, 'h1', 'abcdefgh', 'mod.abcdefgh', 'function', 'public',
                     1, 2, 0, 0, 'fn abcdefgh()', 0);",
        )
        .expect("插入符号");
        let matched: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM blob_symbols_fts WHERE blob_symbols_fts MATCH '\"cdef\"'",
                [],
                |row| row.get(0),
            )
            .expect("子串查询");
        assert_eq!(matched, 1, "trigram 必须支持子串命中");
    }

    /// rebuild 幂等且登记回填标记；第二次 ensure 不重复重建
    #[test]
    fn fts_rebuild_marks_state_and_is_idempotent() {
        let conn = mem_db();
        ensure_graph_schema(&conn).expect("初始化");
        conn.execute_batch(
            "INSERT INTO blob_parses (blob_id, language, parser_fingerprint, status)
             VALUES (10, 'rust', 'fp-1', 'ok');
             INSERT INTO blob_symbols
                 (parse_id, local_id, symbol_hash, name, local_qualified_name,
                  kind, visibility, start_line, end_line, start_col, end_col,
                  signature, depth)
             VALUES (1, 1, 'h1', 'gamma_fn', 'm.gamma_fn', 'function', 'public',
                     1, 2, 0, 0, 'fn gamma_fn()', 0);",
        )
        .expect("插入符号");

        rebuild_blob_symbols_fts(&conn).expect("重建");
        rebuild_blob_symbols_fts(&conn).expect("重复重建必须幂等");
        ensure_graph_schema(&conn).expect("再次初始化");
        let rows: i64 = conn
            .query_row(
                "SELECT source_rows FROM graph_fts_state WHERE index_name = ?1",
                [BLOB_SYMBOLS_FTS_INDEX],
                |row| row.get(0),
            )
            .expect("回填标记");
        assert_eq!(rows, 1);
        let matched: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM blob_symbols_fts WHERE blob_symbols_fts MATCH '\"gamma_fn\"'",
                [],
                |row| row.get(0),
            )
            .expect("重建后查询");
        assert_eq!(matched, 1);
    }

    /// 全库零外键（Req 4.6；复用 graph_access 守卫）
    #[test]
    fn schema_has_no_foreign_keys() {
        let conn = mem_db();
        ensure_graph_schema(&conn).expect("初始化");
        ensure_no_governance_foreign_keys(&conn).expect("graph.db 不得声明外键");
    }

    /// blob_parses 唯一三元组（Req 6.3）：重复 (blob_id, language, fp) 被拒绝
    #[test]
    fn blob_parses_unique_triple_enforced() {
        let conn = mem_db();
        ensure_graph_schema(&conn).expect("初始化");
        conn.execute_batch(
            "INSERT INTO blob_parses (blob_id, language, parser_fingerprint, status)
             VALUES (1, 'python', 'fp-1', 'ok');",
        )
        .expect("首插");
        let dup = conn.execute_batch(
            "INSERT INTO blob_parses (blob_id, language, parser_fingerprint, status)
             VALUES (1, 'python', 'fp-1', 'ok');",
        );
        assert!(dup.is_err(), "重复三元组必须被唯一约束拒绝");
        // 不同 fingerprint 可并存（Req 6.7：指纹变化重新解析）
        conn.execute_batch(
            "INSERT INTO blob_parses (blob_id, language, parser_fingerprint, status)
             VALUES (1, 'python', 'fp-2', 'ok');",
        )
        .expect("不同指纹必须可并存");
        // 非法 status 被 CHECK 拒绝
        let bad_status = conn.execute_batch(
            "INSERT INTO blob_parses (blob_id, language, parser_fingerprint, status)
             VALUES (2, 'rust', 'fp-1', 'whatever');",
        );
        assert!(bad_status.is_err(), "CHECK 必须拒绝非法 status");
    }

    /// snapshots 唯一 (repo_id, tree_sha, ignore_rules_hash)；paths rel_path 唯一
    #[test]
    fn snapshot_and_path_uniqueness_enforced() {
        let conn = mem_db();
        ensure_graph_schema(&conn).expect("初始化");
        conn.execute_batch(
            "INSERT INTO snapshots (repo_id, tree_sha, manifest_hash, ignore_rules_hash, created_at)
             VALUES (1, 'tree-a', 'm-a', 'r1', 1.0);",
        )
        .expect("首插");
        let dup = conn.execute_batch(
            "INSERT INTO snapshots (repo_id, tree_sha, manifest_hash, ignore_rules_hash, created_at)
             VALUES (1, 'tree-a', 'm-a', 'r1', 2.0);",
        );
        assert!(dup.is_err(), "同 tree 同规则必须唯一");
        // 同 tree 不同规则可并存（Req 7.1 语义基础）
        conn.execute_batch(
            "INSERT INTO snapshots (repo_id, tree_sha, manifest_hash, ignore_rules_hash, created_at)
             VALUES (1, 'tree-a', 'm-b', 'r2', 2.0);",
        )
        .expect("不同规则必须可并存");

        conn.execute_batch("INSERT INTO paths (rel_path) VALUES ('src/a.rs');")
            .expect("首插");
        assert!(
            conn.execute_batch("INSERT INTO paths (rel_path) VALUES ('src/a.rs');")
                .is_err(),
            "rel_path 必须唯一"
        );
    }

    /// snapshot_entries WITHOUT ROWID 主键拒绝重复；overlay_entries 允许 NULL blob（删除语义）
    #[test]
    fn snapshot_entry_pk_and_overlay_null_blob() {
        let conn = mem_db();
        ensure_graph_schema(&conn).expect("初始化");
        conn.execute_batch(
            "INSERT INTO snapshot_entries VALUES (1, 10, 100, 33188);
             INSERT INTO overlay_entries VALUES (7, 10, 200, 1, 1);",
        )
        .expect("首插");
        assert!(
            conn.execute_batch("INSERT INTO snapshot_entries VALUES (1, 10, 101, 33188);")
                .is_err(),
            "snapshot_entries 主键必须拒绝重复"
        );
        conn.execute_batch("INSERT INTO overlay_entries VALUES (7, 11, NULL, 2, 2);")
            .expect("NULL blob_id 表示路径删除，必须允许");
        // snapshot_entries 必须是 WITHOUT ROWID
        let rowid_option: String = conn
            .query_row(
                "SELECT sql FROM sqlite_master WHERE type = 'table' AND name = 'snapshot_entries'",
                [],
                |r| r.get(0),
            )
            .expect("读 DDL");
        assert!(rowid_option.to_uppercase().contains("WITHOUT ROWID"));
    }

    /// git_oid_cache 复合主键；blob_symbols/blob_raw_calls/blob_imports 主键约束
    #[test]
    fn composite_primary_keys_enforced() {
        let conn = mem_db();
        ensure_graph_schema(&conn).expect("初始化");
        conn.execute_batch(
            "INSERT INTO git_oid_cache VALUES ('sha1', 'abc', 'v1', 1);
             INSERT INTO blob_symbols (parse_id, local_id, symbol_hash, name, local_qualified_name, kind, visibility, start_line, end_line, start_col, end_col, signature, depth)
             VALUES (1, 0, 'h1', 'f', 'f', 'function', 'public', 1, 2, 0, 0, '', 0);
             INSERT INTO blob_raw_calls VALUES (1, 0, 'a.b.c', 3, 1);
             INSERT INTO blob_imports VALUES (1, 'import os', 'import');",
        )
        .expect("首插");
        assert!(conn
            .execute_batch("INSERT INTO git_oid_cache VALUES ('sha1', 'abc', 'v1', 2);")
            .is_err());
        // 同 OID 不同算法可并存
        conn.execute_batch("INSERT INTO git_oid_cache VALUES ('sha256', 'abc', 'v1', 1);")
            .expect("不同算法必须可并存");
        assert!(conn.execute_batch("INSERT INTO blob_symbols (parse_id, local_id, symbol_hash, name, local_qualified_name, kind, visibility, start_line, end_line, start_col, end_col, signature, depth) VALUES (1, 0, 'h2', 'g', 'g', 'function', 'public', 3, 4, 0, 0, '', 0);").is_err());
        assert!(conn
            .execute_batch("INSERT INTO blob_raw_calls VALUES (1, NULL, 'x()', 3, 1);")
            .is_err());
        assert!(conn
            .execute_batch("INSERT INTO blob_imports VALUES (1, 'import os', 'import');")
            .is_err());
    }

    /// resolution_scopes ENUM CHECK 与 scope_key 唯一
    #[test]
    fn resolution_scopes_checks_enforced() {
        let conn = mem_db();
        ensure_graph_schema(&conn).expect("初始化");
        conn.execute_batch(
            "INSERT INTO resolution_scopes (kind, scope_key, member_snapshots, status)
             VALUES ('snapshot', 'snapshot:1', '[1,2]', 'ready');",
        )
        .expect("首插");
        assert!(
            conn.execute_batch(
                "INSERT INTO resolution_scopes (kind, scope_key, member_snapshots, status)
             VALUES ('bogus', 'snapshot:2', '[]', 'ready');",
            )
            .is_err(),
            "非法 kind 必须被 CHECK 拒绝"
        );
        assert!(
            conn.execute_batch(
                "INSERT INTO resolution_scopes (kind, scope_key, member_snapshots, status)
             VALUES ('project', 'project:1', '[1]', 'frozen');",
            )
            .is_err(),
            "非法 status 必须被 CHECK 拒绝"
        );
        assert!(
            conn.execute_batch(
                "INSERT INTO resolution_scopes (kind, scope_key, member_snapshots, status)
             VALUES ('snapshot', 'snapshot:1', '[]', 'ready');",
            )
            .is_err(),
            "scope_key 必须唯一"
        );
    }

    /// resolved_edges confidence CHECK 与 callee 二选一 CHECK
    #[test]
    fn resolved_edges_checks_enforced() {
        let conn = mem_db();
        ensure_graph_schema(&conn).expect("初始化");
        conn.execute_batch(
            "INSERT INTO resolved_edges (scope_id, caller_path_id, caller_parse_id, caller_local_id, callee_symbol_hash, call_line, confidence)
             VALUES (1, 10, 1, 0, 'h-callee', 5, 'exact');",
        )
        .expect("符号 callee 首插");
        conn.execute_batch(
            "INSERT INTO resolved_edges (scope_id, caller_path_id, caller_parse_id, caller_local_id, callee_external_text, call_line, confidence)
             VALUES (1, 10, 1, 1, 'unknown()', 6, 'name_only');",
        )
        .expect("外部 callee 首插");
        // 两个 callee 都为空 → CHECK 拒绝
        assert!(conn.execute_batch(
            "INSERT INTO resolved_edges (scope_id, caller_path_id, caller_parse_id, caller_local_id, call_line, confidence)
             VALUES (1, 10, 1, 2, 7, 'exact');",
        ).is_err(), "callee 必须二选一");
        // 非法 confidence → CHECK 拒绝
        assert!(conn.execute_batch(
            "INSERT INTO resolved_edges (scope_id, caller_path_id, caller_parse_id, caller_local_id, callee_symbol_hash, call_line, confidence)
             VALUES (1, 10, 1, 3, 'h', 8, 'guessed');",
        ).is_err(), "非法 confidence 必须被 CHECK 拒绝");
    }

    /// H 层表可写入并带旧库二级索引（抽查 file_versions / symbol_embeddings / defect_fixes）
    #[test]
    fn h_layer_tables_accept_writes_with_indexes() {
        let conn = mem_db();
        ensure_graph_schema(&conn).expect("初始化");
        conn.execute_batch(
            "INSERT INTO file_versions (file_instance_id, version_num, content_hash, mtime, parsed_at)
             VALUES (1, 1, 'ch-1', 1.0, 2.0);
             INSERT INTO symbol_embeddings (symbol_hash, embedding, embedded_at)
             VALUES ('sh-1', x'0102', 3.0);
             INSERT INTO defect_patterns (pattern_id, category, description, created_at)
             VALUES ('P1', 'style', 'desc', 4.0);
             INSERT INTO defect_fixes (pattern_id, symbol_hash, created_at)
             VALUES ('P1', 'sh-1', 5.0);",
        )
        .expect("H 层写入");
        // 旧库同名二级索引在位
        for index in [
            "idx_file_versions_hash",
            "idx_embeddings_model",
            "idx_defect_fixes_symbol",
            "idx_test_runs_workspace",
            "idx_symbol_rationale_hash",
        ] {
            let count: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type = 'index' AND name = ?1",
                    [index],
                    |r| r.get(0),
                )
                .expect("查索引");
            assert_eq!(count, 1, "索引 {index} 必须存在");
        }
    }

    /// 文件库初始化（非内存）也可用
    #[test]
    fn file_db_roundtrip() {
        let dir = tempfile::tempdir().expect("临时目录");
        let path = dir.path().join("graph.db");
        {
            let conn = Connection::open(&path).expect("打开");
            ensure_graph_schema(&conn).expect("初始化");
        }
        let ro = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        let conn = Connection::open_with_flags(&path, ro).expect("只读重开");
        let tables = existing_tables(&conn).expect("列表");
        for t in GRAPH_K_TABLES.iter().chain(H_LAYER_TABLES.iter()) {
            assert!(tables.iter().any(|n| n == t), "表 {t} 必须存在");
        }
        assert!(
            tables.iter().any(|n| n == BLOB_SYMBOLS_FTS_INDEX),
            "FTS5 虚表必须随库持久化"
        );
    }
}
