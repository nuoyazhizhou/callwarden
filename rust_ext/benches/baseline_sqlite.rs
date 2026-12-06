//! 调优 SQLite 基线 + 内存 CSR 候选（tasks.md 23.3 / Requirements 14.1、14.4）
//!
//! design §7.2：基线是**调优后**的 SQLite —— §5.6 schema、必要索引、`WITHOUT ROWID`、
//! `mmap_size`、`page_size` 对比 4 KB 与 16 KB，以及内存 CSR 图服务 W2–W4 的组合。
//! Requirement 14.1：治理库固定 SQLite，**不纳入引擎评估**。
//!
//! 本模块提供三件事：
//!
//! 1. [`build_tuned_db`]：在 §5.6 schema（`ensure_graph_schema`，含 `WITHOUT ROWID`）上
//!    灌入固定合成语料，按目标 `page_size`（4 KB / 16 KB）重建库、创建必要索引，并开启
//!    `mmap_size` / `cache_size` / `temp_store` / WAL；
//! 2. [`run_tuned_suite`]：用**带同样调优 pragma 的连接**跑 W1–W8（tuned 基线的读路径
//!    必须自带 pragma，否则「调优」只写在库文件上，测量不到）；
//! 3. [`CsrGraph`] + [`run_csr_report`]：把 `blob_symbols` / `resolved_edges` 装进
//!    内存 CSR（`forward_offsets` / `backward_offsets`，与 daemon `graph.rs` 的
//!    `CallGraph` 同布局），服务 W2–W4。
//!
//! ## 为什么 CSR 在评估模块内自建
//!
//! `rust_ext/src/graph.rs` 是 `mod graph;`（**私有模块**），其 `CallGraph` /
//! `build_csr_public` 不对外可见。为了评估去扩大生产 crate 的公开 API 不在本步骤范围，
//! 因此这里实现同布局的只读 CSR，并在证据文档中披露该差异；布局一致性由单元测试
//! （CSR 结果 == SQL 递归 CTE 结果）钉住。
//!
//! ## 写入边界
//!
//! 所有库都建在调用方传入的 **基准数据根**（`data_class=test`）下，默认
//! `<bench>/stage5/`；本模块不接收生产路径，也不写生产数据根。

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use rusqlite::{params, Connection, OpenFlags};

use super::corpus::BenchmarkDataRoot;
use super::report::{BenchmarkReport, Corpus};
use super::workload::{run_workload, HarnessConfig, Workload, WorkloadId, WorkloadResult};
use super::workloads::{seed_graph_db, BenchSeed, SeedStats, CHAIN_DEPTHS, TEXT_NEEDLE};

/// 4 KB 页（SQLite 默认）
pub const PAGE_SIZE_SMALL: u32 = 4 * 1024;
/// 16 KB 页（design §7.2 的对比档）
pub const PAGE_SIZE_LARGE: u32 = 16 * 1024;
/// `mmap_size`（256 MiB；Requirement 14.4）
pub const MMAP_SIZE_BYTES: i64 = 256 * 1024 * 1024;
/// `cache_size`（负数表示 KiB；64 MiB）
pub const CACHE_SIZE_KIB: i64 = 64 * 1024;
/// 治理库引擎（固定，不参与评估）
pub const GOVERNANCE_ENGINE: &str = "sqlite-governance-fixed";
/// 纳入评估的存储组合（引擎标识）
pub const EVALUATED_STORES: [&str; 3] = [
    "sqlite-tuned-p4096",
    "sqlite-tuned-p16384",
    "sqlite-tuned-csr",
];

/// 必要索引（Requirement 14.4）：点查、一跳、递归闭包各自的可命中索引。
///
/// 阶段 0 基线刻意不带额外索引（当时作为「基线事实」披露），调优基线补上，
/// 否则比较的是「缺索引的 SQLite」而不是「调优后的 SQLite」。
pub const REQUIRED_INDEXES: [(&str, &str); 5] = [
    (
        "idx_blob_symbols_name",
        "CREATE INDEX IF NOT EXISTS idx_blob_symbols_name ON blob_symbols(name)",
    ),
    (
        "idx_blob_symbols_qname",
        "CREATE INDEX IF NOT EXISTS idx_blob_symbols_qname ON blob_symbols(local_qualified_name)",
    ),
    (
        "idx_blob_symbols_hash",
        "CREATE INDEX IF NOT EXISTS idx_blob_symbols_hash ON blob_symbols(symbol_hash)",
    ),
    (
        "idx_resolved_edges_caller",
        "CREATE INDEX IF NOT EXISTS idx_resolved_edges_caller
           ON resolved_edges(caller_parse_id, caller_local_id)",
    ),
    (
        "idx_resolved_edges_callee",
        "CREATE INDEX IF NOT EXISTS idx_resolved_edges_callee
           ON resolved_edges(callee_parse_id, callee_local_id)",
    ),
];

// ============================================
// 调优库构建
// ============================================

/// 调优库的构建结果（页面/索引/尺寸，供证据文档核对）
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TunedDb {
    /// 库路径
    pub path: PathBuf,
    /// 实际页面大小
    pub page_size: u32,
    /// 主库字节数（已 checkpoint）
    pub file_bytes: u64,
    /// 实际存在的必要索引
    pub indexes: Vec<String>,
    /// 语料统计
    pub stats: SeedStats,
}

impl TunedDb {
    /// 报告里的引擎标识（按页面大小区分）
    pub fn engine(&self) -> String {
        format!("sqlite-tuned-p{}", self.page_size)
    }
}

/// 在 `path` 上建「调优 SQLite」：§5.6 schema + 目标 page_size + 必要索引 + 调优 pragma。
pub fn build_tuned_db(path: &Path, seed: &BenchSeed, page_size: u32) -> Result<TunedDb, String> {
    if page_size != PAGE_SIZE_SMALL && page_size != PAGE_SIZE_LARGE {
        return Err(format!(
            "page_size 只评估 {PAGE_SIZE_SMALL} 与 {PAGE_SIZE_LARGE}，收到 {page_size}"
        ));
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|err| format!("创建调优库目录 {}: {err}", parent.display()))?;
    }
    // 1. §5.6 schema + 固定语料（复用阶段 0 的同一个 seed，保证可比）
    let stats = seed_graph_db(path, seed)?;

    // 2. page_size 只能在非 WAL 状态、VACUUM 前设置：
    //    WAL 库不接受 page_size 变更（pragma 会被静默忽略），故先退出 WAL。
    let conn = Connection::open(path).map_err(|err| format!("打开 {}: {err}", path.display()))?;
    conn.execute_batch("PRAGMA journal_mode=DELETE;")
        .map_err(|err| format!("退出 WAL 以变更页大小: {err}"))?;
    conn.pragma_update(None, "page_size", page_size as i64)
        .map_err(|err| format!("设置 page_size: {err}"))?;
    conn.execute_batch("VACUUM")
        .map_err(|err| format!("VACUUM 重写页大小: {err}"))?;
    apply_write_tuning(&conn)?;
    create_required_indexes(&conn)?;
    conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")
        .map_err(|err| format!("checkpoint: {err}"))?;

    let actual_page_size: i64 = conn
        .query_row("PRAGMA page_size", [], |row| row.get(0))
        .map_err(|err| format!("读取 page_size: {err}"))?;
    if actual_page_size as u32 != page_size {
        return Err(format!(
            "page_size 未生效：期望 {page_size}，实际 {actual_page_size}"
        ));
    }
    let mut stmt = conn
        .prepare("SELECT name FROM sqlite_master WHERE type = 'index' AND name NOT LIKE 'sqlite_%'")
        .map_err(|err| format!("列出索引: {err}"))?;
    let indexes: Vec<String> = stmt
        .query_map([], |row| row.get::<_, String>(0))
        .map_err(|err| format!("查询索引: {err}"))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|err| format!("读取索引行: {err}"))?;
    drop(stmt);
    for (name, _) in REQUIRED_INDEXES {
        if !indexes.iter().any(|actual| actual == name) {
            return Err(format!("必要索引缺失: {name}"));
        }
    }
    drop(conn);

    let file_bytes = std::fs::metadata(path)
        .map(|meta| meta.len())
        .map_err(|err| format!("读取库大小: {err}"))?;

    Ok(TunedDb {
        path: path.to_path_buf(),
        page_size,
        file_bytes,
        indexes,
        stats,
    })
}

/// 写连接调优：WAL + NORMAL + mmap + cache + temp_store（design §7.2）
fn apply_write_tuning(conn: &Connection) -> Result<(), String> {
    conn.pragma_update(None, "journal_mode", "WAL")
        .map_err(|err| format!("journal_mode=WAL: {err}"))?;
    conn.pragma_update(None, "synchronous", "NORMAL")
        .map_err(|err| format!("synchronous=NORMAL: {err}"))?;
    conn.pragma_update(None, "mmap_size", MMAP_SIZE_BYTES)
        .map_err(|err| format!("mmap_size: {err}"))?;
    conn.pragma_update(None, "cache_size", -CACHE_SIZE_KIB)
        .map_err(|err| format!("cache_size: {err}"))?;
    conn.pragma_update(None, "temp_store", "MEMORY")
        .map_err(|err| format!("temp_store=MEMORY: {err}"))?;
    Ok(())
}

/// 只读连接调优（mmap / cache / temp_store 都是连接级参数，必须逐连接设置）
fn apply_read_tuning(conn: &Connection) -> Result<(), String> {
    conn.pragma_update(None, "mmap_size", MMAP_SIZE_BYTES)
        .map_err(|err| format!("mmap_size: {err}"))?;
    conn.pragma_update(None, "cache_size", -CACHE_SIZE_KIB)
        .map_err(|err| format!("cache_size: {err}"))?;
    conn.pragma_update(None, "temp_store", "MEMORY")
        .map_err(|err| format!("temp_store=MEMORY: {err}"))?;
    conn.pragma_update(None, "query_only", true)
        .map_err(|err| format!("query_only: {err}"))?;
    Ok(())
}

/// 创建必要索引
pub fn create_required_indexes(conn: &Connection) -> Result<(), String> {
    for (_, ddl) in REQUIRED_INDEXES {
        conn.execute_batch(ddl)
            .map_err(|err| format!("创建索引失败（{ddl}）: {err}"))?;
    }
    Ok(())
}

// ============================================
// 调优基线负载
// ============================================

/// 调优基线的读查询（与 `workloads.rs` 同口径 SQL）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TunedQuery {
    SymbolPoint,
    OneHop,
    Chain(u32),
    Impact,
    TextSearch,
    Stats,
}

/// 调优基线只读负载：每条连接都注入 `mmap_size` / `cache_size` / `temp_store`
struct TunedReadWorkload {
    id: WorkloadId,
    label: String,
    db_path: PathBuf,
    query: TunedQuery,
    anchor_hash: String,
    anchor_name: String,
    anchor_qualified: String,
    anchor_parse_id: i64,
    anchor_local_id: i64,
    scanned_bytes: u64,
    conn: Option<Connection>,
}

impl TunedReadWorkload {
    fn connection(&mut self) -> Result<&Connection, String> {
        if self.conn.is_none() {
            let conn = Connection::open_with_flags(
                &self.db_path,
                OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
            )
            .map_err(|err| format!("只读打开 {}: {err}", self.db_path.display()))?;
            apply_read_tuning(&conn)?;
            self.conn = Some(conn);
        }
        match self.conn.as_ref() {
            Some(conn) => Ok(conn),
            None => Err("调优只读连接初始化失败".to_string()),
        }
    }

    fn count(&mut self, sql: &str, params: &[&dyn rusqlite::ToSql]) -> Result<u64, String> {
        let conn = self.connection()?;
        let mut stmt = conn
            .prepare_cached(sql)
            .map_err(|err| format!("prepare 失败: {err}"))?;
        let value: i64 = stmt
            .query_row(params, |row| row.get(0))
            .map_err(|err| format!("查询失败: {err}"))?;
        Ok(value.max(0) as u64)
    }
}

impl Workload for TunedReadWorkload {
    fn id(&self) -> WorkloadId {
        self.id
    }

    fn label(&self) -> String {
        self.label.clone()
    }

    fn run_once(&mut self) -> Result<Option<u64>, String> {
        match self.query {
            TunedQuery::SymbolPoint => {
                let name = self.anchor_name.clone();
                let by_name = self.count(
                    "SELECT COUNT(*) FROM blob_symbols WHERE name = ?1",
                    params![name],
                )?;
                let qualified = self.anchor_qualified.clone();
                let by_qualified = self.count(
                    "SELECT COUNT(*) FROM blob_symbols WHERE local_qualified_name = ?1",
                    params![qualified],
                )?;
                Ok(Some(by_name + by_qualified))
            }
            TunedQuery::OneHop => {
                let parse_id = self.anchor_parse_id;
                let local_id = self.anchor_local_id;
                let callees = self.count(
                    "SELECT COUNT(*) FROM resolved_edges
                     WHERE caller_parse_id = ?1 AND caller_local_id = ?2",
                    params![parse_id, local_id],
                )?;
                let hash = self.anchor_hash.clone();
                let callers = self.count(
                    "SELECT COUNT(*) FROM resolved_edges WHERE callee_symbol_hash = ?1",
                    params![hash],
                )?;
                Ok(Some(callees + callers))
            }
            TunedQuery::Chain(depth) => {
                let hash = self.anchor_hash.clone();
                self.count(
                    "WITH RECURSIVE chain(parse_id, local_id, depth) AS (
                         SELECT parse_id, local_id, 0 FROM blob_symbols WHERE symbol_hash = ?1
                         UNION
                         SELECT e.callee_parse_id, e.callee_local_id, chain.depth + 1
                           FROM chain
                           JOIN resolved_edges e
                             ON e.caller_parse_id = chain.parse_id
                            AND e.caller_local_id = chain.local_id
                          WHERE chain.depth < ?2 AND e.callee_parse_id IS NOT NULL
                     )
                     SELECT COUNT(*) FROM chain",
                    params![hash, i64::from(depth)],
                )
                .map(Some)
            }
            TunedQuery::Impact => {
                let hash = self.anchor_hash.clone();
                self.count(
                    "WITH RECURSIVE impact(parse_id, local_id) AS (
                         SELECT parse_id, local_id FROM blob_symbols WHERE symbol_hash = ?1
                         UNION
                         SELECT e.caller_parse_id, e.caller_local_id
                           FROM impact
                           JOIN resolved_edges e
                             ON e.callee_parse_id = impact.parse_id
                            AND e.callee_local_id = impact.local_id
                     )
                     SELECT COUNT(*) FROM impact",
                    params![hash],
                )
                .map(Some)
            }
            TunedQuery::TextSearch => {
                let pattern = format!("%{TEXT_NEEDLE}%");
                let hits = self.count(
                    "SELECT COUNT(*) FROM blob_symbols
                     WHERE name LIKE ?1 OR local_qualified_name LIKE ?1 OR signature LIKE ?1",
                    params![pattern],
                )?;
                Ok(Some(self.scanned_bytes.max(hits)))
            }
            TunedQuery::Stats => {
                let kinds = self.count(
                    "SELECT COUNT(*) FROM (SELECT kind FROM blob_symbols GROUP BY kind)",
                    params![],
                )?;
                let depths = self.count(
                    "SELECT COUNT(*) FROM (SELECT depth FROM blob_symbols GROUP BY depth)",
                    params![],
                )?;
                let top_paths = self.count(
                    "SELECT COUNT(*) FROM (
                         SELECT parse_id FROM blob_symbols
                          GROUP BY parse_id ORDER BY COUNT(*) DESC LIMIT 10)",
                    params![],
                )?;
                Ok(Some(kinds + depths + top_paths))
            }
        }
    }

    fn reset_cold(&mut self) {
        self.conn = None;
    }
}

/// W7 增量刷新（调优库上的同一事务语义）
struct TunedRefreshWorkload {
    id: WorkloadId,
    label: String,
    db_path: PathBuf,
    target_parse_id: i64,
    target_path_id: i64,
    symbols_per_path: u64,
    generation: u64,
    conn: Option<Connection>,
}

impl TunedRefreshWorkload {
    fn connection(&mut self) -> Result<&Connection, String> {
        if self.conn.is_none() {
            let conn = Connection::open(&self.db_path)
                .map_err(|err| format!("读写打开 {}: {err}", self.db_path.display()))?;
            apply_write_tuning(&conn)?;
            self.conn = Some(conn);
        }
        match self.conn.as_ref() {
            Some(conn) => Ok(conn),
            None => Err("调优读写连接初始化失败".to_string()),
        }
    }
}

impl Workload for TunedRefreshWorkload {
    fn id(&self) -> WorkloadId {
        self.id
    }

    fn label(&self) -> String {
        self.label.clone()
    }

    fn run_once(&mut self) -> Result<Option<u64>, String> {
        self.generation += 1;
        let generation = self.generation;
        let parse_id = self.target_parse_id;
        let path_id = self.target_path_id;
        let symbols_per_path = self.symbols_per_path;
        let conn = self.connection()?;
        conn.execute_batch("BEGIN IMMEDIATE")
            .map_err(|err| format!("开启事务失败: {err}"))?;
        let outcome = (|| -> Result<u64, String> {
            let removed = conn
                .execute(
                    "DELETE FROM blob_symbols WHERE parse_id = ?1",
                    params![parse_id],
                )
                .map_err(|err| format!("删除旧符号失败: {err}"))?;
            let mut inserted = 0usize;
            for local_id in 0..symbols_per_path {
                let name = format!("refreshed_{generation}_{local_id}");
                inserted += conn
                    .execute(
                        "INSERT INTO blob_symbols (
                            parse_id, local_id, symbol_hash, name, local_qualified_name,
                            lexical_parent_local_id, kind, visibility,
                            start_line, end_line, start_col, end_col, signature, depth)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'function', 'public', ?7, ?8, 0, 8, ?9, ?10)",
                        params![
                            parse_id,
                            local_id as i64,
                            format!("hash-refresh-{generation}-{local_id}"),
                            name,
                            format!("crate0.module_0.{name}"),
                            if local_id == 0 {
                                None::<i64>
                            } else {
                                Some(local_id as i64 - 1)
                            },
                            local_id as i64 + 1,
                            local_id as i64 + 9,
                            format!("fn {name}(x: u64) -> u64"),
                            (local_id % 4) as i64,
                        ],
                    )
                    .map_err(|err| format!("重写符号失败: {err}"))?;
            }
            let overlay = conn
                .execute(
                    "INSERT OR REPLACE INTO overlay_entries
                        (workspace_id, path_id, blob_id, observed_mtime_ns, observed_size)
                     VALUES (1, ?1, ?2, ?3, 4096)",
                    params![path_id, path_id, generation as i64],
                )
                .map_err(|err| format!("写 overlay_entries 失败: {err}"))?;
            Ok((removed + inserted + overlay) as u64)
        })();
        match outcome {
            Ok(touched) => {
                conn.execute_batch("COMMIT")
                    .map_err(|err| format!("提交事务失败: {err}"))?;
                Ok(Some(touched))
            }
            Err(err) => {
                let _ = conn.execute_batch("ROLLBACK");
                Err(err)
            }
        }
    }

    fn reset_cold(&mut self) {
        self.conn = None;
    }
}

/// W6 批量导入（调优路径 = schema + 语料 + 索引 + checkpoint）
struct TunedImportWorkload {
    id: WorkloadId,
    label: String,
    sandbox: PathBuf,
    seed: BenchSeed,
    page_size: u32,
    sequence: u64,
}

impl Workload for TunedImportWorkload {
    fn id(&self) -> WorkloadId {
        self.id
    }

    fn label(&self) -> String {
        self.label.clone()
    }

    fn run_once(&mut self) -> Result<Option<u64>, String> {
        self.sequence += 1;
        let path = self.sandbox.join(format!("import-{}.db", self.sequence));
        let tuned = build_tuned_db(&path, &self.seed, self.page_size)?;
        let _ = std::fs::remove_file(&path);
        // work_units = 落盘字节数 × 页大小档位（写放大），保持与阶段 0 同量纲
        Ok(Some(tuned.file_bytes.max(tuned.stats.symbols)))
    }

    fn reset_cold(&mut self) {}
}

/// 调优基线负载集合
enum TunedWorkload {
    Read(TunedReadWorkload),
    Refresh(TunedRefreshWorkload),
    Import(TunedImportWorkload),
}

impl Workload for TunedWorkload {
    fn id(&self) -> WorkloadId {
        match self {
            Self::Read(inner) => inner.id(),
            Self::Refresh(inner) => inner.id(),
            Self::Import(inner) => inner.id(),
        }
    }

    fn label(&self) -> String {
        match self {
            Self::Read(inner) => inner.label(),
            Self::Refresh(inner) => inner.label(),
            Self::Import(inner) => inner.label(),
        }
    }

    fn run_once(&mut self) -> Result<Option<u64>, String> {
        match self {
            Self::Read(inner) => inner.run_once(),
            Self::Refresh(inner) => inner.run_once(),
            Self::Import(inner) => inner.run_once(),
        }
    }

    fn reset_cold(&mut self) {
        match self {
            Self::Read(inner) => inner.reset_cold(),
            Self::Refresh(inner) => inner.reset_cold(),
            Self::Import(inner) => inner.reset_cold(),
        }
    }
}

/// 单个只读负载的 p95（W9 并发测量复用；连接带全部调优 pragma）。
///
/// 只支持只读负载（W1–W5、W8）；写负载没有「并发读退化」语义，返回错误。
pub fn measure_read_p95(
    db_path: &Path,
    seed: &BenchSeed,
    id: WorkloadId,
    timed_iterations: u32,
) -> Result<u64, String> {
    let query = read_query_for(id)?;
    let anchor = anchor_of(seed);
    let mut workload = TunedReadWorkload {
        id,
        label: format!("W9 读负载 {}", id.as_str()),
        db_path: db_path.to_path_buf(),
        query,
        anchor_hash: anchor.hash,
        anchor_name: anchor.name,
        anchor_qualified: anchor.qualified,
        anchor_parse_id: anchor.parse_id,
        anchor_local_id: anchor.local_id,
        scanned_bytes: 0,
        conn: None,
    };
    let config = HarnessConfig {
        warmup_iterations: 1,
        timed_iterations: timed_iterations.max(2),
        cold_iterations: 1,
    };
    let result = run_workload(&mut workload, &config).map_err(|err| err.to_string())?;
    Ok(result.hot.p95_ns)
}

/// 只读负载编号 → 调优查询
fn read_query_for(id: WorkloadId) -> Result<TunedQuery, String> {
    match id {
        WorkloadId::W1 => Ok(TunedQuery::SymbolPoint),
        WorkloadId::W2 => Ok(TunedQuery::OneHop),
        WorkloadId::W3 => Ok(TunedQuery::Chain(CHAIN_DEPTHS[2])),
        WorkloadId::W4 => Ok(TunedQuery::Impact),
        WorkloadId::W5 => Ok(TunedQuery::TextSearch),
        WorkloadId::W8 => Ok(TunedQuery::Stats),
        other => Err(format!(
            "{} 不是只读负载，不能用于 W9 并发读测量",
            other.as_str()
        )),
    }
}

/// 语料锚点（与阶段 0 `workloads.rs` 相同取法：总符号数中段）
pub struct Anchor {
    /// 锚点符号 hash
    pub hash: String,
    /// 锚点符号名
    pub name: String,
    /// 锚点限定名
    pub qualified: String,
    /// 锚点所在解析 id
    pub parse_id: i64,
    /// 锚点局部序号
    pub local_id: i64,
}

/// 计算语料锚点
pub fn anchor_of(seed: &BenchSeed) -> Anchor {
    let total = seed.total_symbols();
    let anchor = total / 2;
    let path_idx = anchor / seed.symbols_per_path;
    Anchor {
        hash: format!("hash-{anchor}"),
        name: format!("symbol_{anchor}"),
        qualified: format!(
            "crate{}.module_{}.symbol_{anchor}",
            path_idx / seed.paths_per_repo,
            path_idx % seed.paths_per_repo
        ),
        parse_id: path_idx as i64 + 1,
        local_id: (anchor % seed.symbols_per_path) as i64,
    }
}

fn build_tuned_suite(
    db_path: &Path,
    sandbox: &Path,
    seed: &BenchSeed,
    stats: SeedStats,
    page_size: u32,
) -> Vec<TunedWorkload> {
    let anchor = anchor_of(seed);
    let read = |id: WorkloadId, label: &str, query: TunedQuery| {
        TunedWorkload::Read(TunedReadWorkload {
            id,
            label: label.to_string(),
            db_path: db_path.to_path_buf(),
            query,
            anchor_hash: anchor.hash.clone(),
            anchor_name: anchor.name.clone(),
            anchor_qualified: anchor.qualified.clone(),
            anchor_parse_id: anchor.parse_id,
            anchor_local_id: anchor.local_id,
            scanned_bytes: stats.scanned_bytes,
            conn: None,
        })
    };
    vec![
        read(
            WorkloadId::W1,
            "符号点查（按名称 / 限定名）",
            TunedQuery::SymbolPoint,
        ),
        read(WorkloadId::W2, "一跳调用者 / 被调者", TunedQuery::OneHop),
        read(
            WorkloadId::W3,
            &format!("深度 k 调用链（k={}）", CHAIN_DEPTHS[2]),
            TunedQuery::Chain(CHAIN_DEPTHS[2]),
        ),
        read(WorkloadId::W4, "影响半径（反向闭包）", TunedQuery::Impact),
        read(
            WorkloadId::W5,
            "带符号上下文的文本搜索",
            TunedQuery::TextSearch,
        ),
        TunedWorkload::Import(TunedImportWorkload {
            id: WorkloadId::W6,
            label: format!(
                "批量导入一个 repo（{} 符号，含索引）",
                seed.paths_per_repo * seed.symbols_per_path
            ),
            sandbox: sandbox.to_path_buf(),
            seed: *seed,
            page_size,
            sequence: 0,
        }),
        TunedWorkload::Refresh(TunedRefreshWorkload {
            id: WorkloadId::W7,
            label: "增量刷新（单文件修改）".to_string(),
            db_path: db_path.to_path_buf(),
            target_parse_id: anchor.parse_id,
            target_path_id: anchor.parse_id,
            symbols_per_path: seed.symbols_per_path,
            generation: 0,
            conn: None,
        }),
        read(WorkloadId::W8, "统计与聚合", TunedQuery::Stats),
    ]
}

/// 调优基线的一次完整测量
#[derive(Debug, Clone)]
pub struct TunedSuite {
    /// 报告（engine = `sqlite-tuned-p<page>`）
    pub report: BenchmarkReport,
    /// 调优库元数据
    pub db: TunedDb,
}

/// 在已有调优库上跑 W1–W8。
fn run_tuned_workloads(
    db: &TunedDb,
    sandbox: &Path,
    seed: &BenchSeed,
    config: &HarnessConfig,
) -> Result<BenchmarkReport, String> {
    let mut workloads = build_tuned_suite(&db.path, sandbox, seed, db.stats, db.page_size);
    let mut results: Vec<WorkloadResult> = Vec::with_capacity(workloads.len());
    for workload in workloads.iter_mut() {
        results.push(run_workload(workload, config).map_err(|err| format!("{err}"))?);
    }
    Ok(BenchmarkReport::new(
        db.engine(),
        stage5_corpus(seed),
        *config,
        results,
    ))
}

/// 在 `data_root` 下建调优库并跑 W1–W8。
pub fn run_tuned_suite(
    data_root: &BenchmarkDataRoot,
    seed: &BenchSeed,
    config: &HarnessConfig,
    page_size: u32,
) -> Result<TunedSuite, String> {
    config
        .validate()
        .map_err(|err| format!("测量配置非法: {err}"))?;
    let stage5_dir = stage5_dir(data_root)?;
    let db_path = stage5_dir.join(format!("graph-p{page_size}.db"));
    let db = build_tuned_db(&db_path, seed, page_size)?;
    let report = run_tuned_workloads(&db, &stage5_dir, seed, config)?;
    Ok(TunedSuite { report, db })
}

/// `<bench>/stage5`，并在缺失时创建
fn stage5_dir(data_root: &BenchmarkDataRoot) -> Result<PathBuf, String> {
    let dir = data_root.path().join("stage5");
    std::fs::create_dir_all(&dir)
        .map_err(|err| format!("创建 stage5 目录 {}: {err}", dir.display()))?;
    Ok(dir)
}

/// 阶段 5 使用的语料标识（与阶段 0 基线一致，便于直接对比）
pub fn stage5_corpus(seed: &BenchSeed) -> Corpus {
    Corpus {
        label: "synthetic-fixture".to_string(),
        commit: "bench-synthetic-v1".to_string(),
        repos: (0..seed.repos).map(|index| format!("repo{index}")).collect(),
    }
}

/// 4 KB 与 16 KB 页对比结果
#[derive(Debug, Clone)]
pub struct PageSizeComparison {
    /// 4 KB
    pub small: TunedSuite,
    /// 16 KB
    pub large: TunedSuite,
}

/// 依次跑 4 KB 与 16 KB 两档页面大小。
pub fn compare_page_sizes(
    data_root: &BenchmarkDataRoot,
    seed: &BenchSeed,
    config: &HarnessConfig,
) -> Result<PageSizeComparison, String> {
    let small = run_tuned_suite(data_root, seed, config, PAGE_SIZE_SMALL)?;
    let large = run_tuned_suite(data_root, seed, config, PAGE_SIZE_LARGE)?;
    Ok(PageSizeComparison { small, large })
}

// ============================================
// 内存 CSR 图（W2–W4）
// ============================================

/// 只读内存 CSR 图：与 daemon `GraphCallGraph` 同布局的 forward/backward 邻接。
pub struct CsrGraph {
    /// 节点数
    nodes: usize,
    /// 节点 id → 出边区间 `forward_offsets[id]..forward_offsets[id + 1]`
    forward_offsets: Vec<u32>,
    /// 出边目标（按 caller 排序）
    forward_targets: Vec<u32>,
    /// 节点 id → 入边区间
    backward_offsets: Vec<u32>,
    /// 入边来源（按 callee 排序）
    backward_sources: Vec<u32>,
    /// `symbol_hash` → 节点 id
    id_by_hash: HashMap<String, u32>,
}

impl CsrGraph {
    /// 从调优库装载符号与解析边，构建 CSR。
    pub fn load(path: &Path) -> Result<Self, String> {
        let conn = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .map_err(|err| format!("打开 {}: {err}", path.display()))?;

        let mut id_by_key: HashMap<(i64, i64), u32> = HashMap::new();
        let mut id_by_hash: HashMap<String, u32> = HashMap::new();
        let mut nodes: u32 = 0;
        {
            let mut stmt = conn
                .prepare("SELECT parse_id, local_id, symbol_hash FROM blob_symbols ORDER BY parse_id, local_id")
                .map_err(|err| format!("prepare blob_symbols: {err}"))?;
            let rows = stmt
                .query_map([], |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, i64>(1)?,
                        row.get::<_, String>(2)?,
                    ))
                })
                .map_err(|err| format!("查询 blob_symbols: {err}"))?;
            for row in rows {
                let (parse_id, local_id, hash) =
                    row.map_err(|err| format!("读取符号行: {err}"))?;
                id_by_key.insert((parse_id, local_id), nodes);
                id_by_hash.entry(hash).or_insert(nodes);
                nodes += 1;
            }
        }

        let mut edges: Vec<(u32, u32)> = Vec::new();
        {
            let mut stmt = conn
                .prepare(
                    "SELECT caller_parse_id, caller_local_id, callee_parse_id, callee_local_id
                       FROM resolved_edges
                      WHERE callee_parse_id IS NOT NULL AND callee_local_id IS NOT NULL",
                )
                .map_err(|err| format!("prepare resolved_edges: {err}"))?;
            let rows = stmt
                .query_map([], |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, i64>(1)?,
                        row.get::<_, i64>(2)?,
                        row.get::<_, i64>(3)?,
                    ))
                })
                .map_err(|err| format!("查询 resolved_edges: {err}"))?;
            for row in rows {
                let (caller_parse, caller_local, callee_parse, callee_local) =
                    row.map_err(|err| format!("读取边行: {err}"))?;
                let caller = id_by_key.get(&(caller_parse, caller_local)).ok_or_else(|| {
                    format!("边引用了不存在的 caller ({caller_parse}, {caller_local})")
                })?;
                let callee = id_by_key.get(&(callee_parse, callee_local)).ok_or_else(|| {
                    format!("边引用了不存在的 callee ({callee_parse}, {callee_local})")
                })?;
                edges.push((*caller, *callee));
            }
        }

        Ok(Self::from_edges(nodes, edges, id_by_hash))
    }

    /// 从边集构建 CSR（先按 caller 计数，再按 callee 统计反向）
    pub fn from_edges(
        nodes: u32,
        mut edges: Vec<(u32, u32)>,
        id_by_hash: HashMap<String, u32>,
    ) -> Self {
        edges.sort_unstable();
        let mut forward_offsets = vec![0u32; nodes as usize + 1];
        for (caller, _) in &edges {
            forward_offsets[*caller as usize + 1] += 1;
        }
        for index in 1..forward_offsets.len() {
            forward_offsets[index] += forward_offsets[index - 1];
        }
        let forward_targets: Vec<u32> = edges.iter().map(|(_, callee)| *callee).collect();

        let mut by_callee = edges.clone();
        by_callee.sort_unstable_by_key(|(_, callee)| *callee);
        let mut backward_offsets = vec![0u32; nodes as usize + 1];
        for (_, callee) in &by_callee {
            backward_offsets[*callee as usize + 1] += 1;
        }
        for index in 1..backward_offsets.len() {
            backward_offsets[index] += backward_offsets[index - 1];
        }
        let backward_sources: Vec<u32> = by_callee.iter().map(|(caller, _)| *caller).collect();

        Self {
            nodes: nodes as usize,
            forward_offsets,
            forward_targets,
            backward_offsets,
            backward_sources,
            id_by_hash,
        }
    }

    /// 节点数
    pub fn nodes(&self) -> usize {
        self.nodes
    }

    /// 边数
    pub fn edges(&self) -> usize {
        self.forward_targets.len()
    }

    /// 按 `symbol_hash` 定位节点
    pub fn id_of_hash(&self, hash: &str) -> Option<u32> {
        self.id_by_hash.get(hash).copied()
    }

    /// 一跳：出度 + 入度（W2）
    pub fn one_hop(&self, start: u32) -> u64 {
        self.out_degree(start) + self.in_degree(start)
    }

    fn out_degree(&self, id: u32) -> u64 {
        let begin = self.forward_offsets[id as usize] as usize;
        let end = self.forward_offsets[id as usize + 1] as usize;
        (end - begin) as u64
    }

    fn in_degree(&self, id: u32) -> u64 {
        let begin = self.backward_offsets[id as usize] as usize;
        let end = self.backward_offsets[id as usize + 1] as usize;
        (end - begin) as u64
    }

    /// 正向 k 深闭包（W3）：返回 **(节点, 深度) 行数**（含起点深度 0）
    ///
    /// 口径与 harness 的 SQL 递归 CTE 一致：`UNION` 去重的是 `(parse_id, local_id, depth)`
    /// 三元组，同一节点在不同深度仍各计一行。逐层去重即可得到同一计数。
    pub fn forward_closure(&self, start: u32, depth: u32) -> u64 {
        let mut level: Vec<u32> = vec![start];
        let mut reached: u64 = 1;
        for _ in 0..depth {
            let mut next: Vec<u32> = Vec::new();
            {
                let mut seen: HashSet<u32> = HashSet::new();
                for node in &level {
                    let begin = self.forward_offsets[*node as usize] as usize;
                    let end = self.forward_offsets[*node as usize + 1] as usize;
                    for target in &self.forward_targets[begin..end] {
                        if seen.insert(*target) {
                            next.push(*target);
                        }
                    }
                }
            }
            if next.is_empty() {
                break;
            }
            reached += next.len() as u64;
            level = next;
        }
        reached
    }

    /// 反向闭包（W4 影响半径）：返回可到达起点的节点数（含起点）
    pub fn reverse_closure(&self, start: u32) -> u64 {
        let mut visited = vec![false; self.nodes];
        let mut stack: Vec<u32> = vec![start];
        visited[start as usize] = true;
        let mut reached: u64 = 1;
        while let Some(node) = stack.pop() {
            let begin = self.backward_offsets[node as usize] as usize;
            let end = self.backward_offsets[node as usize + 1] as usize;
            for source in &self.backward_sources[begin..end] {
                if !visited[*source as usize] {
                    visited[*source as usize] = true;
                    reached += 1;
                    stack.push(*source);
                }
            }
        }
        reached
    }
}

/// CSR 候选负载（W2 / W3 / W4）：首次执行时装载，冷组重置后重新装载
struct CsrWorkload {
    id: WorkloadId,
    label: String,
    db_path: PathBuf,
    anchor_hash: String,
    query: TunedQuery,
    graph: Option<CsrGraph>,
}

impl CsrWorkload {
    fn graph(&mut self) -> Result<&CsrGraph, String> {
        if self.graph.is_none() {
            self.graph = Some(CsrGraph::load(&self.db_path)?);
        }
        match self.graph.as_ref() {
            Some(graph) => Ok(graph),
            None => Err("CSR 装载失败".to_string()),
        }
    }
}

impl Workload for CsrWorkload {
    fn id(&self) -> WorkloadId {
        self.id
    }

    fn label(&self) -> String {
        self.label.clone()
    }

    fn run_once(&mut self) -> Result<Option<u64>, String> {
        let hash = self.anchor_hash.clone();
        let query = self.query;
        let graph = self.graph()?;
        let start = graph
            .id_of_hash(&hash)
            .ok_or_else(|| format!("CSR 中找不到锚点 {hash}"))?;
        match query {
            TunedQuery::OneHop => Ok(Some(graph.one_hop(start))),
            TunedQuery::Chain(depth) => Ok(Some(graph.forward_closure(start, depth))),
            TunedQuery::Impact => Ok(Some(graph.reverse_closure(start))),
            other => Err(format!("CSR 候选不支持该查询: {other:?}")),
        }
    }

    fn reset_cold(&mut self) {
        // 「重启后首次」= 丢弃内存图，下一次执行重新从库装载
        self.graph = None;
    }
}

/// 「SQLite + 内存 CSR」候选（design §7.3）：图遍历走 CSR，其余沿用调优 SQLite。
///
/// 候选的 W2–W4 用内存 CSR 的实测结果替换，W1/W5–W8 保留调优 SQLite 结果——这才是
/// §7.3 表格里「SQLite + 内存 CSR」组合的真实形状；若只报 CSR 子集，决策门槛会因
/// 「候选缺少负载」而失败，掩盖其余负载的真实表现。
pub fn run_csr_report(
    data_root: &BenchmarkDataRoot,
    seed: &BenchSeed,
    config: &HarnessConfig,
) -> Result<BenchmarkReport, String> {
    config
        .validate()
        .map_err(|err| format!("测量配置非法: {err}"))?;
    let stage5 = stage5_dir(data_root)?;
    let db = build_tuned_db(
        &stage5.join(format!("graph-p{PAGE_SIZE_SMALL}.db")),
        seed,
        PAGE_SIZE_SMALL,
    )?;
    // CSR 图遍历必须在 W7（增量刷新会重写锚点所在文件的符号）之前测量
    let graph_results = run_csr_workloads(&db.path, seed, config)?;
    let tuned = run_tuned_workloads(&db, &stage5, seed, config)?;

    // 合并：CSR 结果替换同名负载，其余保留调优 SQLite 结果
    let mut results = tuned.workloads.clone();
    for replacement in graph_results {
        match results.iter_mut().find(|result| result.id == replacement.id) {
            Some(slot) => *slot = replacement,
            None => results.push(replacement),
        }
    }
    results.sort_by_key(|result| result.id);

    Ok(BenchmarkReport::new(
        "sqlite-tuned-csr",
        stage5_corpus(seed),
        *config,
        results,
    ))
}

/// 跑 W2–W4 的内存 CSR 负载
fn run_csr_workloads(
    db_path: &Path,
    seed: &BenchSeed,
    config: &HarnessConfig,
) -> Result<Vec<WorkloadResult>, String> {
    let anchor = anchor_of(seed);
    let mut workloads = vec![
        CsrWorkload {
            id: WorkloadId::W2,
            label: "内存 CSR：一跳调用者 / 被调者".to_string(),
            db_path: db_path.to_path_buf(),
            anchor_hash: anchor.hash.clone(),
            query: TunedQuery::OneHop,
            graph: None,
        },
        CsrWorkload {
            id: WorkloadId::W3,
            label: format!("内存 CSR：深度 k 调用链（k={}）", CHAIN_DEPTHS[2]),
            db_path: db_path.to_path_buf(),
            anchor_hash: anchor.hash.clone(),
            query: TunedQuery::Chain(CHAIN_DEPTHS[2]),
            graph: None,
        },
        CsrWorkload {
            id: WorkloadId::W4,
            label: "内存 CSR：影响半径（反向闭包）".to_string(),
            db_path: db_path.to_path_buf(),
            anchor_hash: anchor.hash,
            query: TunedQuery::Impact,
            graph: None,
        },
    ];
    let mut results: Vec<WorkloadResult> = Vec::with_capacity(workloads.len());
    for workload in workloads.iter_mut() {
        results.push(run_workload(workload, config).map_err(|err| format!("{err}"))?);
    }
    Ok(results)
}

/// 纳入评估的引擎集合（治理库不在其中，Requirement 14.1）
pub fn evaluated_engines() -> Vec<&'static str> {
    EVALUATED_STORES.to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::corpus::CorpusManifest;

    fn small_seed() -> BenchSeed {
        BenchSeed {
            repos: 2,
            paths_per_repo: 5,
            symbols_per_path: 4,
        }
    }

    fn quick_config() -> HarnessConfig {
        HarnessConfig {
            warmup_iterations: 1,
            timed_iterations: 2,
            cold_iterations: 1,
        }
    }

    fn bench_root() -> (tempfile::TempDir, BenchmarkDataRoot) {
        let dir = tempfile::tempdir().expect("临时目录");
        let root = BenchmarkDataRoot::open(dir.path().join("bench")).expect("基准根");
        (dir, root)
    }

    /// 调优库：页大小生效、索引齐全、WITHOUT ROWID、pragma 可读
    #[test]
    fn tuned_db_applies_page_size_indexes_and_pragmas() {
        let (_dir, root) = bench_root();
        let db_path = root.path().join("stage5").join("tuned.db");
        let tuned = build_tuned_db(&db_path, &small_seed(), PAGE_SIZE_LARGE).expect("建调优库");
        assert_eq!(tuned.page_size, PAGE_SIZE_LARGE);
        assert!(tuned.file_bytes > 0);
        for (name, _) in REQUIRED_INDEXES {
            assert!(
                tuned.indexes.iter().any(|actual| actual == name),
                "缺少索引 {name}: {:?}",
                tuned.indexes
            );
        }

        let conn = Connection::open(&db_path).expect("打开");
        let page_size: i64 = conn
            .query_row("PRAGMA page_size", [], |row| row.get(0))
            .expect("page_size");
        assert_eq!(page_size as u32, PAGE_SIZE_LARGE);
        let journal_mode: String = conn
            .query_row("PRAGMA journal_mode", [], |row| row.get(0))
            .expect("journal_mode");
        assert_eq!(journal_mode.to_lowercase(), "wal");
        // mmap_size 是连接级参数：只有注入调优 pragma 的连接才生效（调优基线因此逐连接设置）
        apply_read_tuning(&conn).expect("只读调优");
        let mmap: i64 = conn
            .query_row("PRAGMA mmap_size", [], |row| row.get(0))
            .expect("mmap_size");
        assert!(mmap > 0, "调优连接上 mmap_size 必须生效，实际 {mmap}");

        let without_rowid: String = conn
            .query_row(
                "SELECT sql FROM sqlite_master WHERE type='table' AND name='snapshot_entries'",
                [],
                |row| row.get(0),
            )
            .expect("snapshot_entries");
        assert!(
            without_rowid.to_uppercase().contains("WITHOUT ROWID"),
            "§5.6 要求 snapshot_entries 为 WITHOUT ROWID: {without_rowid}"
        );
    }

    /// 4 KB 与 16 KB 两档都产出完整 W1–W8 报告，引擎标识可区分
    #[test]
    fn page_size_comparison_covers_both_pages() {
        let (_dir, root) = bench_root();
        let comparison = compare_page_sizes(&root, &small_seed(), &quick_config())
            .expect("页对比必须成功");
        assert_eq!(comparison.small.db.page_size, PAGE_SIZE_SMALL);
        assert_eq!(comparison.large.db.page_size, PAGE_SIZE_LARGE);
        for suite in [&comparison.small, &comparison.large] {
            assert_eq!(suite.report.engine, suite.db.engine());
            assert_eq!(suite.report.workloads.len(), 8, "W1–W8 必须齐全");
            let ids: Vec<&str> = suite
                .report
                .workloads
                .iter()
                .map(|result| result.id.as_str())
                .collect();
            assert_eq!(ids, vec!["w1", "w2", "w3", "w4", "w5", "w6", "w7", "w8"]);
            for result in &suite.report.workloads {
                assert!(result.work_units.unwrap_or(0) > 0, "{} 工作量必须为正", result.id.as_str());
            }
        }
        assert_ne!(comparison.small.report.engine, comparison.large.report.engine);
    }

    /// CSR 结果与 SQL 递归 CTE 完全一致（W2/W3/W4 三口径）
    #[test]
    fn csr_matches_sql_recursive_queries() {
        let (_dir, root) = bench_root();
        let seed = small_seed();
        let db_path = root.path().join("stage5").join("csr.db");
        build_tuned_db(&db_path, &seed, PAGE_SIZE_SMALL).expect("建库");
        let anchor = anchor_of(&seed);

        let graph = CsrGraph::load(&db_path).expect("装载 CSR");
        assert_eq!(graph.nodes() as u64, seed.total_symbols());
        let start = graph.id_of_hash(&anchor.hash).expect("锚点必须在 CSR 中");

        let conn = Connection::open(&db_path).expect("打开");
        let sql_chain: i64 = conn
            .query_row(
                "WITH RECURSIVE chain(parse_id, local_id, depth) AS (
                     SELECT parse_id, local_id, 0 FROM blob_symbols WHERE symbol_hash = ?1
                     UNION
                     SELECT e.callee_parse_id, e.callee_local_id, chain.depth + 1
                       FROM chain
                       JOIN resolved_edges e
                         ON e.caller_parse_id = chain.parse_id
                        AND e.caller_local_id = chain.local_id
                      WHERE chain.depth < ?2 AND e.callee_parse_id IS NOT NULL
                 )
                 SELECT COUNT(*) FROM chain",
                params![anchor.hash.clone(), i64::from(CHAIN_DEPTHS[2])],
                |row| row.get(0),
            )
            .expect("SQL 链");
        assert_eq!(
            graph.forward_closure(start, CHAIN_DEPTHS[2]),
            sql_chain as u64,
            "CSR 正向 k 深闭包必须与 SQL 一致"
        );

        let sql_impact: i64 = conn
            .query_row(
                "WITH RECURSIVE impact(parse_id, local_id) AS (
                     SELECT parse_id, local_id FROM blob_symbols WHERE symbol_hash = ?1
                     UNION
                     SELECT e.caller_parse_id, e.caller_local_id
                       FROM impact
                       JOIN resolved_edges e
                         ON e.callee_parse_id = impact.parse_id
                        AND e.callee_local_id = impact.local_id
                 )
                 SELECT COUNT(*) FROM impact",
                params![anchor.hash.clone()],
                |row| row.get(0),
            )
            .expect("SQL 影响半径");
        assert_eq!(
            graph.reverse_closure(start),
            sql_impact as u64,
            "CSR 反向闭包必须与 SQL 一致"
        );

        let sql_one_hop: i64 = conn
            .query_row(
                "SELECT
                    (SELECT COUNT(*) FROM resolved_edges WHERE caller_parse_id = ?1 AND caller_local_id = ?2)
                  + (SELECT COUNT(*) FROM resolved_edges WHERE callee_symbol_hash = ?3)",
                params![anchor.parse_id, anchor.local_id, anchor.hash.clone()],
                |row| row.get(0),
            )
            .expect("SQL 一跳");
        assert_eq!(graph.one_hop(start), sql_one_hop as u64, "一跳口径一致");
    }

    /// 「SQLite + 内存 CSR」候选必须是完整 8 负载：CSR 覆盖 W2–W4，其余沿用调优 SQLite
    #[test]
    fn csr_candidate_composes_full_workload_set() {
        let (_dir, root) = bench_root();
        let report = run_csr_report(&root, &small_seed(), &quick_config()).expect("CSR 候选");
        assert_eq!(report.engine, "sqlite-tuned-csr");
        assert_eq!(report.workloads.len(), 8, "候选必须覆盖 W1–W8");
        let ids: Vec<&str> = report
            .workloads
            .iter()
            .map(|result| result.id.as_str())
            .collect();
        assert_eq!(ids, vec!["w1", "w2", "w3", "w4", "w5", "w6", "w7", "w8"]);
        let w2 = report.workload(WorkloadId::W2).expect("W2");
        assert!(
            w2.label.contains("内存 CSR"),
            "W2 必须由 CSR 覆盖，实际 {}",
            w2.label
        );
        let w5 = report.workload(WorkloadId::W5).expect("W5");
        assert!(
            !w5.label.contains("内存 CSR"),
            "W5 不在 CSR 能力内，应保留调优 SQLite 结果"
        );
    }

    /// 治理库固定 SQLite 且不在评估集合中（Req 14.1）
    #[test]
    fn governance_is_out_of_evaluation_scope() {
        assert!(!EVALUATED_STORES.contains(&GOVERNANCE_ENGINE));
        assert!(
            EVALUATED_STORES.iter().all(|engine| !engine.contains("governance")),
            "评估集合不得包含治理库引擎: {EVALUATED_STORES:?}"
        );
        assert_eq!(evaluated_engines().len(), 3);
    }

    /// 报告的 engine 标识与清单语料一致（固定 commit 口径）
    #[test]
    fn reports_use_manifest_corpus_identity() {
        let manifest = CorpusManifest::load().expect("清单");
        assert!(manifest.pinned_entries().iter().any(|entry| entry.label == "callwarden"));
        let corpus = stage5_corpus(&small_seed());
        assert_eq!(corpus.label, "synthetic-fixture");
        assert_eq!(corpus.repos.len(), 2);
    }

    /// 归档：只有显式设置 `CW_ADR_STAGE5_OUT` 时才写 JSON（默认跳过）
    ///
    /// ```text
    /// $env:CW_ADR_STAGE5_OUT = "<证据目录>"
    /// cargo test --test adr_harness -- --ignored --nocapture stage5_archive_reports
    /// ```
    #[test]
    #[ignore = "阶段 5 归档：需 CW_ADR_STAGE5_OUT 并 --ignored 运行"]
    fn stage5_archive_reports() {
        let out_dir = std::env::var("CW_ADR_STAGE5_OUT")
            .expect("必须设置 CW_ADR_STAGE5_OUT 指向证据目录");
        let out_dir = PathBuf::from(out_dir);
        std::fs::create_dir_all(&out_dir).expect("创建证据目录");
        let root = BenchmarkDataRoot::from_env().expect("基准数据根");
        let seed = super::super::workloads::seed_from_env();
        let config = HarnessConfig::default();

        let comparison = compare_page_sizes(&root, &seed, &config).expect("页对比");
        let csr = run_csr_report(&root, &seed, &config).expect("CSR 候选");

        for (name, suite) in [
            ("stage5-baseline-sqlite-p4096.json", &comparison.small),
            ("stage5-baseline-sqlite-p16384.json", &comparison.large),
        ] {
            let json = suite.report.to_json_pretty().expect("序列化");
            std::fs::write(out_dir.join(name), format!("{json}\n")).expect("写报告");
        }
        let csr_json = csr.to_json_pretty().expect("序列化");
        std::fs::write(
            out_dir.join("stage5-candidate-sqlite-csr.json"),
            format!("{csr_json}\n"),
        )
        .expect("写报告");

        println!(
            "CW_ADR_STAGE5 engines p4096={} p16384={} csr={}",
            comparison.small.report.engine, comparison.large.report.engine, csr.engine
        );
        for suite in [&comparison.small, &comparison.large] {
            println!(
                "CW_ADR_STAGE5_SUITE {} page_size={} file_bytes={}",
                suite.report.engine, suite.db.page_size, suite.db.file_bytes
            );
            for result in &suite.report.workloads {
                println!(
                    "CW_ADR_STAGE5 {} {} hot_p95_ns={} work_units={:?}",
                    suite.report.engine,
                    result.id.as_str(),
                    result.hot.p95_ns,
                    result.work_units
                );
            }
        }
        for result in &csr.workloads {
            println!(
                "CW_ADR_STAGE5 sqlite-tuned-csr {} hot_p95_ns={} work_units={:?}",
                result.id.as_str(),
                result.hot.p95_ns,
                result.work_units
            );
        }
        println!("CW_ADR_STAGE5_WRITTEN {}", out_dir.display());
    }
}
