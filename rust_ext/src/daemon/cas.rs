//! CAS（Content-Addressable Storage）内容寻址存储 + file_generations 两阶段 CAS。
//!
//! 对应 Python：
//! - `db/db_cas.py`（CAS_SCHEMA_DDL + compute_cas_key_v1 + cas_lookup/publish/pin/gc +
//!   file_generation_seen/committed）
//!
//! 跨平台：rusqlite + sha2，Windows 可完整验收。
//! G6: `cas_gc` 的跨进程并发安全由 fs2 flock + BEGIN IMMEDIATE 双保险。
//! fs2 在 Windows（LockFileEx）和 Linux（flock）上都可用，无需降级。
//!
//! 不变量（与 Python cas-gc-protocol.md 一致）：
//! - C3: building 状态残留由 GC 清理
//! - C9: pending_refs 未过期的 cas_key 视为 live
//! - C10: stale manifest commit 被 latest_seen_generation 条件 UPDATE 阻止
//!
//! ## graph.db blob 层模式（tasks.md 12.3 / Req 4.11，S3 ADR）
//!
//! `open_graph_backed` 将 CAS 四表（`cas_file_cache`、`cas_symbols`、
//! `cas_raw_calls`、`cas_imports`）与 graph.db blob 层（`graph_store::schema`
//! 的 12 K + 11 H 表）放进**同一个 graph.db 文件**，取代独立的
//! `cas.db` / `global-cas.db`。要点：
//! - graph.db 零外键单规则（Req 4.6）：graph 模式使用 `CAS_SCHEMA_DDL_GRAPH`
//!   （与 `CAS_SCHEMA_DDL` 同构、剥离 FOREIGN KEY 声明——`cas_key` 降级为值
//!   引用；现行代码未启用 `PRAGMA foreign_keys`，声明性 FK 无运行时语义）；
//! - 两种模式并存：legacy `open`（per-workspace `cas.db` + `global-cas.db`）
//!   保持不变，daemon 配置路径切换（停止创建旧文件）归 tasks.md 16.3
//!   `config.rs` 收口（Req 15.8/15.9），本模块不自行改路径决策。

use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{params, Connection};
use sha2::{Digest, Sha256};

// ============================================
// Schema DDL（与 Python db_cas.py:CAS_SCHEMA_DDL 一致）
// ============================================

/// CAS schema DDL（cas_file_cache + cas_symbol_contents + cas_symbols +
/// cas_raw_calls + cas_imports + cas_pending_refs + file_generations）
pub const CAS_SCHEMA_DDL: &str = r#"
CREATE TABLE IF NOT EXISTS cas_file_cache (
    cas_key TEXT PRIMARY KEY,
    content_hash TEXT NOT NULL,
    language TEXT NOT NULL,
    file_size INTEGER DEFAULT 0,
    total_lines INTEGER DEFAULT 0,
    parser_version TEXT NOT NULL,
    callwarden_version TEXT NOT NULL,
    extraction_config_version TEXT NOT NULL,
    abi_version TEXT NOT NULL,
    input_abi_version TEXT NOT NULL,
    state TEXT NOT NULL DEFAULT 'ready',
    parsed_at REAL NOT NULL
);

CREATE TABLE IF NOT EXISTS cas_symbol_contents (
    content_hash TEXT PRIMARY KEY,
    content TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS cas_symbols (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    cas_key TEXT NOT NULL,
    local_symbol_id INTEGER NOT NULL,
    symbol_content_hash TEXT NOT NULL,
    name TEXT NOT NULL,
    local_qualified_name TEXT NOT NULL,
    lexical_parent_local_id INTEGER DEFAULT NULL,
    kind TEXT NOT NULL,
    start_line INTEGER NOT NULL,
    end_line INTEGER NOT NULL,
    start_col INTEGER DEFAULT 0,
    end_col INTEGER DEFAULT 0,
    start_byte INTEGER DEFAULT 0,
    end_byte INTEGER DEFAULT 0,
    visibility TEXT DEFAULT 'private',
    signature TEXT DEFAULT '',
    has_comment INTEGER DEFAULT 0,
    depth INTEGER DEFAULT -1,
    FOREIGN KEY (cas_key) REFERENCES cas_file_cache(cas_key),
    UNIQUE(cas_key, local_symbol_id)
);

CREATE TABLE IF NOT EXISTS cas_raw_calls (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    cas_key TEXT NOT NULL,
    caller_local_id INTEGER DEFAULT NULL,
    caller_name TEXT NOT NULL,
    callee_name TEXT NOT NULL,
    call_line INTEGER NOT NULL,
    call_ordinal INTEGER DEFAULT 0,
    FOREIGN KEY (cas_key) REFERENCES cas_file_cache(cas_key),
    UNIQUE(cas_key, caller_local_id, call_line, callee_name, call_ordinal)
);

CREATE TABLE IF NOT EXISTS cas_imports (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    cas_key TEXT NOT NULL,
    import_path TEXT NOT NULL,
    import_kind TEXT DEFAULT 'import',
    FOREIGN KEY (cas_key) REFERENCES cas_file_cache(cas_key),
    UNIQUE(cas_key, import_path, import_kind)
);

CREATE TABLE IF NOT EXISTS cas_pending_refs (
    cas_key TEXT NOT NULL,
    workspace_id INTEGER NOT NULL,
    expires_at REAL NOT NULL,
    created_at REAL NOT NULL,
    PRIMARY KEY (cas_key, workspace_id)
);

CREATE TABLE IF NOT EXISTS file_generations (
    workspace_id INTEGER NOT NULL,
    rel_path TEXT NOT NULL,
    latest_session_id TEXT DEFAULT '',
    latest_session_epoch INTEGER DEFAULT 0,
    latest_seq INTEGER DEFAULT 0,
    latest_seen_generation TEXT DEFAULT '',
    latest_committed_generation TEXT DEFAULT '',
    PRIMARY KEY (workspace_id, rel_path)
);
"#;

pub const CAS_INDEX_SQL: &str = r#"
CREATE INDEX IF NOT EXISTS idx_cas_symbols_cas_key ON cas_symbols(cas_key);
CREATE INDEX IF NOT EXISTS idx_cas_symbols_content_hash ON cas_symbols(symbol_content_hash);
CREATE INDEX IF NOT EXISTS idx_cas_raw_calls_cas_key ON cas_raw_calls(cas_key);
CREATE INDEX IF NOT EXISTS idx_cas_file_cache_content_hash ON cas_file_cache(content_hash);
CREATE INDEX IF NOT EXISTS idx_cas_file_cache_state ON cas_file_cache(state);
"#;

// ============================================
// graph.db blob 层模式 schema（tasks.md 12.3 / Req 4.11）
// ============================================

/// graph.db 模式 CAS schema：与 [`CAS_SCHEMA_DDL`] 同构，**剥离全部
/// FOREIGN KEY 声明**——graph.db 零外键单规则（Req 4.6），`cas_key` 列保留、
/// 降级为值引用（与 H 层迁移同一规则）。表清单与列定义逐字一致。
pub const CAS_SCHEMA_DDL_GRAPH: &str = r#"
CREATE TABLE IF NOT EXISTS cas_file_cache (
    cas_key TEXT PRIMARY KEY,
    content_hash TEXT NOT NULL,
    language TEXT NOT NULL,
    file_size INTEGER DEFAULT 0,
    total_lines INTEGER DEFAULT 0,
    parser_version TEXT NOT NULL,
    callwarden_version TEXT NOT NULL,
    extraction_config_version TEXT NOT NULL,
    abi_version TEXT NOT NULL,
    input_abi_version TEXT NOT NULL,
    state TEXT NOT NULL DEFAULT 'ready',
    parsed_at REAL NOT NULL
);

CREATE TABLE IF NOT EXISTS cas_symbol_contents (
    content_hash TEXT PRIMARY KEY,
    content TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS cas_symbols (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    cas_key TEXT NOT NULL,
    local_symbol_id INTEGER NOT NULL,
    symbol_content_hash TEXT NOT NULL,
    name TEXT NOT NULL,
    local_qualified_name TEXT NOT NULL,
    lexical_parent_local_id INTEGER DEFAULT NULL,
    kind TEXT NOT NULL,
    start_line INTEGER NOT NULL,
    end_line INTEGER NOT NULL,
    start_col INTEGER DEFAULT 0,
    end_col INTEGER DEFAULT 0,
    start_byte INTEGER DEFAULT 0,
    end_byte INTEGER DEFAULT 0,
    visibility TEXT DEFAULT 'private',
    signature TEXT DEFAULT '',
    has_comment INTEGER DEFAULT 0,
    depth INTEGER DEFAULT -1,
    UNIQUE(cas_key, local_symbol_id)
);

CREATE TABLE IF NOT EXISTS cas_raw_calls (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    cas_key TEXT NOT NULL,
    caller_local_id INTEGER DEFAULT NULL,
    caller_name TEXT NOT NULL,
    callee_name TEXT NOT NULL,
    call_line INTEGER NOT NULL,
    call_ordinal INTEGER DEFAULT 0,
    UNIQUE(cas_key, caller_local_id, call_line, callee_name, call_ordinal)
);

CREATE TABLE IF NOT EXISTS cas_imports (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    cas_key TEXT NOT NULL,
    import_path TEXT NOT NULL,
    import_kind TEXT DEFAULT 'import',
    UNIQUE(cas_key, import_path, import_kind)
);

CREATE TABLE IF NOT EXISTS cas_pending_refs (
    cas_key TEXT NOT NULL,
    workspace_id INTEGER NOT NULL,
    expires_at REAL NOT NULL,
    created_at REAL NOT NULL,
    PRIMARY KEY (cas_key, workspace_id)
);

CREATE TABLE IF NOT EXISTS file_generations (
    workspace_id INTEGER NOT NULL,
    rel_path TEXT NOT NULL,
    latest_session_id TEXT DEFAULT '',
    latest_session_epoch INTEGER DEFAULT 0,
    latest_seq INTEGER DEFAULT 0,
    latest_seen_generation TEXT DEFAULT '',
    latest_committed_generation TEXT DEFAULT '',
    PRIMARY KEY (workspace_id, rel_path)
);
"#;

/// graph.db blob 层模式打开失败。
#[derive(Debug, thiserror::Error)]
pub enum CasGraphOpenError {
    /// SQLite 失败
    #[error("SQL 失败: {0}")]
    Sql(#[from] rusqlite::Error),
    /// graph.db schema（12 K + 11 H）初始化失败
    #[error("graph.db schema 初始化失败: {0}")]
    GraphSchema(#[from] crate::daemon::graph_store::GraphSchemaError),
}

// ============================================
// CAS key 计算（与 Python compute_cas_key_v1 一致）
// ============================================

/// 计算 CAS key——全文档唯一的 CAS key 计算函数。
///
/// 输入：content_hash | language | parser_version | callwarden_version |
///       extraction_config_version | abi_version | input_abi_version
/// 输出：sha256(raw).hexdigest()（64 字符 hex）
pub fn compute_cas_key_v1(
    content_hash: &str,
    language: &str,
    parser_version: &str,
    callwarden_version: &str,
    extraction_config_version: &str,
    abi_version: &str,
    input_abi_version: &str,
) -> String {
    let raw = format!(
        "{}|{}|{}|{}|{}|{}|{}",
        content_hash,
        language,
        parser_version,
        callwarden_version,
        extraction_config_version,
        abi_version,
        input_abi_version
    );
    let mut hasher = Sha256::new();
    hasher.update(raw.as_bytes());
    let full = hasher.finalize();
    hex_encode(&full)
}

/// 符号内容 hash（与 Python db_cas.py 阶段 2 一致：sha256(content).hexdigest()）
pub fn compute_symbol_content_hash(content: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(content.as_bytes());
    let full = hasher.finalize();
    hex_encode(&full)
}

fn hex_encode(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push_str(&format!("{:02x}", b));
    }
    s
}

fn now_ts() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

// ============================================
// CasStore: 封装 SQLite 连接 + 提供 CAS 操作
// ============================================

/// CAS 输入符号（对应 Python parse_result["symbols"][i]）
#[derive(Debug, Clone)]
pub struct CasSymbolInput {
    /// ParseFact ABI 的文件内稳定 ID（1-based；0 保留给 synthetic module）。
    pub local_symbol_id: i64,
    pub name: String,
    pub qualified_name: String,
    pub parent_id: Option<i64>,
    pub kind: String,
    pub start_line: i64,
    pub end_line: i64,
    pub start_col: i64,
    pub end_col: i64,
    pub start_byte: i64,
    pub end_byte: i64,
    pub visibility: String,
    pub signature: String,
    pub has_comment: bool,
    pub depth: i64,
    pub content: String,
}

/// CAS 输入 raw call（对应 Python parse_result["raw_calls"][i]）
#[derive(Debug, Clone)]
pub struct CasRawCallInput {
    pub caller_id: Option<i64>,
    pub caller_name: String,
    pub callee_name: String,
    pub line: i64,
    pub ordinal: i64,
}

/// CAS 输入 import（对应 Python parse_result["imports"][i]）
#[derive(Debug, Clone)]
pub struct CasImportInput {
    pub path: String,
    pub kind: String,
}

/// CAS 发布输入（对应 Python parse_result dict）
#[derive(Debug, Clone, Default)]
pub struct CasPublishInput {
    pub file_size: i64,
    pub total_lines: i64,
    pub symbols: Vec<CasSymbolInput>,
    pub raw_calls: Vec<CasRawCallInput>,
    pub imports: Vec<CasImportInput>,
}

/// CAS store：封装 rusqlite Connection，提供 CAS 原子发布 / lookup / pin / GC
///
/// G6: `db_path` 字段用于 GC 文件锁（fs2 flock）。内存模式（`open_in_memory`）
/// 的 `db_path` 为 None，此时 GC 跳过 flock（单进程内 `conn` Mutex 已串行化）。
pub struct CasStore {
    conn: Mutex<Connection>,
    /// CAS DB 文件路径（None 表示内存模式）
    db_path: Option<String>,
}

/// Local/Global CAS 选择边界。
/// Local CAS 可按用户或 workspace 隔离；daemon 生产路径必须通过本 service
/// 使用共享 Global CAS，避免相同内容在多个 workspace 重复 parse/publish。
pub trait CasService: Send + Sync {
    fn global(&self) -> &CasStore;
    fn local(&self) -> &CasStore;
    fn global_arc(&self) -> Arc<CasStore>;
}

pub struct CasServiceFacade {
    global: Arc<CasStore>,
    local: Arc<CasStore>,
}

impl CasServiceFacade {
    pub fn new(global: Arc<CasStore>, local: Arc<CasStore>) -> Self {
        Self { global, local }
    }
}

impl CasService for CasServiceFacade {
    fn global(&self) -> &CasStore {
        self.global.as_ref()
    }

    fn local(&self) -> &CasStore {
        self.local.as_ref()
    }

    fn global_arc(&self) -> Arc<CasStore> {
        Arc::clone(&self.global)
    }
}

impl CasStore {
    /// 打开指定路径的 CAS DB（不存在则创建并初始化 schema）
    pub fn open(db_path: &str) -> Result<Self, rusqlite::Error> {
        if let Some(parent) = std::path::Path::new(db_path).parent() {
            if !parent.as_os_str().is_empty() {
                let _ = std::fs::create_dir_all(parent);
            }
        }
        let conn = Connection::open(db_path)?;
        Self::init_conn(&conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
            db_path: Some(db_path.to_string()),
        })
    }

    /// 内存数据库（测试用，无文件锁）
    pub fn open_in_memory() -> Result<Self, rusqlite::Error> {
        let conn = Connection::open_in_memory()?;
        Self::init_conn(&conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
            db_path: None,
        })
    }

    /// graph.db blob 层模式（tasks.md 12.3 / Req 4.11）：CAS 四表与图谱 blob
    /// 层共存于同一 graph.db 文件，取代 `cas.db` / `global-cas.db`。
    ///
    /// - 先 `ensure_graph_schema`（12 K + 11 H，幂等）再建 CAS schema
    ///   （[`CAS_SCHEMA_DDL_GRAPH`]，无外键——graph.db 零外键单规则）；
    /// - WAL + busy_timeout 与 legacy [`CasStore::open`] 同策略；
    /// - daemon 配置路径切换（停止创建 `cas.db`/`global-cas.db`）归 16.3
    ///   `config.rs` 收口；本构造器只负责让 CAS 存储层具备 graph.db 承载能力。
    pub fn open_graph_backed(db_path: &str) -> Result<Self, CasGraphOpenError> {
        if let Some(parent) = std::path::Path::new(db_path).parent() {
            if !parent.as_os_str().is_empty() {
                let _ = std::fs::create_dir_all(parent);
            }
        }
        let conn = Connection::open(db_path)?;
        Self::init_graph_backed(&conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
            db_path: Some(db_path.to_string()),
        })
    }

    /// graph.db blob 层模式的内存库（测试用）。
    pub fn open_graph_backed_in_memory() -> Result<Self, CasGraphOpenError> {
        let conn = Connection::open_in_memory()?;
        Self::init_graph_backed(&conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
            db_path: None,
        })
    }

    /// graph.db 模式连接初始化：graph schema → 无外键 CAS schema → 索引。
    fn init_graph_backed(conn: &Connection) -> Result<(), CasGraphOpenError> {
        conn.execute_batch("PRAGMA busy_timeout=5000;")?;
        conn.execute_batch("PRAGMA journal_mode=WAL;")?;
        crate::daemon::graph_store::schema::ensure_graph_schema(conn)?;
        conn.execute_batch(CAS_SCHEMA_DDL_GRAPH)?;
        conn.execute_batch(CAS_INDEX_SQL)?;
        Ok(())
    }

    /// 访问内部 Connection（用于跨模块测试或与 SessionStore 类似的场景）
    pub fn conn(&self) -> &Mutex<Connection> {
        &self.conn
    }

    fn init_conn(conn: &Connection) -> Result<(), rusqlite::Error> {
        conn.execute_batch("PRAGMA busy_timeout=5000;")?;
        conn.execute_batch("PRAGMA journal_mode=WAL;")?;
        conn.execute_batch(CAS_SCHEMA_DDL)?;
        conn.execute_batch(CAS_INDEX_SQL)?;
        Ok(())
    }

    /// G6: 获取 CAS DB 文件路径（内存模式返回 None）
    pub fn db_path(&self) -> Option<&str> {
        self.db_path.as_deref()
    }

    /// G6: 获取 GC 文件锁。
    ///
    /// 文件锁路径为 `{db_path}.lock`，使用 `fs2::FileExt::lock_exclusive` 阻塞等待
    /// 跨进程独占访问。返回 RAII guard，drop 时自动释放锁。
    ///
    /// **跨进程并发 GC 安全保障**：
    /// - `BEGIN IMMEDIATE` 仅保证同一进程内并发安全（SQLite 写锁）
    /// - 多 daemon 实例并发 GC 时，需要 flock 防止跨进程 mark-sweep 数据竞态
    /// - flock + BEGIN IMMEDIATE 形成双保险
    ///
    /// **内存模式**（`db_path = None`）：跳过 flock（单进程内 `conn` Mutex 已串行化），
    /// 返回 `None`。调用方需处理 `Option`。
    ///
    /// **降级策略**：fs2 调用失败不降级，直接返回 `Err(CasPublishError::Lock)`。
    /// 原因：GC 是破坏性操作，宁可失败不可不安全。
    fn acquire_gc_lock(&self) -> Result<Option<GcLockGuard>, CasPublishError> {
        let db_path = match &self.db_path {
            Some(p) => p,
            None => return Ok(None),
        };
        let lock_path = format!("{}.lock", db_path);
        let file = std::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(false)
            .open(&lock_path)
            .map_err(|e| {
                CasPublishError::Lock(format!("open lock file {} failed: {}", lock_path, e))
            })?;
        fs2::FileExt::lock_exclusive(&file).map_err(|e| {
            CasPublishError::Lock(format!(
                "lock_exclusive {} failed: {}（可能另一进程正在执行 GC）",
                lock_path, e
            ))
        })?;
        Ok(Some(GcLockGuard { _file: file }))
    }

    /// 查询 CAS 是否命中（state='ready'）。返回 Some(json) 表示命中。
    pub fn lookup(&self, cas_key: &str) -> Result<Option<CasFileCacheRow>, rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT cas_key, content_hash, language, file_size, total_lines,
                    parser_version, callwarden_version, extraction_config_version,
                    abi_version, input_abi_version, state, parsed_at
             FROM cas_file_cache WHERE cas_key = ?1 AND state = 'ready'",
        )?;
        let mut rows = stmt.query(params![cas_key])?;
        if let Some(row) = rows.next()? {
            Ok(Some(CasFileCacheRow {
                cas_key: row.get(0)?,
                content_hash: row.get(1)?,
                language: row.get(2)?,
                file_size: row.get(3)?,
                total_lines: row.get(4)?,
                parser_version: row.get(5)?,
                callwarden_version: row.get(6)?,
                extraction_config_version: row.get(7)?,
                abi_version: row.get(8)?,
                input_abi_version: row.get(9)?,
                state: row.get(10)?,
                parsed_at: row.get(11)?,
            }))
        } else {
            Ok(None)
        }
    }

    /// CAS 原子发布——四阶段：building → payload → raw calls → ready。
    ///
    /// 对应 Python db_cas.py:cas_publish。BEGIN IMMEDIATE 保证原子性，
    /// 崩溃后 building 残留由 GC 清理（不变量 C3）。
    ///
    /// R13-P0-1：默认 state='ready'。partial 解析应调用
    /// [`publish_with_status`](Self::publish_with_status) 传入 "partial"，
    /// 使其不进入 `lookup()` 的 ready 命中范围，防止第二次 refresh 绕过
    /// snapshot_guard 的 partial 保护。
    pub fn publish(
        &self,
        cas_key: &str,
        content_hash: &str,
        language: &str,
        parse_result: &CasPublishInput,
        parser_version: &str,
        callwarden_version: &str,
        extraction_config_version: &str,
        abi_version: &str,
        input_abi_version: &str,
    ) -> Result<(), CasPublishError> {
        self.publish_with_status(
            cas_key,
            content_hash,
            language,
            parse_result,
            parser_version,
            callwarden_version,
            extraction_config_version,
            abi_version,
            input_abi_version,
            "ready",
        )
    }

    /// R13-P0-1: CAS 原子发布，可指定最终 state。
    ///
    /// `final_state` 取值：
    /// - `"ready"`：正常发布，`lookup()` 可命中
    /// - `"partial"`：partial 解析发布事实到 CAS，但 `lookup()` 不会命中
    ///   （`lookup()` 只查 `state='ready'`）。第二次相同内容 refresh 不会
    ///   返回 `ready_cache_hit`，必须重新 parse，snapshot_guard 因此能
    ///   再次看到 `partial_published` 并阻止替换上一代好 snapshot。
    ///
    /// 其他取值（如 `"building"`）会让 `lookup()` 无法命中，调用方应避免使用。
    pub fn publish_with_status(
        &self,
        cas_key: &str,
        content_hash: &str,
        language: &str,
        parse_result: &CasPublishInput,
        parser_version: &str,
        callwarden_version: &str,
        extraction_config_version: &str,
        abi_version: &str,
        input_abi_version: &str,
        final_state: &str,
    ) -> Result<(), CasPublishError> {
        let now = now_ts();
        let conn = self.conn.lock().unwrap();

        // BEGIN IMMEDIATE 获取写锁
        conn.execute_batch("BEGIN IMMEDIATE")?;
        let result = self.publish_inner(
            &conn,
            cas_key,
            content_hash,
            language,
            parse_result,
            parser_version,
            callwarden_version,
            extraction_config_version,
            abi_version,
            input_abi_version,
            now,
            final_state,
        );
        match result {
            Ok(()) => {
                conn.execute_batch("COMMIT")?;
                Ok(())
            }
            Err(e) => {
                let _ = conn.execute_batch("ROLLBACK");
                Err(e)
            }
        }
    }

    fn publish_inner(
        &self,
        conn: &Connection,
        cas_key: &str,
        content_hash: &str,
        language: &str,
        parse_result: &CasPublishInput,
        parser_version: &str,
        callwarden_version: &str,
        extraction_config_version: &str,
        abi_version: &str,
        input_abi_version: &str,
        now: f64,
        final_state: &str,
    ) -> Result<(), CasPublishError> {
        // ParseFact 的 parent/caller 都引用同一文件内的 1-based local ID。
        // 在 CAS 边界拒绝 0 或负值，避免数组下标重新编号后污染持久化图谱。
        for sym in &parse_result.symbols {
            if sym.local_symbol_id < 1 {
                return Err(CasPublishError::InvalidInput(format!(
                    "local_symbol_id must be >= 1, got {} for {}",
                    sym.local_symbol_id, sym.name
                )));
            }
            if let Some(parent_id) = sym.parent_id {
                if parent_id < 1 {
                    return Err(CasPublishError::InvalidInput(format!(
                        "parent_id must be NULL or >= 1, got {} for {}",
                        parent_id, sym.name
                    )));
                }
            }
        }
        for call in &parse_result.raw_calls {
            if let Some(caller_id) = call.caller_id {
                if caller_id < 1 {
                    return Err(CasPublishError::InvalidInput(format!(
                        "caller_id must be NULL or >= 1, got {}",
                        caller_id
                    )));
                }
            }
        }

        // 阶段 1: 插入 building 状态（INSERT OR IGNORE 保证幂等）
        conn.execute(
            "INSERT OR IGNORE INTO cas_file_cache
             (cas_key, content_hash, language, file_size, total_lines,
              parser_version, callwarden_version, extraction_config_version,
              abi_version, input_abi_version, state, parsed_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 'building', ?11)",
            params![
                cas_key,
                content_hash,
                language,
                parse_result.file_size,
                parse_result.total_lines,
                parser_version,
                callwarden_version,
                extraction_config_version,
                abi_version,
                input_abi_version,
                now,
            ],
        )
        .map_err(|e| CasPublishError::Sqlite(e))?;

        // 阶段 2: 写入符号正文（批量 + 预计算 hash 供阶段 3 复用）
        let mut sym_hash_map: Vec<String> = Vec::with_capacity(parse_result.symbols.len());
        let mut sym_content_rows: Vec<(String, String)> =
            Vec::with_capacity(parse_result.symbols.len());
        for sym in &parse_result.symbols {
            let sym_content_hash = compute_symbol_content_hash(&sym.content);
            sym_hash_map.push(sym_content_hash.clone());
            sym_content_rows.push((sym_content_hash, sym.content.clone()));
        }
        if !sym_content_rows.is_empty() {
            // executemany 等价：循环 execute 或 prepared statement
            let mut stmt = conn.prepare(
                "INSERT OR IGNORE INTO cas_symbol_contents (content_hash, content) VALUES (?1, ?2)",
            )?;
            for (hash, content) in &sym_content_rows {
                stmt.execute(params![hash, content])?;
            }
        }

        // 阶段 3: 写入符号（INSERT OR REPLACE，复用预计算的 hash）
        if !parse_result.symbols.is_empty() {
            let mut stmt = conn.prepare(
                "INSERT OR REPLACE INTO cas_symbols
                 (cas_key, local_symbol_id, symbol_content_hash, name,
                  local_qualified_name, lexical_parent_local_id, kind,
                  start_line, end_line, start_col, end_col, start_byte, end_byte,
                  visibility, signature, has_comment, depth)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)",
            )?;
            for (i, sym) in parse_result.symbols.iter().enumerate() {
                stmt.execute(params![
                    cas_key,
                    sym.local_symbol_id,
                    &sym_hash_map[i],
                    &sym.name,
                    &sym.qualified_name,
                    sym.parent_id,
                    &sym.kind,
                    sym.start_line,
                    sym.end_line,
                    sym.start_col,
                    sym.end_col,
                    sym.start_byte,
                    sym.end_byte,
                    &sym.visibility,
                    &sym.signature,
                    sym.has_comment as i64,
                    sym.depth,
                ])?;
            }
        }

        // 阶段 3b: 写入 raw calls（INSERT OR IGNORE）
        if !parse_result.raw_calls.is_empty() {
            let mut stmt = conn.prepare(
                "INSERT OR IGNORE INTO cas_raw_calls
                 (cas_key, caller_local_id, caller_name, callee_name, call_line, call_ordinal)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            )?;
            for call in &parse_result.raw_calls {
                stmt.execute(params![
                    cas_key,
                    call.caller_id,
                    &call.caller_name,
                    &call.callee_name,
                    call.line,
                    call.ordinal,
                ])?;
            }
        }

        // 阶段 3c: 写入 imports（INSERT OR IGNORE）
        if !parse_result.imports.is_empty() {
            let mut stmt = conn.prepare(
                "INSERT OR IGNORE INTO cas_imports
                 (cas_key, import_path, import_kind) VALUES (?1, ?2, ?3)",
            )?;
            for imp in &parse_result.imports {
                stmt.execute(params![cas_key, &imp.path, &imp.kind])?;
            }
        }

        // 阶段 4: 原子切换到 final_state
        // R13-P0-1: partial 解析传入 "partial"，使其不进入 lookup() 的 ready 命中范围
        conn.execute(
            "UPDATE cas_file_cache SET state = ?2 WHERE cas_key = ?1",
            params![cas_key, final_state],
        )?;
        Ok(())
    }

    /// 添加 CAS pending ref（GC 保护窗口）。
    /// 对应 Python db_cas.py:cas_pin
    pub fn pin(
        &self,
        cas_key: &str,
        workspace_id: i64,
        ttl_seconds: f64,
    ) -> Result<(), rusqlite::Error> {
        let now = now_ts();
        let expires_at = now + ttl_seconds;
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT OR REPLACE INTO cas_pending_refs
             (cas_key, workspace_id, expires_at, created_at) VALUES (?1, ?2, ?3, ?4)",
            params![cas_key, workspace_id, expires_at, now],
        )?;
        Ok(())
    }

    /// CAS GC——mark-sweep 实现（对应 Python db_cas.py:cas_gc）
    ///
    /// G6: 跨进程并发安全由两层保障：
    /// 1. **fs2 flock**（文件锁）：跨进程独占，防多 daemon 实例并发 GC mark-sweep 竞态
    /// 2. **BEGIN IMMEDIATE**（SQLite 写锁）：同进程内串行化，防线程并发
    ///
    /// 内存模式（`db_path = None`）跳过 flock（单进程内 `conn` Mutex 已串行化）。
    ///
    /// live_keys: 仍然存活的 cas_key 集合（manifest 引用）
    /// grace_period_days: 未使用（保留接口与 Python 一致）
    pub fn gc(
        &self,
        live_keys: &std::collections::HashSet<String>,
        _grace_period_days: f64,
    ) -> Result<CasGcStats, CasPublishError> {
        // G6: 先获取文件锁（RAII，drop 自动释放）
        let _gc_lock = self.acquire_gc_lock()?;

        let now = now_ts();
        let conn = self.conn.lock().unwrap();
        conn.execute_batch("BEGIN IMMEDIATE")?;
        let result = self.gc_inner(&conn, live_keys, now);
        match result {
            Ok(stats) => {
                conn.execute_batch("COMMIT")?;
                Ok(stats)
            }
            Err(e) => {
                let _ = conn.execute_batch("ROLLBACK");
                Err(e)
            }
        }
    }

    fn gc_inner(
        &self,
        conn: &Connection,
        live_keys: &std::collections::HashSet<String>,
        now: f64,
    ) -> Result<CasGcStats, CasPublishError> {
        // 阶段 2: pending_refs 未过期的 cas_key 并入 live set（不变量 C9）
        let mut all_live: std::collections::HashSet<String> = live_keys.clone();
        let mut stmt =
            conn.prepare("SELECT DISTINCT cas_key FROM cas_pending_refs WHERE expires_at > ?1")?;
        let pending_keys: Vec<String> = stmt
            .query_map(params![now], |row| row.get(0))?
            .filter_map(|r| r.ok())
            .collect();
        for k in pending_keys {
            all_live.insert(k);
        }

        // 创建临时 live 表
        conn.execute(
            "CREATE TEMP TABLE IF NOT EXISTS _gc_live (cas_key TEXT PRIMARY KEY)",
            [],
        )?;
        conn.execute("DELETE FROM _gc_live", [])?;
        // 批量插入 live keys
        {
            let mut stmt = conn.prepare("INSERT OR IGNORE INTO _gc_live VALUES (?1)")?;
            for k in &all_live {
                stmt.execute(params![k])?;
            }
        }

        let mut stats = CasGcStats::default();

        // 3a. 先删子表
        let deleted_symbols = conn.execute(
            "DELETE FROM cas_symbols WHERE cas_key NOT IN (SELECT cas_key FROM _gc_live)",
            [],
        )?;
        let deleted_raw_calls = conn.execute(
            "DELETE FROM cas_raw_calls WHERE cas_key NOT IN (SELECT cas_key FROM _gc_live)",
            [],
        )?;
        let deleted_imports = conn.execute(
            "DELETE FROM cas_imports WHERE cas_key NOT IN (SELECT cas_key FROM _gc_live)",
            [],
        )?;

        // 3b. 再删正文表（content_hash 不再被任何 symbol 引用）
        let deleted_symbol_contents = conn.execute(
            "DELETE FROM cas_symbol_contents WHERE content_hash NOT IN
             (SELECT DISTINCT symbol_content_hash FROM cas_symbols)",
            [],
        )?;

        // 3c. 最后删父表：ready 与 partial 都是已发布但未被 live set 引用的
        //      内容；partial 不能因为 lookup 不命中就永久绕过 GC。
        let deleted_files = conn.execute(
            "DELETE FROM cas_file_cache WHERE cas_key NOT IN (SELECT cas_key FROM _gc_live)
             AND state IN ('ready', 'partial')",
            [],
        )?;

        // 3d. 清理孤儿 building 条目（不变量 C3）
        let orphan_symbols = conn.execute(
            "DELETE FROM cas_symbols WHERE cas_key IN
             (SELECT cas_key FROM cas_file_cache WHERE state = 'building')",
            [],
        )?;
        let orphan_raw_calls = conn.execute(
            "DELETE FROM cas_raw_calls WHERE cas_key IN
             (SELECT cas_key FROM cas_file_cache WHERE state = 'building')",
            [],
        )?;
        let orphan_imports = conn.execute(
            "DELETE FROM cas_imports WHERE cas_key IN
             (SELECT cas_key FROM cas_file_cache WHERE state = 'building')",
            [],
        )?;
        let orphan_symbol_contents = conn.execute(
            "DELETE FROM cas_symbol_contents WHERE content_hash NOT IN
             (SELECT DISTINCT symbol_content_hash FROM cas_symbols)",
            [],
        )?;
        let orphan_files =
            conn.execute("DELETE FROM cas_file_cache WHERE state = 'building'", [])?;

        // 3e. 清理过期 pending_refs
        let expired_refs = conn.execute(
            "DELETE FROM cas_pending_refs WHERE expires_at <= ?1",
            params![now],
        )?;

        conn.execute("DROP TABLE _gc_live", [])?;

        stats.deleted_symbols = deleted_symbols + orphan_symbols;
        stats.deleted_raw_calls = deleted_raw_calls + orphan_raw_calls;
        stats.deleted_imports = deleted_imports + orphan_imports;
        stats.deleted_symbol_contents = deleted_symbol_contents + orphan_symbol_contents;
        stats.deleted_files = deleted_files + orphan_files;
        stats.expired_refs = expired_refs;
        Ok(stats)
    }

    /// GC 未引用且超过 grace_days 的 CAS 条目（对应 Python daemon_server.py `gc.cas` method）
    ///
    /// Python 原实现：`DELETE FROM cas_contents WHERE ref_count = 0 AND created_at < ?`
    /// 但 Rust schema 用 `cas_file_cache`（无 `ref_count` 列），故采用等价语义：
    ///
    /// 删除规则：
    /// 1. `cas_file_cache` 中 `state IN ('ready', 'partial') AND parsed_at < now - grace_days*86400`
    /// 2. 且 `cas_key` 不在 `cas_pending_refs`（未过期）中
    /// 3. 级联删除 `cas_symbols` / `cas_raw_calls` / `cas_imports` 中关联行
    /// 4. 清理 `cas_symbol_contents` 中不再被任何 symbol 引用的 content_hash
    /// 5. 清理过期的 `cas_pending_refs`（`expires_at <= now`）
    ///
    /// 与 `gc(live_keys, ...)` 的区别：
    /// - `gc` 需要 manifest 提供的 `live_keys`（精确引用集），用于 snapshot GC
    /// - `gc_unreferenced` 基于 grace_days 时间窗，用于运维定期清理
    ///
    /// 返回：删除的 `cas_file_cache` 行数（不含子表）
    pub fn gc_unreferenced(&self, grace_days: u32) -> Result<u64, CasPublishError> {
        // G6: 先获取文件锁（RAII，drop 自动释放）
        let _gc_lock = self.acquire_gc_lock()?;

        let now = now_ts();
        let cutoff = now - (grace_days as f64) * 86400.0;
        let conn = self.conn.lock().unwrap();
        conn.execute_batch("BEGIN IMMEDIATE")?;

        let result = (|| {
            // 1. 创建临时表存放待删除的 cas_key
            conn.execute(
                "CREATE TEMP TABLE IF NOT EXISTS _gc_stale (cas_key TEXT PRIMARY KEY)",
                [],
            )?;
            conn.execute("DELETE FROM _gc_stale", [])?;

            // 2. 找出 ready/partial + parsed_at < cutoff + 不在未过期 pending_refs 的 cas_key
            {
                let mut stmt = conn.prepare(
                    "INSERT OR IGNORE INTO _gc_stale
                     SELECT cas_key FROM cas_file_cache
                     WHERE state IN ('ready', 'partial') AND parsed_at < ?1
                     AND cas_key NOT IN (
                         SELECT DISTINCT cas_key FROM cas_pending_refs WHERE expires_at > ?2
                     )",
                )?;
                stmt.execute(params![cutoff, now])?;
            }

            // 3. 检查是否有待删除条目
            let stale_count: i64 =
                conn.query_row("SELECT COUNT(*) FROM _gc_stale", [], |row| row.get(0))?;
            if stale_count == 0 {
                conn.execute("DROP TABLE _gc_stale", [])?;
                return Ok(0u64);
            }

            // 4. 级联删除子表
            conn.execute(
                "DELETE FROM cas_symbols WHERE cas_key IN (SELECT cas_key FROM _gc_stale)",
                [],
            )?;
            conn.execute(
                "DELETE FROM cas_raw_calls WHERE cas_key IN (SELECT cas_key FROM _gc_stale)",
                [],
            )?;
            conn.execute(
                "DELETE FROM cas_imports WHERE cas_key IN (SELECT cas_key FROM _gc_stale)",
                [],
            )?;

            // 5. 删除父表
            let deleted = conn.execute(
                "DELETE FROM cas_file_cache WHERE cas_key IN (SELECT cas_key FROM _gc_stale)",
                [],
            )?;

            // 6. 清理孤儿 cas_symbol_contents
            conn.execute(
                "DELETE FROM cas_symbol_contents WHERE content_hash NOT IN
                 (SELECT DISTINCT symbol_content_hash FROM cas_symbols)",
                [],
            )?;

            // 7. 清理过期 pending_refs
            conn.execute(
                "DELETE FROM cas_pending_refs WHERE expires_at <= ?1",
                params![now],
            )?;

            // 8. 清理临时表
            conn.execute("DROP TABLE _gc_stale", [])?;

            Ok(deleted as u64)
        })();

        match result {
            Ok(n) => {
                conn.execute_batch("COMMIT")?;
                Ok(n)
            }
            Err(e) => {
                let _ = conn.execute_batch("ROLLBACK");
                Err(e)
            }
        }
    }

    // ---- file_generations 两阶段 CAS（对应 Python db_cas.py:file_generation_seen/committed）----

    /// 第一阶段 seen：记录已看到的 generation。
    ///
    /// 协议：BEGIN IMMEDIATE → 条件 UPDATE（generation < incoming 才更新）→ COMMIT
    /// stale seq 直接丢弃，不报错。
    ///
    /// 返回：true=seen 更新成功，false=stale seq
    pub fn file_generation_seen(
        &self,
        workspace_id: i64,
        rel_path: &str,
        session_id: &str,
        epoch: i64,
        seq: i64,
    ) -> Result<bool, CasPublishError> {
        let incoming_gen = format!("{}:{}", epoch, seq);
        let conn = self.conn.lock().unwrap();
        conn.execute_batch("BEGIN IMMEDIATE")?;
        let result = Self::file_generation_seen_inner(
            &conn,
            workspace_id,
            rel_path,
            session_id,
            epoch,
            seq,
            &incoming_gen,
        );
        match result {
            Ok(seen) => {
                conn.execute_batch("COMMIT")?;
                Ok(seen)
            }
            Err(e) => {
                let _ = conn.execute_batch("ROLLBACK");
                Err(e)
            }
        }
    }

    /// 确保 file_generations 表存在（幂等 DDL，供短连接 facade 复用）。
    pub(crate) fn ensure_file_generations_table(conn: &Connection) -> Result<(), CasPublishError> {
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS file_generations (
                workspace_id INTEGER NOT NULL,
                rel_path TEXT NOT NULL,
                latest_session_id TEXT DEFAULT '',
                latest_session_epoch INTEGER DEFAULT 0,
                latest_seq INTEGER DEFAULT 0,
                latest_seen_generation TEXT DEFAULT '',
                latest_committed_generation TEXT DEFAULT '',
                PRIMARY KEY (workspace_id, rel_path)
            );",
        )?;
        Ok(())
    }

    pub(crate) fn file_generation_seen_inner(
        conn: &Connection,
        workspace_id: i64,
        rel_path: &str,
        session_id: &str,
        epoch: i64,
        seq: i64,
        incoming_gen: &str,
    ) -> Result<bool, CasPublishError> {
        // 确保 file_generations 行存在
        conn.execute(
            "INSERT OR IGNORE INTO file_generations
             (workspace_id, rel_path, latest_session_id, latest_session_epoch,
              latest_seq, latest_seen_generation, latest_committed_generation)
             VALUES (?1, ?2, '', 0, 0, '', '')",
            params![workspace_id, rel_path],
        )?;

        // 原子查询 latest_seen_generation 与 latest_committed_generation
        let mut stmt = conn.prepare(
            "SELECT latest_seen_generation, latest_committed_generation FROM file_generations
             WHERE workspace_id = ?1 AND rel_path = ?2",
        )?;
        let mut rows = stmt.query(params![workspace_id, rel_path])?;
        let (existing_seen, existing_committed): (Option<String>, Option<String>) =
            if let Some(row) = rows.next()? {
                (row.get(0)?, row.get(1)?)
            } else {
                (None, None)
            };

        // 1. 检查已提交代际（stale commit 拦截）
        if let Some(committed_gen) = existing_committed {
            if !committed_gen.is_empty() {
                if let Some((c_epoch, c_seq)) = parse_generation(&committed_gen) {
                    if epoch < c_epoch || (epoch == c_epoch && seq <= c_seq) {
                        return Ok(false);
                    }
                }
            }
        }

        // 2. 检查已观察代际（防 stale re-seen 竞争：未提交的新代际存在时，更旧的代际不可覆写）
        if let Some(seen_gen) = existing_seen {
            if !seen_gen.is_empty() {
                if let Some((s_epoch, s_seq)) = parse_generation(&seen_gen) {
                    if epoch < s_epoch || (epoch == s_epoch && seq < s_seq) {
                        // 严格小于既有 seen 代际 -> 属于更旧的请求，直接拒绝，保护已有 newer uncommitted generation
                        return Ok(false);
                    }
                }
            }
        }

        // 更新 seen generation
        conn.execute(
            "UPDATE file_generations SET
             latest_session_id = ?1, latest_session_epoch = ?2,
             latest_seq = ?3, latest_seen_generation = ?4
             WHERE workspace_id = ?5 AND rel_path = ?6",
            params![session_id, epoch, seq, incoming_gen, workspace_id, rel_path],
        )?;
        Ok(true)
    }

    /// 第二阶段 committed：条件 UPDATE 确认 manifest 已提交。
    ///
    /// 返回：true=committed 更新成功，false=stale（其他 handler 已覆盖 seen）
    pub fn file_generation_committed(
        &self,
        workspace_id: i64,
        rel_path: &str,
        epoch: i64,
        seq: i64,
    ) -> Result<bool, CasPublishError> {
        let incoming_gen = format!("{}:{}", epoch, seq);
        let conn = self.conn.lock().unwrap();
        conn.execute_batch("BEGIN IMMEDIATE")?;
        let result = Self::file_generation_committed_inner(
            &conn,
            workspace_id,
            rel_path,
            epoch,
            seq,
            &incoming_gen,
        );
        match result {
            Ok(committed) => {
                conn.execute_batch("COMMIT")?;
                Ok(committed)
            }
            Err(e) => {
                let _ = conn.execute_batch("ROLLBACK");
                Err(e)
            }
        }
    }

    pub(crate) fn file_generation_committed_inner(
        conn: &Connection,
        workspace_id: i64,
        rel_path: &str,
        _epoch: i64,
        _seq: i64,
        incoming_gen: &str,
    ) -> Result<bool, CasPublishError> {
        // 条件 UPDATE：只有 latest_seen_generation = incoming_gen 时才更新
        let affected = conn.execute(
            "UPDATE file_generations SET latest_committed_generation = ?1
             WHERE workspace_id = ?2 AND rel_path = ?3
             AND latest_seen_generation = ?4",
            params![incoming_gen, workspace_id, rel_path, incoming_gen],
        )?;
        Ok(affected == 1)
    }

    /// P0-1 v2 修复：回滚 committed generation（清空 latest_committed_generation）。
    ///
    /// 用于 replicate / snapshot publish 失败时回滚 committed 状态，
    /// 让同 seq 重试时 stale 检查（基于 latest_committed_generation）不会拒绝。
    ///
    /// 条件 UPDATE：只清除 latest_committed_generation == incoming_gen 的行，
    /// 避免清除其他 handler 已更新的更新的 committed generation。
    pub fn file_generation_uncommit(
        &self,
        workspace_id: i64,
        rel_path: &str,
    ) -> Result<bool, CasPublishError> {
        let conn = self.conn.lock().unwrap();
        conn.execute_batch("BEGIN IMMEDIATE")?;
        let result = Self::file_generation_uncommit_inner(&conn, workspace_id, rel_path);
        match result {
            Ok(uncommitted) => {
                conn.execute_batch("COMMIT")?;
                Ok(uncommitted)
            }
            Err(e) => {
                let _ = conn.execute_batch("ROLLBACK");
                Err(e)
            }
        }
    }

    pub(crate) fn file_generation_uncommit_inner(
        conn: &Connection,
        workspace_id: i64,
        rel_path: &str,
    ) -> Result<bool, CasPublishError> {
        // 清空 latest_committed_generation（设为空字符串）
        // 条件：latest_committed_generation 非空（避免无操作 UPDATE）
        let affected = conn.execute(
            "UPDATE file_generations SET latest_committed_generation = '' \
             WHERE workspace_id = ?1 AND rel_path = ?2 \
             AND latest_committed_generation != ''",
            params![workspace_id, rel_path],
        )?;
        Ok(affected > 0)
    }

    /// 查询 file_generation 状态（用于测试和调试）
    pub fn get_file_generation(
        &self,
        workspace_id: i64,
        rel_path: &str,
    ) -> Result<Option<FileGenerationRow>, rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT workspace_id, rel_path, latest_session_id, latest_session_epoch,
                    latest_seq, latest_seen_generation, latest_committed_generation
             FROM file_generations WHERE workspace_id = ?1 AND rel_path = ?2",
        )?;
        let mut rows = stmt.query(params![workspace_id, rel_path])?;
        if let Some(row) = rows.next()? {
            Ok(Some(FileGenerationRow {
                workspace_id: row.get(0)?,
                rel_path: row.get(1)?,
                latest_session_id: row.get(2)?,
                latest_session_epoch: row.get(3)?,
                latest_seq: row.get(4)?,
                latest_seen_generation: row.get(5)?,
                latest_committed_generation: row.get(6)?,
            }))
        } else {
            Ok(None)
        }
    }

    /// 会话级重置：新 session 建立后把 workspace 所有 file_generations 的
    /// 归属 session 更新并清零 seq/seen（新 session 的 seq 从 1 开始）。
    ///
    /// 对应 Python `server/replicator.py::daemon_handle_connect` 的重置 SQL
    /// 与 Rust `daemon/replicator.rs::daemon_handle_connect_inner` 第 5 步。
    pub fn file_generation_reset(
        &self,
        workspace_id: i64,
        session_id: &str,
        epoch: i64,
    ) -> Result<(), CasPublishError> {
        let conn = self.conn.lock().unwrap();
        conn.execute_batch("BEGIN IMMEDIATE")?;
        let result = Self::file_generation_reset_inner(&conn, workspace_id, session_id, epoch);
        match result {
            Ok(()) => {
                conn.execute_batch("COMMIT")?;
                Ok(())
            }
            Err(e) => {
                let _ = conn.execute_batch("ROLLBACK");
                Err(e)
            }
        }
    }

    /// 会话级重置 inner（供短连接 facade 复用，调用方负责事务）。
    pub(crate) fn file_generation_reset_inner(
        conn: &Connection,
        workspace_id: i64,
        session_id: &str,
        epoch: i64,
    ) -> Result<(), CasPublishError> {
        conn.execute(
            "UPDATE file_generations SET latest_session_id = ?1,
             latest_session_epoch = ?2, latest_seq = 0,
             latest_seen_generation = '' WHERE workspace_id = ?3",
            params![session_id, epoch, workspace_id],
        )?;
        Ok(())
    }

    /// 统计 cas_file_cache 行数（用于测试）
    pub fn count_cas_files(&self) -> Result<i64, rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        conn.query_row("SELECT COUNT(*) FROM cas_file_cache", [], |row| row.get(0))
    }

    /// 查询 cas_file_cache state（用于测试）
    pub fn get_cas_state(&self, cas_key: &str) -> Result<Option<String>, rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare("SELECT state FROM cas_file_cache WHERE cas_key = ?1")?;
        let mut rows = stmt.query(params![cas_key])?;
        if let Some(row) = rows.next()? {
            Ok(Some(row.get(0)?))
        } else {
            Ok(None)
        }
    }
}

/// 解析 "epoch:seq" 字符串为 (epoch, seq)
fn parse_generation(gen: &str) -> Option<(i64, i64)> {
    let mut parts = gen.splitn(2, ':');
    let epoch_str = parts.next()?;
    let seq_str = parts.next()?;
    Some((epoch_str.parse().ok()?, seq_str.parse().ok()?))
}

// ============================================
// 数据结构
// ============================================

/// G6: GC 文件锁 RAII guard。
///
/// 持有 `fs2::File` 的 exclusive lock，drop 时自动释放。
/// 用于 `CasStore::gc` 和 `gc_unreferenced` 入口防跨进程并发 GC。
///
/// **不可 Clone**：同一时刻只能有一个 owner 持有锁。
pub struct GcLockGuard {
    /// 持有文件句柄，drop 时 fs2 自动 unlock
    _file: std::fs::File,
}

impl Drop for GcLockGuard {
    fn drop(&mut self) {
        // fs2::FileExt::unlock 在 Drop 时由 fs2 内部处理，
        // 但显式调用更清晰（忽略错误：进程退出时锁会自动释放）
        let _ = fs2::FileExt::unlock(&self._file);
    }
}

impl std::fmt::Debug for GcLockGuard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GcLockGuard")
            .field("file", &self._file)
            .finish()
    }
}

/// cas_file_cache 行（对应 Python cas_lookup 返回的 dict）
#[derive(Debug, Clone)]
pub struct CasFileCacheRow {
    pub cas_key: String,
    pub content_hash: String,
    pub language: String,
    pub file_size: i64,
    pub total_lines: i64,
    pub parser_version: String,
    pub callwarden_version: String,
    pub extraction_config_version: String,
    pub abi_version: String,
    pub input_abi_version: String,
    pub state: String,
    pub parsed_at: f64,
}

/// file_generations 行
#[derive(Debug, Clone)]
pub struct FileGenerationRow {
    pub workspace_id: i64,
    pub rel_path: String,
    pub latest_session_id: String,
    pub latest_session_epoch: i64,
    pub latest_seq: i64,
    pub latest_seen_generation: String,
    pub latest_committed_generation: String,
}

/// CAS 发布错误
#[derive(Debug)]
pub enum CasPublishError {
    Sqlite(rusqlite::Error),
    /// G6: 文件锁获取失败（跨进程 GC 互斥）
    Lock(String),
    InvalidInput(String),
}

impl std::fmt::Display for CasPublishError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CasPublishError::Sqlite(e) => write!(f, "SQLite 错误: {}", e),
            CasPublishError::Lock(msg) => write!(f, "GC 文件锁错误: {}", msg),
            CasPublishError::InvalidInput(msg) => write!(f, "CAS 输入无效: {}", msg),
        }
    }
}

impl std::error::Error for CasPublishError {}

impl From<rusqlite::Error> for CasPublishError {
    fn from(e: rusqlite::Error) -> Self {
        CasPublishError::Sqlite(e)
    }
}

/// CAS GC 统计
#[derive(Debug, Default, Clone)]
pub struct CasGcStats {
    pub deleted_symbols: usize,
    pub deleted_raw_calls: usize,
    pub deleted_imports: usize,
    pub deleted_symbol_contents: usize,
    pub deleted_files: usize,
    pub expired_refs: usize,
}

// ============================================
// 单元测试
// ============================================

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn make_store() -> CasStore {
        CasStore::open_in_memory().unwrap()
    }

    fn make_input() -> CasPublishInput {
        CasPublishInput {
            file_size: 100,
            total_lines: 10,
            symbols: vec![
                CasSymbolInput {
                    local_symbol_id: 1,
                    name: "foo".to_string(),
                    qualified_name: "module.foo".to_string(),
                    parent_id: None,
                    kind: "fn".to_string(),
                    start_line: 1,
                    end_line: 5,
                    start_col: 0,
                    end_col: 0,
                    start_byte: 0,
                    end_byte: 50,
                    visibility: "public".to_string(),
                    signature: "fn foo()".to_string(),
                    has_comment: false,
                    depth: -1,
                    content: "fn foo() {}".to_string(),
                },
                CasSymbolInput {
                    local_symbol_id: 2,
                    name: "bar".to_string(),
                    qualified_name: "module.bar".to_string(),
                    parent_id: Some(1),
                    kind: "fn".to_string(),
                    start_line: 7,
                    end_line: 9,
                    start_col: 0,
                    end_col: 0,
                    start_byte: 60,
                    end_byte: 100,
                    visibility: "private".to_string(),
                    signature: "fn bar()".to_string(),
                    has_comment: true,
                    depth: 0,
                    content: "fn bar() {}".to_string(),
                },
            ],
            raw_calls: vec![CasRawCallInput {
                caller_id: Some(1),
                caller_name: "foo".to_string(),
                callee_name: "bar".to_string(),
                line: 3,
                ordinal: 0,
            }],
            imports: vec![CasImportInput {
                path: "std::collections".to_string(),
                kind: "use".to_string(),
            }],
        }
    }

    // ---- compute_cas_key_v1 测试 ----

    #[test]
    fn test_compute_cas_key_v1_deterministic() {
        let k1 = compute_cas_key_v1("hash1", "rust", "0.1.0", "0.2.0", "v1", "v1", "v1");
        let k2 = compute_cas_key_v1("hash1", "rust", "0.1.0", "0.2.0", "v1", "v1", "v1");
        assert_eq!(k1, k2);
        assert_eq!(k1.len(), 64); // sha256 hex = 64 字符
    }

    #[test]
    fn test_compute_cas_key_v1_differs_on_inputs() {
        let base = compute_cas_key_v1("hash1", "rust", "0.1.0", "0.2.0", "v1", "v1", "v1");
        // 任一字段不同，cas_key 应不同
        assert_ne!(
            base,
            compute_cas_key_v1("hash2", "rust", "0.1.0", "0.2.0", "v1", "v1", "v1")
        );
        assert_ne!(
            base,
            compute_cas_key_v1("hash1", "python", "0.1.0", "0.2.0", "v1", "v1", "v1")
        );
        assert_ne!(
            base,
            compute_cas_key_v1("hash1", "rust", "0.2.0", "0.2.0", "v1", "v1", "v1")
        );
    }

    #[test]
    fn test_compute_symbol_content_hash_deterministic() {
        let h1 = compute_symbol_content_hash("fn foo() {}");
        let h2 = compute_symbol_content_hash("fn foo() {}");
        assert_eq!(h1, h2);
        assert_eq!(h1.len(), 64);
    }

    // ---- CasStore schema 初始化测试 ----

    #[test]
    fn test_open_in_memory_initializes_schema() {
        let store = make_store();
        // 表应该存在（count 不报错即表示表存在）
        assert_eq!(store.count_cas_files().unwrap(), 0);
    }

    // ---- cas_publish + cas_lookup 测试 ----

    #[test]
    fn test_publish_then_lookup_returns_ready() {
        let store = make_store();
        let cas_key = compute_cas_key_v1("hash1", "rust", "0.1.0", "0.2.0", "v1", "v1", "v1");
        let input = make_input();

        store
            .publish(
                &cas_key, "hash1", "rust", &input, "0.1.0", "0.2.0", "v1", "v1", "v1",
            )
            .unwrap();

        // 查询应命中，state='ready'
        let row = store.lookup(&cas_key).unwrap();
        assert!(row.is_some());
        let row = row.unwrap();
        assert_eq!(row.cas_key, cas_key);
        assert_eq!(row.content_hash, "hash1");
        assert_eq!(row.language, "rust");
        assert_eq!(row.state, "ready");
        assert_eq!(row.file_size, 100);
        assert_eq!(row.total_lines, 10);
    }

    #[test]
    fn test_publish_preserves_parse_fact_local_ids() {
        let store = make_store();
        let cas_key = compute_cas_key_v1("identity", "rust", "0.1.0", "0.2.0", "v1", "v1", "v1");
        let input = make_input();

        store
            .publish(
                &cas_key, "identity", "rust", &input, "0.1.0", "0.2.0", "v1", "v1", "v1",
            )
            .unwrap();

        let conn = store.conn.lock().unwrap();
        let mut stmt = conn
            .prepare(
                "SELECT name, local_symbol_id, lexical_parent_local_id
                 FROM cas_symbols WHERE cas_key = ?1 ORDER BY local_symbol_id",
            )
            .unwrap();
        let rows: Vec<(String, i64, Option<i64>)> = stmt
            .query_map(params![cas_key], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?))
            })
            .unwrap()
            .map(|row| row.unwrap())
            .collect();

        assert_eq!(
            rows,
            vec![
                ("foo".to_string(), 1, None),
                ("bar".to_string(), 2, Some(1)),
            ]
        );
    }

    #[test]
    fn test_publish_rejects_zero_local_id() {
        let store = make_store();
        let cas_key = compute_cas_key_v1("invalid-id", "rust", "0.1.0", "0.2.0", "v1", "v1", "v1");
        let mut input = make_input();
        input.symbols[0].local_symbol_id = 0;

        let error = store
            .publish(
                &cas_key,
                "invalid-id",
                "rust",
                &input,
                "0.1.0",
                "0.2.0",
                "v1",
                "v1",
                "v1",
            )
            .unwrap_err();
        assert!(matches!(error, CasPublishError::InvalidInput(_)));
        assert_eq!(store.count_cas_files().unwrap(), 0);
    }

    #[test]
    fn test_lookup_returns_none_for_missing() {
        let store = make_store();
        let row = store.lookup("nonexistent").unwrap();
        assert!(row.is_none());
    }

    #[test]
    fn test_lookup_returns_none_for_building_state() {
        let store = make_store();
        let cas_key = compute_cas_key_v1("hash1", "rust", "0.1.0", "0.2.0", "v1", "v1", "v1");
        let input = make_input();

        // 直接 INSERT building 状态（模拟崩溃残留）
        {
            let conn = store.conn.lock().unwrap();
            conn.execute(
                "INSERT INTO cas_file_cache
                 (cas_key, content_hash, language, file_size, total_lines,
                  parser_version, callwarden_version, extraction_config_version,
                  abi_version, input_abi_version, state, parsed_at)
                 VALUES (?1, ?2, ?3, 0, 0, 'pv', 'cv', 'ec', 'av', 'iav', 'building', 0.0)",
                params![cas_key, "hash1", "rust"],
            )
            .unwrap();
        }

        // lookup 应返回 None（state != 'ready'）
        let row = store.lookup(&cas_key).unwrap();
        assert!(row.is_none());
    }

    // ---- cas_publish 幂等性测试 ----

    #[test]
    fn test_publish_idempotent_same_cas_key() {
        let store = make_store();
        let cas_key = compute_cas_key_v1("hash1", "rust", "0.1.0", "0.2.0", "v1", "v1", "v1");
        let input = make_input();

        // 相同 cas_key publish 两次应该成功（INSERT OR IGNORE + UPDATE ready）
        store
            .publish(
                &cas_key, "hash1", "rust", &input, "0.1.0", "0.2.0", "v1", "v1", "v1",
            )
            .unwrap();
        store
            .publish(
                &cas_key, "hash1", "rust", &input, "0.1.0", "0.2.0", "v1", "v1", "v1",
            )
            .unwrap();

        // 仍然只有一条记录，state='ready'
        assert_eq!(store.count_cas_files().unwrap(), 1);
        assert_eq!(
            store.get_cas_state(&cas_key).unwrap(),
            Some("ready".to_string())
        );
    }

    #[test]
    fn test_publish_with_empty_symbols() {
        let store = make_store();
        let cas_key = compute_cas_key_v1("hash1", "rust", "0.1.0", "0.2.0", "v1", "v1", "v1");
        let input = CasPublishInput {
            file_size: 0,
            total_lines: 0,
            symbols: vec![],
            raw_calls: vec![],
            imports: vec![],
        };

        store
            .publish(
                &cas_key, "hash1", "rust", &input, "0.1.0", "0.2.0", "v1", "v1", "v1",
            )
            .unwrap();
        assert_eq!(
            store.get_cas_state(&cas_key).unwrap(),
            Some("ready".to_string())
        );
    }

    // ---- cas_pin 测试 ----

    #[test]
    fn test_pin_inserts_pending_ref() {
        let store = make_store();
        let cas_key = compute_cas_key_v1("hash1", "rust", "0.1.0", "0.2.0", "v1", "v1", "v1");
        let input = make_input();
        store
            .publish(
                &cas_key, "hash1", "rust", &input, "0.1.0", "0.2.0", "v1", "v1", "v1",
            )
            .unwrap();

        // pin
        store.pin(&cas_key, 1, 3600.0).unwrap();

        // 验证 pin 已写入
        let conn = store.conn.lock().unwrap();
        let count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM cas_pending_refs WHERE cas_key = ?1 AND workspace_id = 1",
                params![cas_key],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(count, 1);
    }

    #[test]
    fn test_pin_idempotent_same_workspace() {
        let store = make_store();
        let cas_key = compute_cas_key_v1("hash1", "rust", "0.1.0", "0.2.0", "v1", "v1", "v1");
        let input = make_input();
        store
            .publish(
                &cas_key, "hash1", "rust", &input, "0.1.0", "0.2.0", "v1", "v1", "v1",
            )
            .unwrap();

        // 同一 workspace pin 两次（INSERT OR REPLACE 幂等）
        store.pin(&cas_key, 1, 3600.0).unwrap();
        store.pin(&cas_key, 1, 3600.0).unwrap();

        let conn = store.conn.lock().unwrap();
        let count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM cas_pending_refs WHERE cas_key = ?1 AND workspace_id = 1",
                params![cas_key],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(count, 1);
    }

    // ---- cas_gc 测试 ----

    #[test]
    fn test_gc_deletes_unreferenced_files() {
        let store = make_store();
        let cas_key1 = compute_cas_key_v1("hash1", "rust", "0.1.0", "0.2.0", "v1", "v1", "v1");
        let cas_key2 = compute_cas_key_v1("hash2", "rust", "0.1.0", "0.2.0", "v1", "v1", "v1");
        let input = make_input();
        store
            .publish(
                &cas_key1, "hash1", "rust", &input, "0.1.0", "0.2.0", "v1", "v1", "v1",
            )
            .unwrap();
        store
            .publish(
                &cas_key2, "hash2", "rust", &input, "0.1.0", "0.2.0", "v1", "v1", "v1",
            )
            .unwrap();
        assert_eq!(store.count_cas_files().unwrap(), 2);

        // live set 只保留 cas_key1
        let mut live = HashSet::new();
        live.insert(cas_key1.clone());
        let stats = store.gc(&live, 7.0).unwrap();

        // cas_key2 应该被删除
        assert_eq!(store.count_cas_files().unwrap(), 1);
        assert!(store.get_cas_state(&cas_key2).is_ok());
        assert_eq!(store.get_cas_state(&cas_key2).unwrap(), None);
        // cas_key1 应该保留
        assert_eq!(
            store.get_cas_state(&cas_key1).unwrap(),
            Some("ready".to_string())
        );
        // 统计应该删除了 1 个 file + 2 个 symbols + 1 raw_call + 1 import
        assert_eq!(stats.deleted_files, 1);
        assert_eq!(stats.deleted_symbols, 2);
    }

    #[test]
    fn test_gc_preserves_pinned_keys() {
        let store = make_store();
        let cas_key1 = compute_cas_key_v1("hash1", "rust", "0.1.0", "0.2.0", "v1", "v1", "v1");
        let cas_key2 = compute_cas_key_v1("hash2", "rust", "0.1.0", "0.2.0", "v1", "v1", "v1");
        let input = make_input();
        store
            .publish(
                &cas_key1, "hash1", "rust", &input, "0.1.0", "0.2.0", "v1", "v1", "v1",
            )
            .unwrap();
        store
            .publish(
                &cas_key2, "hash2", "rust", &input, "0.1.0", "0.2.0", "v1", "v1", "v1",
            )
            .unwrap();

        // pin cas_key2（GC 保护窗口）
        store.pin(&cas_key2, 1, 3600.0).unwrap();

        // live set 为空（即没有任何 manifest 引用）
        let live = HashSet::new();
        let stats = store.gc(&live, 7.0).unwrap();

        // cas_key1 应该被删除，cas_key2 因为 pin 保留
        assert_eq!(store.count_cas_files().unwrap(), 1);
        assert_eq!(
            store.get_cas_state(&cas_key1).unwrap(),
            None,
            "cas_key1 应该被删除"
        );
        assert_eq!(
            store.get_cas_state(&cas_key2).unwrap(),
            Some("ready".to_string()),
            "cas_key2 应该因 pin 保留"
        );
    }

    #[test]
    fn test_gc_cleans_orphan_building_state() {
        let store = make_store();
        // 直接插入 building 状态（模拟崩溃残留，不变量 C3）
        let cas_key = "orphan_building_key";
        {
            let conn = store.conn.lock().unwrap();
            conn.execute(
                "INSERT INTO cas_file_cache
                 (cas_key, content_hash, language, file_size, total_lines,
                  parser_version, callwarden_version, extraction_config_version,
                  abi_version, input_abi_version, state, parsed_at)
                 VALUES (?1, 'hash', 'rust', 0, 0, 'pv', 'cv', 'ec', 'av', 'iav', 'building', 0.0)",
                params![cas_key],
            )
            .unwrap();
        }

        // GC 应该清理 building 状态
        let live = HashSet::new();
        let stats = store.gc(&live, 7.0).unwrap();

        assert_eq!(store.count_cas_files().unwrap(), 0);
        assert_eq!(stats.deleted_files, 1); // orphan_files
    }

    #[test]
    fn test_gc_cleans_unreferenced_partial_state() {
        let store = make_store();
        let cas_key = "orphan_partial_key";
        {
            let conn = store.conn.lock().unwrap();
            conn.execute(
                "INSERT INTO cas_file_cache
                 (cas_key, content_hash, language, file_size, total_lines,
                  parser_version, callwarden_version, extraction_config_version,
                  abi_version, input_abi_version, state, parsed_at)
                 VALUES (?1, 'hash', 'rust', 0, 0, 'pv', 'cv', 'ec', 'av', 'iav', 'partial', 0.0)",
                params![cas_key],
            )
            .unwrap();
        }

        let stats = store.gc(&HashSet::new(), 7.0).unwrap();

        assert_eq!(store.count_cas_files().unwrap(), 0);
        assert_eq!(stats.deleted_files, 1);
    }

    // ---- file_generation_seen 测试 ----

    #[test]
    fn test_file_generation_seen_first_time() {
        let store = make_store();
        // 首次 seen 应该成功
        let seen = store
            .file_generation_seen(1, "src/main.rs", "session-1", 1, 1)
            .unwrap();
        assert!(seen);

        let row = store
            .get_file_generation(1, "src/main.rs")
            .unwrap()
            .unwrap();
        assert_eq!(row.latest_session_id, "session-1");
        assert_eq!(row.latest_session_epoch, 1);
        assert_eq!(row.latest_seq, 1);
        assert_eq!(row.latest_seen_generation, "1:1");
        assert_eq!(row.latest_committed_generation, ""); // 还没 committed
    }

    #[test]
    fn test_file_generation_seen_rejects_stale_seq() {
        // P0-1 修复后：stale 检查基于 latest_committed_generation（而非 latest_seen_generation）
        // 需要先 committed，才能拒绝 stale seq
        let store = make_store();
        // epoch=1, seq=5：先 seen 再 committed
        store
            .file_generation_seen(1, "src/main.rs", "session-1", 1, 5)
            .unwrap();
        store
            .file_generation_committed(1, "src/main.rs", 1, 5)
            .unwrap();

        // stale: epoch=1, seq=3（小于 committed 的 5）
        let seen = store
            .file_generation_seen(1, "src/main.rs", "session-1", 1, 3)
            .unwrap();
        assert!(
            !seen,
            "stale seq 应该被拒绝（committed=1:5 > incoming=1:3）"
        );

        // row 不应该被更新
        let row = store
            .get_file_generation(1, "src/main.rs")
            .unwrap()
            .unwrap();
        assert_eq!(row.latest_seq, 5);
    }

    #[test]
    fn test_file_generation_seen_rejects_stale_epoch() {
        // P0-1 修复后：stale 检查基于 latest_committed_generation
        let store = make_store();
        // epoch=2, seq=1：先 seen 再 committed
        store
            .file_generation_seen(1, "src/main.rs", "session-2", 2, 1)
            .unwrap();
        store
            .file_generation_committed(1, "src/main.rs", 2, 1)
            .unwrap();

        // stale: epoch=1（小于 committed 的 2）
        let seen = store
            .file_generation_seen(1, "src/main.rs", "session-1", 1, 100)
            .unwrap();
        assert!(
            !seen,
            "stale epoch 应该被拒绝（committed=2:1 > incoming=1:100）"
        );
    }

    #[test]
    fn test_file_generation_seen_accepts_newer_seq() {
        let store = make_store();
        store
            .file_generation_seen(1, "src/main.rs", "session-1", 1, 5)
            .unwrap();

        // newer: epoch=1, seq=10
        let seen = store
            .file_generation_seen(1, "src/main.rs", "session-1", 1, 10)
            .unwrap();
        assert!(seen);

        let row = store
            .get_file_generation(1, "src/main.rs")
            .unwrap()
            .unwrap();
        assert_eq!(row.latest_seq, 10);
        assert_eq!(row.latest_seen_generation, "1:10");
    }

    // ---- P0-1 v2: file_generation_uncommit 测试 ----

    #[test]
    fn test_file_generation_uncommit_clears_committed() {
        // P0-1 v2 修复：replicate/snapshot publish 失败时回滚 committed
        let store = make_store();
        // seen + committed: epoch=1, seq=5
        store
            .file_generation_seen(1, "src/main.rs", "session-1", 1, 5)
            .unwrap();
        store
            .file_generation_committed(1, "src/main.rs", 1, 5)
            .unwrap();

        // committed 应有值
        let row = store
            .get_file_generation(1, "src/main.rs")
            .unwrap()
            .unwrap();
        assert_eq!(row.latest_committed_generation, "1:5");

        // uncommit
        let uncommitted = store.file_generation_uncommit(1, "src/main.rs").unwrap();
        assert!(uncommitted, "uncommit 应返回 true（已清除 committed）");

        // committed 应清空
        let row = store
            .get_file_generation(1, "src/main.rs")
            .unwrap()
            .unwrap();
        assert_eq!(row.latest_committed_generation, "", "committed 应被清空");

        // seen 应保留（uncommit 只清 committed，不清 seen）
        assert_eq!(row.latest_seen_generation, "1:5");
    }

    #[test]
    fn test_file_generation_uncommit_allows_same_seq_retry() {
        // P0-1 v2 修复：uncommit 后同 seq 重试不会被 stale 拒绝
        let store = make_store();
        // seen + committed: epoch=1, seq=5
        store
            .file_generation_seen(1, "src/main.rs", "session-1", 1, 5)
            .unwrap();
        store
            .file_generation_committed(1, "src/main.rs", 1, 5)
            .unwrap();

        // uncommit（模拟 replicate 失败回滚）
        store.file_generation_uncommit(1, "src/main.rs").unwrap();

        // 同 seq 重试 file_generation_seen 应该被接受（committed 已清空）
        let seen = store
            .file_generation_seen(1, "src/main.rs", "session-1", 1, 5)
            .unwrap();
        assert!(seen, "uncommit 后同 seq 重试应被接受");
    }

    #[test]
    fn test_file_generation_uncommit_no_op_when_not_committed() {
        // P0-1 v2 修复：uncommit 未 committed 的行应返回 false（无操作）
        let store = make_store();
        // 只 seen，未 committed
        store
            .file_generation_seen(1, "src/main.rs", "session-1", 1, 5)
            .unwrap();

        let uncommitted = store.file_generation_uncommit(1, "src/main.rs").unwrap();
        assert!(!uncommitted, "未 committed 时 uncommit 应返回 false");
    }

    // ---- file_generation_committed 测试 ----

    #[test]
    fn test_file_generation_committed_updates_on_matching_seen() {
        let store = make_store();
        // seen: epoch=1, seq=5
        store
            .file_generation_seen(1, "src/main.rs", "session-1", 1, 5)
            .unwrap();

        // committed: epoch=1, seq=5（与 seen 一致）
        let committed = store
            .file_generation_committed(1, "src/main.rs", 1, 5)
            .unwrap();
        assert!(committed);

        let row = store
            .get_file_generation(1, "src/main.rs")
            .unwrap()
            .unwrap();
        assert_eq!(row.latest_committed_generation, "1:5");
    }

    #[test]
    fn test_file_generation_committed_rejects_stale() {
        let store = make_store();
        // seen: epoch=1, seq=5
        store
            .file_generation_seen(1, "src/main.rs", "session-1", 1, 5)
            .unwrap();

        // 其他 handler 已覆盖 seen（变为 epoch=1, seq=10）
        store
            .file_generation_seen(1, "src/main.rs", "session-1", 1, 10)
            .unwrap();

        // 现在 committed: epoch=1, seq=5 应该被拒绝（latest_seen_generation 已变为 "1:10"）
        let committed = store
            .file_generation_committed(1, "src/main.rs", 1, 5)
            .unwrap();
        assert!(!committed, "stale manifest commit 应该被条件 UPDATE 阻止");

        let row = store
            .get_file_generation(1, "src/main.rs")
            .unwrap()
            .unwrap();
        assert_eq!(row.latest_committed_generation, ""); // 仍然为空
    }

    // ---- 门槛 1：committed/replicate 失败回滚 + 双 handler 交错 集成测试 ----
    //
    // 复审报告 §6 门槛 1 要求：
    //   "把 committed 放到 snapshot publish 成功之后；Ok(false) 必须中止 stale handler，
    //    并补 snapshot 失败、双 handler 交错、同 seq 重试测试。"
    //
    // P0-1 v2 整改后流程：
    //   1. seen（条件 INSERT：epoch/seq 比 latest_seen 新才接受）
    //   2. merge_cas_to_codegraph（失败则不 committed，直接返回）
    //   3. committed（条件 UPDATE：latest_seen 仍为当前 handler 的 seen 才成功）
    //      - Ok(true)：继续 replicate
    //      - Ok(false)：seen 已被并发覆盖，中止 replicate（不发布 stale snapshot）
    //      - Err：committed 失败，中止 replicate
    //   4. replicate（snapshot publish）
    //      - success：完成
    //      - failure：uncommit 回滚 committed，让同 seq 重试时 stale 检查不会拒绝

    /// 门槛 1 集成测试：snapshot publish 失败 → uncommit 回滚 → 同 seq 重试可恢复
    ///
    /// 模拟完整流程：
    /// 1. handler A: seen (epoch=1, seq=5) → committed
    /// 2. replicate 失败（snapshot publish error）
    /// 3. uncommit 回滚 committed
    /// 4. 同 seq 重试 seen (epoch=1, seq=5) 应被接受（committed 已清空）
    #[test]
    fn test_integration_snapshot_fail_uncommit_then_retry() {
        let store = make_store();

        // 1. handler A: seen + committed
        let seen = store
            .file_generation_seen(1, "src/main.rs", "session-a", 1, 5)
            .unwrap();
        assert!(seen, "首次 seen 应被接受");
        let committed = store
            .file_generation_committed(1, "src/main.rs", 1, 5)
            .unwrap();
        assert!(committed, "committed 应成功（seen 匹配）");

        // 2. 模拟 replicate 失败（workspace.rs 中 repl_result.success == false 分支）
        // 3. uncommit 回滚 committed
        let uncommitted = store.file_generation_uncommit(1, "src/main.rs").unwrap();
        assert!(uncommitted, "uncommit 应返回 true（committed 已清空）");

        // 4. 同 seq 重试 seen 应被接受（committed 已清空，stale 检查不再拒绝）
        let retry_seen = store
            .file_generation_seen(1, "src/main.rs", "session-a", 1, 5)
            .unwrap();
        assert!(
            retry_seen,
            "门槛 1: uncommit 后同 seq 重试 seen 应被接受（committed 已清空）"
        );

        // 5. 重试 committed 也应成功
        let retry_committed = store
            .file_generation_committed(1, "src/main.rs", 1, 5)
            .unwrap();
        assert!(
            retry_committed,
            "门槛 1: 重试 committed 应成功（seen 仍匹配）"
        );
    }

    /// 门槛 1 集成测试：双 handler 交错 → Ok(false) 中止 stale handler
    ///
    /// 模拟完整流程：
    /// 1. handler A: seen (epoch=1, seq=5)
    /// 2. handler B: seen (epoch=1, seq=10) — 覆盖 A 的 seen（B 更新）
    /// 3. handler A: committed (epoch=1, seq=5) → Ok(false)（seen 已被 B 覆盖为 1:10）
    /// 4. handler A 应中止 replicate（不发布基于 stale generation 的 snapshot）
    #[test]
    fn test_integration_dual_handler_interleave_ok_false_aborts() {
        let store = make_store();

        // 1. handler A: seen (epoch=1, seq=5)
        let seen_a = store
            .file_generation_seen(1, "src/main.rs", "session-a", 1, 5)
            .unwrap();
        assert!(seen_a, "handler A 首次 seen 应被接受");

        // 2. handler B: seen (epoch=1, seq=10) — 覆盖 A 的 seen
        let seen_b = store
            .file_generation_seen(1, "src/main.rs", "session-b", 1, 10)
            .unwrap();
        assert!(seen_b, "handler B newer seen 应被接受");

        // 3. handler A: committed (epoch=1, seq=5) → Ok(false)
        //    seen 已被 B 覆盖为 "1:10"，A 的 "1:5" 已 stale
        let committed_a = store
            .file_generation_committed(1, "src/main.rs", 1, 5)
            .unwrap();
        assert!(
            !committed_a,
            "门槛 1: handler A committed 应返回 Ok(false)（seen 已被 B 并发覆盖），\
             A 必须中止 replicate 避免发布 stale snapshot"
        );

        // 4. 验证 committed_generation 仍为空（A 未成功 committed）
        let row = store
            .get_file_generation(1, "src/main.rs")
            .unwrap()
            .unwrap();
        assert_eq!(
            row.latest_committed_generation, "",
            "handler A committed 失败，latest_committed_generation 应仍为空"
        );
        assert_eq!(
            row.latest_seen_generation, "1:10",
            "latest_seen_generation 应为 B 的 1:10"
        );

        // 5. handler B: committed (epoch=1, seq=10) 应成功（B 是最新 seen）
        let committed_b = store
            .file_generation_committed(1, "src/main.rs", 1, 10)
            .unwrap();
        assert!(committed_b, "handler B committed 应成功（B 是最新 seen）");
    }

    /// 门槛 1 集成测试：同 seq 重试在未 uncommit 时被 stale 拒绝
    ///
    /// 对比测试：如果 committed 成功后不 uncommit（replicate 成功路径），
    /// 同 seq 重试 seen 应被 stale 检查拒绝（避免重复处理已发布的 generation）。
    #[test]
    fn test_integration_same_seq_retry_rejected_when_committed() {
        let store = make_store();

        // 1. seen + committed + replicate 成功（不 uncommit）
        store
            .file_generation_seen(1, "src/main.rs", "session-a", 1, 5)
            .unwrap();
        store
            .file_generation_committed(1, "src/main.rs", 1, 5)
            .unwrap();

        // 2. 同 seq 重试 seen 应被拒绝（committed 已存在，stale 检查阻止重复处理）
        let retry_seen = store
            .file_generation_seen(1, "src/main.rs", "session-a", 1, 5)
            .unwrap();
        assert!(
            !retry_seen,
            "门槛 1: committed 状态下同 seq 重试 seen 应被拒绝（避免重复发布已 committed generation）"
        );
    }

    // ---- parse_generation 辅助函数测试 ----

    #[test]
    fn test_parse_generation_valid() {
        assert_eq!(parse_generation("1:5"), Some((1, 5)));
        assert_eq!(parse_generation("100:200"), Some((100, 200)));
    }

    #[test]
    fn test_parse_generation_invalid() {
        assert_eq!(parse_generation("invalid"), None);
        assert_eq!(parse_generation("1:not_a_number"), None);
        assert_eq!(parse_generation(""), None);
    }

    // ---- G6: fs2 flock 跨进程 GC 互斥测试 ----

    #[test]
    fn test_gc_in_memory_skips_flock() {
        // G6: 内存模式（db_path = None）应跳过 flock，acquire_gc_lock 返回 Ok(None)
        let store = CasStore::open_in_memory().unwrap();
        assert!(store.db_path().is_none());
        let guard = store.acquire_gc_lock().unwrap();
        assert!(guard.is_none(), "内存模式应返回 None（跳过 flock）");
    }

    #[test]
    fn test_gc_file_mode_creates_lock_file() {
        // G6: 文件模式应在 db_path + ".lock" 创建锁文件
        let tmp = tempfile::tempdir().unwrap();
        let db_path = tmp.path().join("test_cas.db");
        let db_path_str = db_path.to_str().unwrap();
        let store = CasStore::open(db_path_str).unwrap();
        assert_eq!(store.db_path(), Some(db_path_str));

        // 获取锁
        let guard = store.acquire_gc_lock().unwrap();
        assert!(guard.is_some(), "文件模式应返回 Some(guard)");

        // 锁文件应存在
        let lock_path = format!("{}.lock", db_path_str);
        assert!(
            std::path::Path::new(&lock_path).exists(),
            "锁文件应存在: {}",
            lock_path
        );

        // guard drop 后锁释放（这里手动 drop 验证）
        drop(guard);

        // 再次获取应成功（锁已释放）
        let _guard2 = store.acquire_gc_lock().unwrap();
    }

    #[test]
    fn test_gc_file_mode_concurrent_lock_blocks_or_fails() {
        // G6: 两个 CasStore 实例（同一 db_path），第一个持锁时第二个应阻塞或失败
        // 注意：fs2::lock_exclusive 是阻塞调用，测试中用 try_lock_exclusive 验证互斥
        let tmp = tempfile::tempdir().unwrap();
        let db_path = tmp.path().join("concurrent_cas.db");
        let db_path_str = db_path.to_str().unwrap();
        // CasStore::open 会初始化 schema，验证两个实例能共享同一 db_path（WAL 模式）
        let _store1 = CasStore::open(db_path_str).unwrap();
        let _store2 = CasStore::open(db_path_str).unwrap();

        // 模拟 store1 持锁（直接操作 lock 文件，等价于 acquire_gc_lock 内部逻辑）
        let lock_path = format!("{}.lock", db_path_str);
        let file1 = std::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .open(&lock_path)
            .unwrap();
        fs2::FileExt::lock_exclusive(&file1).unwrap();

        // store2 尝试 lock_exclusive 应失败（用 try_lock_exclusive 非阻塞验证）
        let file2 = std::fs::OpenOptions::new()
            .write(true)
            .open(&lock_path)
            .unwrap();
        let result = fs2::FileExt::try_lock_exclusive(&file2);
        assert!(
            result.is_err(),
            "第二个实例 try_lock_exclusive 应失败（已被 file1 持有）"
        );

        // 释放 file1 的锁
        fs2::FileExt::unlock(&file1).unwrap();

        // 现在 store2 应能获取锁
        let file3 = std::fs::OpenOptions::new()
            .write(true)
            .open(&lock_path)
            .unwrap();
        let result = fs2::FileExt::try_lock_exclusive(&file3);
        assert!(result.is_ok(), "释放锁后应能获取");
    }

    #[test]
    fn test_gc_with_file_mode_succeeds() {
        // G6: 文件模式 CasStore.gc() 应正常工作（flock + BEGIN IMMEDIATE）
        let tmp = tempfile::tempdir().unwrap();
        let db_path = tmp.path().join("gc_test.db");
        let db_path_str = db_path.to_str().unwrap();
        let store = CasStore::open(db_path_str).unwrap();

        // 直接插入一条 ready 状态的记录（GC 目标）
        {
            let conn = store.conn.lock().unwrap();
            conn.execute(
                "INSERT INTO cas_file_cache
                 (cas_key, content_hash, language, file_size, total_lines,
                  parser_version, callwarden_version, extraction_config_version,
                  abi_version, input_abi_version, state, parsed_at)
                 VALUES (?1, 'hash', 'rust', 0, 0, 'pv', 'cv', 'ec', 'av', 'iav', 'ready', 0.0)",
                params!["file_gc_key"],
            )
            .unwrap();
        }

        // GC 清理所有（live_keys 为空）
        let live = HashSet::new();
        let stats = store.gc(&live, 7.0).unwrap();
        // 应删除 1 个 cas_file_cache 行
        assert_eq!(stats.deleted_files, 1);
    }

    #[test]
    fn test_gc_unreferenced_with_file_mode_succeeds() {
        // G6: 文件模式 CasStore.gc_unreferenced() 应正常工作
        let tmp = tempfile::tempdir().unwrap();
        let db_path = tmp.path().join("gc_unref_test.db");
        let db_path_str = db_path.to_str().unwrap();
        let store = CasStore::open(db_path_str).unwrap();

        // 直接插入一条 ready 状态的记录（parsed_at 为很久以前，触发 GC）
        {
            let conn = store.conn.lock().unwrap();
            conn.execute(
                "INSERT INTO cas_file_cache
                 (cas_key, content_hash, language, file_size, total_lines,
                  parser_version, callwarden_version, extraction_config_version,
                  abi_version, input_abi_version, state, parsed_at)
                 VALUES (?1, 'hash', 'rust', 0, 0, 'pv', 'cv', 'ec', 'av', 'iav', 'ready', 0.0)",
                params!["stale_key"],
            )
            .unwrap();
        }

        // gc_unreferenced 应删除（parsed_at=0.0 远小于 cutoff）
        let deleted = store.gc_unreferenced(7).unwrap();
        assert_eq!(deleted, 1);
    }

    /// R13-P0-1 回归测试：partial CAS 发布不会被 lookup() 命中
    ///
    /// 复审 §P0-1 描述的场景：
    /// 1. 第一次 partial 解析用 `publish_with_status(..., "partial")` 发布
    /// 2. 第二次相同内容 refresh 调用 `lookup()`，因 state='partial' 不匹配
    ///    `state='ready'` 条件，返回 `None`
    /// 3. 因此调用方必须重新 parse，snapshot_guard 会再次看到
    ///    `partial_published` 并阻止替换上一代好 snapshot
    ///
    /// 对比：正常 `publish()`（state='ready'）会被 `lookup()` 命中。
    #[test]
    fn test_r13_partial_publish_not_hit_by_lookup() {
        let store = make_store();
        let input = make_input();
        let cas_key = "test_r13_partial_key";
        let content_hash = "test_r13_partial_hash";

        // 1. 用 partial 状态发布
        store
            .publish_with_status(
                cas_key,
                content_hash,
                "rust",
                &input,
                "0.1.0",
                "0.2.0",
                "v1",
                "v1",
                "v1",
                "partial",
            )
            .unwrap();

        // 2. lookup() 应返回 None（state='partial' 不匹配 state='ready'）
        let lookup_result = store.lookup(cas_key).unwrap();
        assert!(
            lookup_result.is_none(),
            "R13-P0-1: partial 状态的 CAS 不应被 lookup() 命中，\
             防止第二次 refresh 绕过 snapshot_guard 的 partial 保护"
        );

        // 3. 直接查询 cas_file_cache 应能查到记录，且 state='partial'
        {
            let conn = store.conn().lock().unwrap();
            let state: String = conn
                .query_row(
                    "SELECT state FROM cas_file_cache WHERE cas_key = ?1",
                    params![cas_key],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(state, "partial", "CAS 记录应保留 state='partial'");
        }

        // 4. 对比：用 ready 状态发布另一个 cas_key，lookup() 应命中
        let ready_key = "test_r13_ready_key";
        store
            .publish_with_status(
                ready_key,
                content_hash,
                "rust",
                &input,
                "0.1.0",
                "0.2.0",
                "v1",
                "v1",
                "v1",
                "ready",
            )
            .unwrap();
        let ready_lookup = store.lookup(ready_key).unwrap();
        assert!(
            ready_lookup.is_some(),
            "ready 状态的 CAS 应被 lookup() 命中（对照组）"
        );
        assert_eq!(ready_lookup.unwrap().state, "ready");

        // 5. 将 partial cas_key 重新用 ready 发布（模拟修复后重新 parse）
        store
            .publish_with_status(
                cas_key,
                content_hash,
                "rust",
                &input,
                "0.1.0",
                "0.2.0",
                "v1",
                "v1",
                "v1",
                "ready",
            )
            .unwrap();
        let final_lookup = store.lookup(cas_key).unwrap();
        assert!(
            final_lookup.is_some(),
            "重新用 ready 发布后，lookup() 应命中"
        );
        assert_eq!(final_lookup.unwrap().state, "ready");
    }

    #[test]
    fn test_file_generation_stale_reseen_race_prevented() {
        let store = make_store();
        // 场景 1: 先接收到 (epoch 2, seq 5) 成为 latest_seen
        let seen_newer = store
            .file_generation_seen(1, "src/lib.rs", "session_1", 2, 5)
            .unwrap();
        assert!(seen_newer, "newer generation 应该被接受");

        // 场景 2: 延迟到达的旧请求 (epoch 1, seq 3)，虽然 2:5 未 committed，但也决不允许覆写 2:5
        let seen_older = store
            .file_generation_seen(1, "src/lib.rs", "session_1", 1, 3)
            .unwrap();
        assert!(
            !seen_older,
            "stale older generation 应该被拒绝，不能覆写 2:5"
        );

        // 场景 3: 同 generation (epoch 2, seq 5) 再次重试，应该被允许
        let seen_retry = store
            .file_generation_seen(1, "src/lib.rs", "session_1", 2, 5)
            .unwrap();
        assert!(seen_retry, "同代际重试应该允许");
    }

    // ============================================
    // graph.db blob 层模式（tasks.md 12.3 / Req 4.11）
    // ============================================

    /// graph.db 模式：独立 schema 期望逐名核对 graph（12 K + 11 H +
    /// file_instance_map + graph_fts_state + FTS5 虚表与影子表）与 CAS 七表共库。
    /// SQLite 内部表与 FTS5 影子表分别归类，不混入业务表集合；严格相等检出
    /// 漏必需表、同数替换与意外业务表。
    #[test]
    fn graph_backed_creates_cas_and_graph_tables() {
        use std::collections::BTreeSet;

        let store = CasStore::open_graph_backed_in_memory().unwrap();
        let conn = store.conn.lock().unwrap();

        // 独立期望清单（源自 graph_store/schema.rs 各层 DDL 与 CAS_SCHEMA_DDL_GRAPH，
        // 不读取运行期被测常量）。32 张逻辑表 + 1 张 FTS5 虚表 + 4 张影子表 = 37。
        const K_TABLES: &[&str] = &[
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
        const H_TABLES: &[&str] = &[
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
        const BRIDGE_AND_FTS_STATE: &[&str] = &["file_instance_map", "graph_fts_state"];
        const CAS_TABLES: &[&str] = &[
            "cas_file_cache",
            "cas_symbol_contents",
            "cas_symbols",
            "cas_raw_calls",
            "cas_imports",
            "cas_pending_refs",
            "file_generations",
        ];
        const FTS_VIRTUAL: &str = "blob_symbols_fts";
        const FTS_SHADOW: &[&str] = &[
            "blob_symbols_fts_config",
            "blob_symbols_fts_data",
            "blob_symbols_fts_docsize",
            "blob_symbols_fts_idx",
        ];
        const SQLITE_INTERNAL: &[&str] = &["sqlite_sequence"];

        let mut expected: BTreeSet<String> = BTreeSet::new();
        for group in [
            K_TABLES,
            H_TABLES,
            BRIDGE_AND_FTS_STATE,
            CAS_TABLES,
            FTS_SHADOW,
        ] {
            for name in group {
                assert!(expected.insert((*name).to_string()), "期望表重复: {name}");
            }
        }
        assert!(expected.insert(FTS_VIRTUAL.to_string()));
        assert_eq!(expected.len(), 37, "独立期望应为 37 张用户表");

        let rows: Vec<(String, String)> = conn
            .prepare(
                "SELECT name, COALESCE(sql, '') FROM sqlite_master
                 WHERE type='table' ORDER BY name",
            )
            .unwrap()
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
            .unwrap()
            .map(|r| r.unwrap())
            .collect();
        let actual_all: BTreeSet<String> = rows.iter().map(|(n, _)| n.clone()).collect();
        let internal: BTreeSet<String> = actual_all
            .iter()
            .filter(|n| n.starts_with("sqlite_"))
            .cloned()
            .collect();
        assert_eq!(
            internal,
            SQLITE_INTERNAL
                .iter()
                .map(|s| (*s).to_string())
                .collect::<BTreeSet<_>>(),
            "SQLite 内部表仅限 sqlite_sequence，不混入业务表计数"
        );
        let actual: BTreeSet<String> = actual_all.difference(&internal).cloned().collect();

        // 按表名严格相等：漏必需表、同数替换、意外业务表均失败（非下限、非全局排除 FTS）。
        assert_eq!(
            actual, expected,
            "graph.db 用户表集合必须与独立 schema 期望逐名一致"
        );

        // 按职责分层核对：FTS5 虚表、影子表与逻辑表分别定界。
        let virtual_tables: BTreeSet<String> = rows
            .iter()
            .filter(|(_, sql)| sql.starts_with("CREATE VIRTUAL TABLE"))
            .map(|(n, _)| n.clone())
            .collect();
        assert_eq!(
            virtual_tables,
            BTreeSet::from([FTS_VIRTUAL.to_string()]),
            "FTS5 虚表应仅 blob_symbols_fts"
        );
        let shadow_prefix = format!("{FTS_VIRTUAL}_");
        let shadow: BTreeSet<String> = actual
            .iter()
            .filter(|n| n.starts_with(&shadow_prefix))
            .cloned()
            .collect();
        assert_eq!(
            shadow,
            FTS_SHADOW
                .iter()
                .map(|s| (*s).to_string())
                .collect::<BTreeSet<_>>(),
            "FTS5 影子表应仅为 4 张，不与业务表混计"
        );
        let non_shadow: BTreeSet<String> = actual.difference(&shadow).cloned().collect();
        let logical: BTreeSet<String> = non_shadow
            .difference(&virtual_tables)
            .cloned()
            .collect();
        assert_eq!(
            logical.len(),
            32,
            "逻辑表应为 12 K + 11 H + 2 桥接/状态 + 7 CAS = 32（不含 FTS 虚表与影子表）"
        );

        // 变异自检（MASKING 判据）：同一严格相等判据必须拒收三类缺陷。
        let rejects = |candidate: &BTreeSet<String>| candidate != &actual;
        let missing_one: BTreeSet<String> = expected
            .iter()
            .filter(|n| *n != "cas_symbols")
            .cloned()
            .collect();
        let same_count_swap: BTreeSet<String> = expected
            .iter()
            .filter(|n| *n != "file_instance_map")
            .cloned()
            .chain(["unexpected_business_table".to_string()])
            .collect();
        let extra_business: BTreeSet<String> = expected
            .iter()
            .cloned()
            .chain(["unexpected_business_table".to_string()])
            .collect();
        assert!(
            rejects(&missing_one) && rejects(&same_count_swap) && rejects(&extra_business),
            "严格集合判据必须检出漏必需表、同数替换与意外业务表"
        );
    }

    /// graph.db 零外键单规则（Req 4.6）：graph 模式 CAS DDL 已剥离 FK 声明
    #[test]
    fn graph_backed_has_no_foreign_keys() {
        let store = CasStore::open_graph_backed_in_memory().unwrap();
        let conn = store.conn.lock().unwrap();
        crate::daemon::governance_store::graph_access::ensure_no_governance_foreign_keys(&conn)
            .expect("graph.db blob 层模式不得声明外键");
    }

    /// graph.db 模式：publish → lookup 往返（读写路径与 legacy 模式一致）
    #[test]
    fn graph_backed_publish_lookup_roundtrip() {
        let store = CasStore::open_graph_backed_in_memory().unwrap();
        let cas_key = "graph_roundtrip_key_1";
        let input = make_input();
        store
            .publish(
                cas_key,
                "graph_roundtrip_hash_1",
                "rust",
                &input,
                "0.1.0",
                "0.2.0",
                "v1",
                "v1",
                "v1",
            )
            .unwrap();
        let row = store.lookup(cas_key).unwrap();
        assert!(row.is_some(), "publish 后 lookup 必须命中");
        assert_eq!(row.unwrap().content_hash, "graph_roundtrip_hash_1");
        let conn = store.conn.lock().unwrap();
        let symbols: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM cas_symbols WHERE cas_key = ?1",
                params![cas_key],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(symbols, input.symbols.len() as i64);
        let calls: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM cas_raw_calls WHERE cas_key = ?1",
                params![cas_key],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(calls, input.raw_calls.len() as i64);
        let imports: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM cas_imports WHERE cas_key = ?1",
                params![cas_key],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(imports, input.imports.len() as i64);
    }

    /// graph.db 模式文件库：schema 落盘 + GC 文件锁路径可用
    #[test]
    fn graph_backed_file_db_roundtrip() {
        let tmp = std::env::temp_dir().join(format!(
            "callwarden_cas_graph_backed_{}.db",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&tmp);
        let path = tmp.to_string_lossy().to_string();
        {
            let store = CasStore::open_graph_backed(&path).unwrap();
            store
                .publish(
                    "k_file_1",
                    "hash_file_1",
                    "python",
                    &make_input(),
                    "0.1.0",
                    "0.2.0",
                    "v1",
                    "v1",
                    "v1",
                )
                .unwrap();
            assert_eq!(store.db_path().unwrap(), path);
        }
        // 重新打开：数据仍在（schema 幂等重建）
        let store2 = CasStore::open_graph_backed(&path).unwrap();
        assert!(store2.lookup("k_file_1").unwrap().is_some());
        let _ = std::fs::remove_file(&path);
    }
}
