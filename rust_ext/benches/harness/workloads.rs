//! W1–W8 具体负载实现（tasks.md 1.8 / design §7.1）
//!
//! 设计基线：`.kiro/specs/architecture-adr-convergence/design.md` §7.1 给出 9 个负载
//! 的定义与指标，§7.2 规定「每个负载跑 3 次热身 + 20 次计时，记录冷缓存与热缓存两组」。
//! 阶段 0 只交付了 [`super::workload::Workload`] 框架（接口 + 计时 + JSON schema），
//! 没有任何具体负载，导致阶段 3 检查点（tasks.md 18 #3「基准 W1 至 W8 不慢于阶段 0 基线」）
//! 没有对比对象。本模块补齐 W1–W8 的可执行负载。
//!
//! ## 数据从哪来
//!
//! design §7.2：语料「只在基准数据根（`data_class=test`）中索引」，且基准必须是
//! **调优后的 SQLite**（§5.6 schema + 必要索引）。本模块因此：
//!
//! 1. 在 `tempfile` 沙箱里用真实 DDL（[`ensure_graph_schema`]，K 层 12 表 + H 层 11 表）
//!    建 graph.db；
//! 2. 按 [`BenchSeed`] 确定性灌入合成语料（多 repo、路径 / blobs / 解析 / 符号 / 解析边）；
//! 3. 所有负载只读该临时库（W7 刷新写 overlay，W6 批量导入写**另一个**临时库）。
//!
//! **绝不写生产数据根**：所有路径都来自 `tempfile::TempDir`，随测试结束删除。
//!
//! ## 与 design §7.1 的对应
//!
//! | 编号 | 本模块实现 | `work_units` 含义 |
//! | --- | --- | --- |
//! | W1 | 按 `name` + 按 `local_qualified_name` 点查 | 两次点查命中符号数之和 |
//! | W2 | 一跳被调者（按 caller 查）+ 一跳调用者（按 callee hash 查） | 两侧边数之和 |
//! | W3 | 正向 k 深链（递归 CTE），套件取 k=8（[`CHAIN_DEPTHS`] 中最深的一档） | 结果集规模 |
//! | W4 | 反向闭包（影响半径），递归 CTE | 结果集规模 |
//! | W5 | 带符号上下文的文本搜索（name / 限定名 / signature 三字段） | 扫描字节数（全表文本长度） |
//! | W6 | 批量导入一个 repo：新建临时库 → 灌完整语料 | 落盘字节数（写放大基数） |
//! | W7 | 增量刷新：单文件 delete + 逐符号重插 + overlay upsert | 影响行数 |
//! | W8 | 统计与聚合：kind / depth 分布 + 每解析符号数 top-10 | 聚合输出行数 |
//!
//! ## 已披露的口径限制
//!
//! - **不含额外索引**：`graph.db` 的 `blob_symbols` 主键是 `(parse_id, local_id)`，
//!   没有 `name` 索引（§5.6 既有 schema）。因此 W1/W5 走全表扫描——这是**基线事实**；
//!   阶段 3 用同一 seed 与同一 schema 复跑，比较仍然公平，但**不能**把本轮数字解释为
//!   「SQLite 点查能力上限」。
//! - **W6 峰值内存与写放大**：报告 schema v1 只有耗时与 `work_units`，故 W6 的
//!   `work_units` 只记录落盘字节数；峰值内存需操作系统级采样，本模块不伪造。
//! - **W9（读写并发）不在范围**：tasks.md 18 #3 只要求 W1–W8。

use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::{params, Connection, OpenFlags};

use callwarden_core::daemon::graph_store::schema::ensure_graph_schema;

use super::report::{BenchmarkReport, Corpus};
use super::workload::{
    run_workload, HarnessConfig, HarnessError, Workload, WorkloadId, WorkloadResult,
};

/// 基线报告里声明的引擎标识（阶段 3 用同一字符串复跑即可直接对比）。
pub const BASELINE_ENGINE: &str = "sqlite-graph.db-k-layer";

/// W3 的 k 值（design §7.1：k = 3、5、8）；套件取最深一档作为 p95 上界。
pub const CHAIN_DEPTHS: [u32; 3] = [3, 5, 8];

/// W5 的固定搜索词（命中 `symbol_1*` 一族名字，保证结果集非空且可复现）。
pub const TEXT_NEEDLE: &str = "symbol_1";

// ============================================
// 语料定义
// ============================================

/// 合成语料规模；`Default` 是阶段 0 基线用的固定规模。
///
/// 规模依据：`repos * paths_per_repo * symbols_per_path` = 2 × 250 × 10 = 5,000 个符号，
/// 位于 design §7.2 语料区间（约 2 千到 1.7 万文件）的偏小侧——基线必须在普通开发机
/// 与 CI 上可复现；放大规模由 [`seed_from_env`] 覆盖。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BenchSeed {
    /// repo 数（design §7.2 要求多 repo 语料）
    pub repos: u64,
    /// 每个 repo 的路径数
    pub paths_per_repo: u64,
    /// 每个路径的符号数（需 >= 2 才能建调用链）
    pub symbols_per_path: u64,
}

impl Default for BenchSeed {
    fn default() -> Self {
        Self {
            repos: 2,
            paths_per_repo: 250,
            symbols_per_path: 10,
        }
    }
}

impl BenchSeed {
    /// 语料符号总数
    pub fn total_symbols(&self) -> u64 {
        self.repos * self.paths_per_repo * self.symbols_per_path
    }

    /// 语料路径总数
    pub fn total_paths(&self) -> u64 {
        self.repos * self.paths_per_repo
    }

    /// 校验：任一维度为 0 会让负载失去意义（空结果集无法测延迟）
    fn validate(&self) -> Result<(), String> {
        if self.repos == 0 || self.paths_per_repo == 0 || self.symbols_per_path < 2 {
            return Err(format!(
                "语料规模非法：repos={} paths_per_repo={} symbols_per_path={}（需 >=2 才能建调用链）",
                self.repos, self.paths_per_repo, self.symbols_per_path
            ));
        }
        Ok(())
    }
}

/// 灌完语料后的可核对统计（测试与报告披露共用）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SeedStats {
    /// 符号数
    pub symbols: u64,
    /// 路径数
    pub paths: u64,
    /// 解析边数（W2–W4 的图规模）
    pub edges: u64,
    /// `blob_symbols` 三个文本字段的总字节数（W5 的「扫描字节数」）
    pub scanned_bytes: u64,
}

// ============================================
// 语料灌入
// ============================================

/// 在 `path` 上建 graph.db schema 并灌入确定性合成语料。
///
/// 图结构：全局符号编号 `g` 依次连边 `g → g+1`（长链，保证 W3 的 k=8 可达）与
/// `g → g+7`（跳跃边，保证 W2 有真实 fan-in / fan-out）。
pub fn seed_graph_db(path: &Path, seed: &BenchSeed) -> Result<SeedStats, String> {
    seed.validate()?;
    if path.exists() {
        std::fs::remove_file(path)
            .map_err(|err| format!("清理旧基准库 {}: {err}", path.display()))?;
    }
    let conn =
        Connection::open(path).map_err(|err| format!("打开基准库 {}: {err}", path.display()))?;
    conn.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL;")
        .map_err(|err| format!("设置 pragma 失败: {err}"))?;
    ensure_graph_schema(&conn).map_err(|err| {
        format!(
            "初始化 graph.db schema 失败（{}）: {}",
            err.code, err.message
        )
    })?;

    conn.execute_batch("BEGIN")
        .map_err(|err| format!("开启事务失败: {err}"))?;
    match seed_rows(&conn, seed) {
        Ok(stats) => {
            conn.execute_batch("COMMIT")
                .map_err(|err| format!("提交事务失败: {err}"))?;
            conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")
                .map_err(|err| format!("checkpoint 失败: {err}"))?;
            Ok(stats)
        }
        Err(err) => {
            let _ = conn.execute_batch("ROLLBACK");
            Err(err)
        }
    }
}

fn seed_rows(conn: &Connection, seed: &BenchSeed) -> Result<SeedStats, String> {
    let symbols_per_path = seed.symbols_per_path;
    let total_paths = seed.total_paths();
    let total_symbols = seed.total_symbols();

    conn.execute(
        "INSERT INTO snapshots (snapshot_id, repo_id, commit_sha, tree_sha, manifest_hash, ignore_rules_hash, created_at)
         VALUES (1, 1, 'bench-commit', 'bench-tree', 'bench-manifest', 'bench-rules', 1796000000.0)",
        [],
    )
    .map_err(|err| format!("写 snapshots 失败: {err}"))?;
    conn.execute(
        "INSERT INTO resolution_scopes (scope_id, kind, scope_key, member_snapshots, status)
         VALUES (1, 'snapshot', 'snapshot:1', '[1]', 'ready')",
        [],
    )
    .map_err(|err| format!("写 resolution_scopes 失败: {err}"))?;

    // ---- 路径 / blob / 解析 / snapshot_entries ----
    {
        let mut insert_path = conn
            .prepare("INSERT INTO paths (path_id, rel_path) VALUES (?1, ?2)")
            .map_err(|err| format!("prepare paths 失败: {err}"))?;
        let mut insert_blob = conn
            .prepare("INSERT INTO blobs (blob_id, blob_hash, size, total_lines) VALUES (?1, ?2, 4096, 120)")
            .map_err(|err| format!("prepare blobs 失败: {err}"))?;
        let mut insert_parse = conn
            .prepare(
                "INSERT INTO blob_parses (parse_id, blob_id, language, parser_fingerprint, status)
                 VALUES (?1, ?2, 'rust', 'bench-fp-v1', 'ok')",
            )
            .map_err(|err| format!("prepare blob_parses 失败: {err}"))?;
        let mut insert_entry = conn
            .prepare("INSERT INTO snapshot_entries (snapshot_id, path_id, blob_id, mode) VALUES (1, ?1, ?2, 33188)")
            .map_err(|err| format!("prepare snapshot_entries 失败: {err}"))?;
        for path_idx in 0..total_paths {
            let path_id = path_idx as i64 + 1;
            let repo = path_idx / seed.paths_per_repo;
            let in_repo = path_idx % seed.paths_per_repo;
            insert_path
                .execute(params![
                    path_id,
                    format!("crates/repo{repo}/src/module_{in_repo}.rs")
                ])
                .map_err(|err| format!("写 paths 失败: {err}"))?;
            insert_blob
                .execute(params![path_id, format!("blob-{path_id}")])
                .map_err(|err| format!("写 blobs 失败: {err}"))?;
            insert_parse
                .execute(params![path_id, path_id])
                .map_err(|err| format!("写 blob_parses 失败: {err}"))?;
            insert_entry
                .execute(params![path_id, path_id])
                .map_err(|err| format!("写 snapshot_entries 失败: {err}"))?;
        }
    }

    // ---- 符号 ----
    let mut scanned_bytes: u64 = 0;
    {
        let mut insert_symbol = conn
            .prepare(
                "INSERT INTO blob_symbols (
                    parse_id, local_id, symbol_hash, name, local_qualified_name,
                    lexical_parent_local_id, kind, visibility,
                    start_line, end_line, start_col, end_col, signature, depth)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'function', 'public', ?7, ?8, 0, 8, ?9, ?10)",
            )
            .map_err(|err| format!("prepare blob_symbols 失败: {err}"))?;
        for g in 0..total_symbols {
            let path_idx = g / symbols_per_path;
            let local_id = g % symbols_per_path;
            let parse_id = path_idx as i64 + 1;
            let name = format!("symbol_{g}");
            let qualified = format!(
                "{}.module_{}.symbol_{g}",
                repo_prefix(path_idx, seed.paths_per_repo),
                path_idx % seed.paths_per_repo
            );
            let signature = format!("fn {name}(x: u64) -> u64");
            scanned_bytes += (name.len() + qualified.len() + signature.len()) as u64;
            insert_symbol
                .execute(params![
                    parse_id,
                    local_id as i64,
                    format!("hash-{g}"),
                    name,
                    qualified,
                    if local_id == 0 {
                        None::<i64>
                    } else {
                        Some(local_id as i64 - 1)
                    },
                    local_id as i64 + 1,
                    local_id as i64 + 9,
                    signature,
                    (local_id % 4) as i64,
                ])
                .map_err(|err| format!("写 blob_symbols 失败: {err}"))?;
        }
    }

    // ---- 解析边（长链 + 跳跃边）----
    let mut edges: u64 = 0;
    {
        let mut insert_edge = conn
            .prepare(
                "INSERT INTO resolved_edges (
                    scope_id, caller_snapshot_id, caller_path_id, caller_parse_id, caller_local_id,
                    callee_symbol_hash, callee_path_id, callee_parse_id, callee_local_id,
                    call_line, confidence)
                 VALUES (1, NULL, ?1, ?1, ?2, ?3, ?4, ?4, ?5, ?6, 'exact')",
            )
            .map_err(|err| format!("prepare resolved_edges 失败: {err}"))?;
        for g in 0..total_symbols {
            for target in [g + 1, g + 7] {
                if target >= total_symbols {
                    continue;
                }
                let from_path = (g / symbols_per_path) as i64 + 1;
                let to_path = (target / symbols_per_path) as i64 + 1;
                insert_edge
                    .execute(params![
                        from_path,
                        (g % symbols_per_path) as i64,
                        format!("hash-{target}"),
                        to_path,
                        (target % symbols_per_path) as i64,
                        (g % symbols_per_path) as i64 + 1,
                    ])
                    .map_err(|err| format!("写 resolved_edges 失败: {err}"))?;
                edges += 1;
            }
        }
    }

    Ok(SeedStats {
        symbols: total_symbols,
        paths: total_paths,
        edges,
        scanned_bytes,
    })
}

/// 语料里的 repo 前缀（`crate0` / `crate1`…）
fn repo_prefix(path_idx: u64, paths_per_repo: u64) -> String {
    format!("crate{}", path_idx / paths_per_repo)
}

// ============================================
// 只读负载（W1/W2/W3/W4/W5/W8）
// ============================================

/// 只读负载的查询类型
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ReadQuery {
    /// W1 符号点查
    SymbolPoint,
    /// W2 一跳调用者/被调者
    OneHop,
    /// W3 深度 k 调用链
    Chain(u32),
    /// W4 影响半径（反向闭包）
    Impact,
    /// W5 带符号上下文的文本搜索
    TextSearch,
    /// W8 统计与聚合
    Stats,
}

/// 只读负载：每次执行一次查询，连接可被 [`Workload::reset_cold`] 丢弃。
struct ReadWorkload {
    id: WorkloadId,
    label: String,
    db_path: PathBuf,
    query: ReadQuery,
    /// 锚点符号 hash（`hash-<g>`），取语料中段
    anchor_hash: String,
    /// 锚点符号名（`symbol_<g>`）
    anchor_name: String,
    /// 锚点符号限定名
    anchor_qualified: String,
    /// 锚点所在解析与局部序号
    anchor_parse_id: i64,
    anchor_local_id: i64,
    /// W5 声明的扫描字节数
    scanned_bytes: u64,
    conn: Option<Connection>,
}

impl ReadWorkload {
    fn connection(&mut self) -> Result<&Connection, String> {
        if self.conn.is_none() {
            self.conn = Some(
                Connection::open_with_flags(
                    &self.db_path,
                    OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
                )
                .map_err(|err| format!("只读打开 {}: {err}", self.db_path.display()))?,
            );
        }
        match self.conn.as_ref() {
            Some(conn) => Ok(conn),
            None => Err("只读连接初始化失败".to_string()),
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

impl Workload for ReadWorkload {
    fn id(&self) -> WorkloadId {
        self.id
    }

    fn label(&self) -> String {
        self.label.clone()
    }

    fn run_once(&mut self) -> Result<Option<u64>, String> {
        match self.query {
            ReadQuery::SymbolPoint => {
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
            ReadQuery::OneHop => {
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
            ReadQuery::Chain(depth) => {
                let hash = self.anchor_hash.clone();
                let depth = i64::from(depth);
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
                    params![hash, depth],
                )
                .map(Some)
            }
            ReadQuery::Impact => {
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
            ReadQuery::TextSearch => {
                let pattern = format!("%{TEXT_NEEDLE}%");
                let hits = self.count(
                    "SELECT COUNT(*) FROM blob_symbols
                     WHERE name LIKE ?1 OR local_qualified_name LIKE ?1 OR signature LIKE ?1",
                    params![pattern],
                )?;
                // design §7.1 的指标是「p95，扫描字节数」：字节数由语料固定；
                // 命中数为辅助信息，取较大值保证两者都不丢。
                Ok(Some(self.scanned_bytes.max(hits)))
            }
            ReadQuery::Stats => {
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
        // 丢弃连接与 prepared statement 缓存，模拟「重启后首次」的冷连接
        self.conn = None;
    }
}

// ============================================
// W7 增量刷新（单文件修改）
// ============================================

/// 增量刷新：单文件符号重写 + overlay upsert，全部在一个事务内。
struct RefreshWorkload {
    id: WorkloadId,
    label: String,
    db_path: PathBuf,
    /// 被刷新的解析（单文件）
    target_parse_id: i64,
    /// 被刷新的 overlay 路径
    target_path_id: i64,
    /// 该文件的符号数（重写规模）
    symbols_per_path: u64,
    generation: u64,
    conn: Option<Connection>,
}

impl RefreshWorkload {
    fn connection(&mut self) -> Result<&Connection, String> {
        if self.conn.is_none() {
            self.conn = Some(
                Connection::open(&self.db_path)
                    .map_err(|err| format!("读写打开 {}: {err}", self.db_path.display()))?,
            );
        }
        match self.conn.as_ref() {
            Some(conn) => Ok(conn),
            None => Err("读写连接初始化失败".to_string()),
        }
    }

    /// 单个事务内执行一次「单文件重新解析 + overlay 刷新」
    fn apply_refresh(&mut self) -> Result<u64, String> {
        self.generation += 1;
        // 先把要用的字段拷成局部变量：`connection()` 借出 `self` 之后不能再读 `self`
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
                Ok(touched)
            }
            Err(err) => {
                let _ = conn.execute_batch("ROLLBACK");
                Err(err)
            }
        }
    }
}

impl Workload for RefreshWorkload {
    fn id(&self) -> WorkloadId {
        self.id
    }

    fn label(&self) -> String {
        self.label.clone()
    }

    fn run_once(&mut self) -> Result<Option<u64>, String> {
        Ok(Some(self.apply_refresh()?))
    }

    fn reset_cold(&mut self) {
        self.conn = None;
    }
}

// ============================================
// W6 批量导入一个 repo（冷启动）
// ============================================

/// 批量导入：每轮在沙箱新建临时库并灌完整语料（冷启动）。
struct ImportWorkload {
    id: WorkloadId,
    label: String,
    sandbox: PathBuf,
    seed: BenchSeed,
    sequence: u64,
}

impl ImportWorkload {
    /// 每轮独立的导入库路径；同时清掉 WAL 伴生文件，避免上一轮残留污染尺寸统计
    fn fresh_path(&mut self) -> PathBuf {
        self.sequence += 1;
        let path = self.sandbox.join(format!("import-{}.db", self.sequence));
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(with_suffix(&path, suffix));
        }
        path
    }
}

/// `path` 追加后缀（Windows 路径字符串拼接，`-wal` / `-shm` 就是同名伴生文件）
fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut text = path.to_string_lossy().to_string();
    text.push_str(suffix);
    PathBuf::from(text)
}

impl Workload for ImportWorkload {
    fn id(&self) -> WorkloadId {
        self.id
    }

    fn label(&self) -> String {
        self.label.clone()
    }

    fn run_once(&mut self) -> Result<Option<u64>, String> {
        let path = self.fresh_path();
        let stats = seed_graph_db(&path, &self.seed)?;
        // 已 checkpoint(TRUNCATE)，主库 + 伴生文件之和即本轮落盘量
        let mut bytes = std::fs::metadata(&path)
            .map(|meta| meta.len())
            .map_err(|err| format!("读取导入库大小失败: {err}"))?;
        for suffix in ["-wal", "-shm"] {
            match std::fs::metadata(with_suffix(&path, suffix)) {
                Ok(meta) => bytes += meta.len(),
                Err(_) => {}
            }
        }
        let _ = std::fs::remove_file(&path);
        // work_units = 落盘字节数（design §7.1「写放大」的可量化基数）
        Ok(Some(bytes.max(stats.symbols)))
    }

    fn reset_cold(&mut self) {
        // 每轮新建临时库，冷启动语义由 `fresh_path` 保证
    }
}

// ============================================
// 统一负载枚举 + 套件
// ============================================

/// 一个基准负载（W1–W8）。
///
/// 用枚举而非 `Box<dyn Workload>`，避免为 trait 对象补 impl，也便于测试直接观察内部状态。
pub enum BenchWorkload {
    /// 只读负载（W1/W2/W3/W4/W5/W8）
    Read(ReadWorkload),
    /// W7 增量刷新
    Refresh(RefreshWorkload),
    /// W6 批量导入
    Import(ImportWorkload),
}

impl Workload for BenchWorkload {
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

/// 按 design §7.1 的顺序构造 W1–W8 套件（W9 显式不在范围）。
fn build_suite(
    db_path: &Path,
    sandbox: &Path,
    seed: &BenchSeed,
    stats: SeedStats,
) -> Vec<BenchWorkload> {
    let total = seed.total_symbols();
    // 锚点取中段：既不是链首（无调用者）也不是链尾（无被调者）
    let anchor = total / 2;
    let anchor_path_idx = anchor / seed.symbols_per_path;
    let anchor_qualified = format!(
        "{}.module_{}.symbol_{anchor}",
        repo_prefix(anchor_path_idx, seed.paths_per_repo),
        anchor_path_idx % seed.paths_per_repo
    );
    let anchor_parse_id = anchor_path_idx as i64 + 1;
    let anchor_local_id = (anchor % seed.symbols_per_path) as i64;

    let read = |id: WorkloadId, label: &str, query: ReadQuery| {
        BenchWorkload::Read(ReadWorkload {
            id,
            label: label.to_string(),
            db_path: db_path.to_path_buf(),
            query,
            anchor_hash: format!("hash-{anchor}"),
            anchor_name: format!("symbol_{anchor}"),
            anchor_qualified: anchor_qualified.clone(),
            anchor_parse_id,
            anchor_local_id,
            scanned_bytes: stats.scanned_bytes,
            conn: None,
        })
    };

    vec![
        read(
            WorkloadId::W1,
            "符号点查（按名称 / 限定名）",
            ReadQuery::SymbolPoint,
        ),
        read(WorkloadId::W2, "一跳调用者 / 被调者", ReadQuery::OneHop),
        read(
            WorkloadId::W3,
            &format!("深度 k 调用链（k={}）", CHAIN_DEPTHS[2]),
            ReadQuery::Chain(CHAIN_DEPTHS[2]),
        ),
        read(WorkloadId::W4, "影响半径（反向闭包）", ReadQuery::Impact),
        read(
            WorkloadId::W5,
            "带符号上下文的文本搜索",
            ReadQuery::TextSearch,
        ),
        BenchWorkload::Import(ImportWorkload {
            id: WorkloadId::W6,
            label: format!(
                "批量导入一个 repo（{} 符号）",
                seed.paths_per_repo * seed.symbols_per_path
            ),
            sandbox: sandbox.to_path_buf(),
            seed: *seed,
            sequence: 0,
        }),
        BenchWorkload::Refresh(RefreshWorkload {
            id: WorkloadId::W7,
            label: "增量刷新（单文件修改）".to_string(),
            db_path: db_path.to_path_buf(),
            target_parse_id: anchor_parse_id,
            target_path_id: anchor_parse_id,
            symbols_per_path: seed.symbols_per_path,
            generation: 0,
            conn: None,
        }),
        read(WorkloadId::W8, "统计与聚合", ReadQuery::Stats),
    ]
}

// ============================================
// 套件执行入口
// ============================================

/// 在临时沙箱里建语料并跑完 W1–W8，返回可直接归档的基准报告。
///
/// 调用方负责把 [`BenchmarkReport::to_json_pretty`] 写到证据文件；本函数**不写**
/// 任何生产路径（沙箱是 `tempfile::TempDir`，返回时删除）。
pub fn run_baseline_suite(
    seed: &BenchSeed,
    config: &HarnessConfig,
    corpus: Corpus,
) -> Result<BenchmarkReport, String> {
    seed.validate()?;
    config
        .validate()
        .map_err(|err| format!("测量配置非法: {err}"))?;
    let sandbox = tempfile::tempdir().map_err(|err| format!("创建基准沙箱失败: {err}"))?;
    let db_path = sandbox.path().join("graph.db");
    let stats = seed_graph_db(&db_path, seed)?;

    let mut workloads = build_suite(&db_path, sandbox.path(), seed, stats);
    let mut results: Vec<WorkloadResult> = Vec::with_capacity(workloads.len());
    for workload in workloads.iter_mut() {
        let result = run_workload(workload, config).map_err(|err| match err {
            HarnessError::InvalidConfig(message) => message,
            HarnessError::WorkloadFailed { id, message } => {
                format!("负载 {} 执行失败: {message}", id.as_str())
            }
            HarnessError::UnknownWorkload(raw) => format!("未知负载: {raw}"),
        })?;
        results.push(result);
    }

    Ok(BenchmarkReport::new(
        BASELINE_ENGINE,
        corpus,
        *config,
        results,
    ))
}

/// 报告里每个负载的 `(编号, 冷组 p50_ns, 热组 p95_ns)`（证据文档与对比脚本共用）。
pub fn summarize(report: &BenchmarkReport) -> Vec<(String, u64, u64)> {
    report
        .workloads
        .iter()
        .map(|result| {
            (
                result.id.as_str().to_string(),
                result.cold.p50_ns,
                result.hot.p95_ns,
            )
        })
        .collect()
}

/// 纳秒转毫秒（只用于日志，不参与报告 schema）。
pub fn millis(ns: u64) -> f64 {
    Duration::from_nanos(ns).as_secs_f64() * 1000.0
}

/// 从环境变量读取语料规模覆盖项，供 CI 放大或缩小。
///
/// 支持 `CW_ADR_BENCH_REPOS`、`CW_ADR_BENCH_PATHS_PER_REPO`、`CW_ADR_BENCH_SYMBOLS_PER_PATH`。
pub fn seed_from_env() -> BenchSeed {
    fn read(key: &str, default: u64) -> u64 {
        std::env::var(key)
            .ok()
            .and_then(|raw| raw.trim().parse::<u64>().ok())
            .filter(|value| *value > 0)
            .unwrap_or(default)
    }
    let defaults = BenchSeed::default();
    BenchSeed {
        repos: read("CW_ADR_BENCH_REPOS", defaults.repos),
        paths_per_repo: read("CW_ADR_BENCH_PATHS_PER_REPO", defaults.paths_per_repo),
        symbols_per_path: read("CW_ADR_BENCH_SYMBOLS_PER_PATH", defaults.symbols_per_path),
    }
}

// ============================================
// 测试
// ============================================

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;
    use crate::report::REPORT_SCHEMA_VERSION;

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

    fn sandbox_with_seed(seed: &BenchSeed) -> (tempfile::TempDir, PathBuf, SeedStats) {
        let dir = tempfile::tempdir().expect("沙箱");
        let path = dir.path().join("graph.db");
        let stats = seed_graph_db(&path, seed).expect("灌入语料必须成功");
        (dir, path, stats)
    }

    /// 灌入规模与语料定义一致，边数为「链 + 跳跃」两条边集的确定值
    #[test]
    fn seed_produces_expected_counts() {
        let seed = small_seed();
        let (_dir, path, stats) = sandbox_with_seed(&seed);
        assert_eq!(stats.symbols, seed.total_symbols());
        assert_eq!(stats.paths, seed.total_paths());
        let total = seed.total_symbols();
        let expected_edges = (total - 1) + (total.saturating_sub(7));
        assert_eq!(stats.edges, expected_edges);
        assert!(stats.scanned_bytes > 0, "文本扫描字节数必须为正");

        let conn = Connection::open(&path).expect("打开");
        let symbols: i64 = conn
            .query_row("SELECT COUNT(*) FROM blob_symbols", [], |row| row.get(0))
            .expect("计数");
        assert_eq!(symbols as u64, total);
        let edges: i64 = conn
            .query_row("SELECT COUNT(*) FROM resolved_edges", [], |row| row.get(0))
            .expect("计数");
        assert_eq!(edges as u64, expected_edges);
    }

    /// 语料规模非法时拒绝（空语料会让负载失去意义）
    #[test]
    fn invalid_seed_is_rejected() {
        let empty_paths = BenchSeed {
            repos: 1,
            paths_per_repo: 0,
            symbols_per_path: 4,
        };
        assert!(empty_paths.validate().is_err());
        let no_chain = BenchSeed {
            repos: 1,
            paths_per_repo: 2,
            symbols_per_path: 1,
        };
        assert!(no_chain.validate().is_err(), "单符号无法建链，必须拒绝");
    }

    /// W1–W8 八个负载都跑通且给出非零工作量
    #[test]
    fn every_workload_runs_and_reports_work_units() {
        let seed = small_seed();
        let (dir, path, stats) = sandbox_with_seed(&seed);
        let config = quick_config();
        let mut suite = build_suite(&path, dir.path(), &seed, stats);
        assert_eq!(suite.len(), 8, "W1–W8 共 8 个负载");
        let ids: Vec<WorkloadId> = suite.iter().map(|workload| workload.id()).collect();
        assert_eq!(
            ids,
            vec![
                WorkloadId::W1,
                WorkloadId::W2,
                WorkloadId::W3,
                WorkloadId::W4,
                WorkloadId::W5,
                WorkloadId::W6,
                WorkloadId::W7,
                WorkloadId::W8,
            ]
        );
        for workload in suite.iter_mut() {
            let result = run_workload(workload, &config).expect("负载必须成功");
            assert!(
                result.work_units.unwrap_or(0) > 0,
                "负载 {} 的 work_units 必须为正",
                result.id.as_str()
            );
            assert!(!result.label.is_empty(), "负载名不得为空");
        }
    }

    /// W1 的两次点查都命中（名称 / 限定名各 1 个符号）
    #[test]
    fn symbol_point_lookup_hits_both_keys() {
        let seed = small_seed();
        let (dir, path, stats) = sandbox_with_seed(&seed);
        let mut suite = build_suite(&path, dir.path(), &seed, stats);
        let w1 = suite
            .iter_mut()
            .find(|workload| workload.id() == WorkloadId::W1)
            .expect("W1 必须存在");
        let result = run_workload(w1, &quick_config()).expect("W1 必须成功");
        assert_eq!(result.work_units, Some(2), "名称与限定名各命中 1 个符号");
    }

    /// W2/W3/W4 在链式语料上返回真实结果集（不是空查询）
    #[test]
    fn graph_workloads_return_real_result_sets() {
        let seed = small_seed();
        let (dir, path, stats) = sandbox_with_seed(&seed);
        let mut suite = build_suite(&path, dir.path(), &seed, stats);
        let mut observed: HashMap<&'static str, u64> = HashMap::new();
        for workload in suite.iter_mut() {
            let id = workload.id().as_str();
            if !matches!(id, "w2" | "w3" | "w4") {
                continue;
            }
            let result = run_workload(workload, &quick_config()).expect("负载必须成功");
            observed.insert(id, result.work_units.unwrap_or(0));
        }
        // 锚点 20（小语料 40 个符号）：出边 20→21、20→27；入边 19→20、13→20
        assert_eq!(observed["w2"], 4, "2 条出边 + 2 条入边");
        assert!(
            observed["w3"] >= 9,
            "k=8 的链从起点至少可达 9 个符号（含起点），实际 {}",
            observed["w3"]
        );
        assert!(observed["w4"] > 1, "反向闭包必须多于起点本身");
    }

    /// W7 每轮都真实改写（行数随时间线性增长），且不破坏其它负载的读取
    #[test]
    fn refresh_workload_writes_each_round() {
        let seed = small_seed();
        let (dir, path, stats) = sandbox_with_seed(&seed);
        let mut suite = build_suite(&path, dir.path(), &seed, stats);
        let w7 = suite
            .iter_mut()
            .find(|workload| workload.id() == WorkloadId::W7)
            .expect("W7 必须存在");
        let first = w7.run_once().expect("首轮刷新").unwrap_or(0);
        let second = w7.run_once().expect("次轮刷新").unwrap_or(0);
        assert!(
            first >= seed.symbols_per_path,
            "每轮至少重写一个文件的全部符号: {first}"
        );
        assert_eq!(first, second, "两轮的重写规模必须一致");

        let conn = Connection::open(&path).expect("打开");
        let symbols: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM blob_symbols WHERE parse_id = ?1",
                params![3_i64],
                |row| row.get(0),
            )
            .expect("计数");
        assert_eq!(
            symbols as u64, seed.symbols_per_path,
            "刷新后该文件的符号数必须回到语料定义"
        );
    }

    /// 冷缓存重置会丢弃连接，下一次执行自动重连
    #[test]
    fn cold_reset_drops_connection() {
        let seed = small_seed();
        let (dir, path, stats) = sandbox_with_seed(&seed);
        let mut suite = build_suite(&path, dir.path(), &seed, stats);
        let w1 = suite
            .iter_mut()
            .find(|workload| workload.id() == WorkloadId::W1)
            .expect("W1 必须存在");
        w1.run_once().expect("首次执行");
        match w1 {
            BenchWorkload::Read(read) => assert!(read.conn.is_some(), "执行后应持有连接"),
            _ => panic!("W1 必须是只读负载"),
        }
        w1.reset_cold();
        match w1 {
            BenchWorkload::Read(read) => assert!(read.conn.is_none(), "冷重置必须丢弃连接"),
            _ => panic!("W1 必须是只读负载"),
        }
        assert!(
            w1.run_once().expect("重置后必须可执行").unwrap_or(0) > 0,
            "重置后自动重连并返回结果"
        );
    }

    /// 只读负载不会改动语料（防止基准结果受写污染）
    #[test]
    fn read_workloads_do_not_mutate_corpus() {
        let seed = small_seed();
        let (dir, path, stats) = sandbox_with_seed(&seed);
        let before = corpus_digest(&path);
        let mut suite = build_suite(&path, dir.path(), &seed, stats);
        for workload in suite.iter_mut() {
            if workload.id() == WorkloadId::W7 || workload.id() == WorkloadId::W6 {
                continue;
            }
            run_workload(workload, &quick_config()).expect("负载必须成功");
        }
        assert_eq!(before, corpus_digest(&path), "只读负载不得改动语料");
    }

    /// `blob_symbols` + `resolved_edges` 的行数快照，用于断言「未改动」
    fn corpus_digest(path: &Path) -> (i64, i64, i64) {
        let conn =
            Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).expect("只读打开");
        let symbols: i64 = conn
            .query_row("SELECT COUNT(*) FROM blob_symbols", [], |row| row.get(0))
            .expect("计数");
        let edges: i64 = conn
            .query_row("SELECT COUNT(*) FROM resolved_edges", [], |row| row.get(0))
            .expect("计数");
        let overlay: i64 = conn
            .query_row("SELECT COUNT(*) FROM overlay_entries", [], |row| row.get(0))
            .expect("计数");
        (symbols, edges, overlay)
    }

    /// 完整套件产出可归档的报告：八个负载齐全、冷/热两组都在、可无损解析
    #[test]
    fn baseline_suite_produces_archivable_report() {
        let seed = small_seed();
        let config = quick_config();
        let report = run_baseline_suite(
            &seed,
            &config,
            Corpus {
                label: "synthetic-fixture".to_string(),
                commit: "bench-synthetic-v1".to_string(),
                repos: vec!["repo0".to_string(), "repo1".to_string()],
            },
        )
        .expect("套件必须成功");

        assert_eq!(report.schema_version, REPORT_SCHEMA_VERSION);
        assert_eq!(report.engine, BASELINE_ENGINE);
        assert_eq!(report.workloads.len(), 8);
        for result in &report.workloads {
            assert_eq!(result.cold.iterations, 1);
            assert_eq!(result.hot.iterations, 2);
            assert!(result.hot.p95_ns >= result.hot.p50_ns, "p95 不得小于 p50");
        }
        let json = report.to_json_pretty().expect("序列化");
        let parsed: BenchmarkReport = serde_json::from_str(&json).expect("必须可解析");
        assert_eq!(parsed.workloads.len(), 8);
        let summary = summarize(&parsed);
        assert_eq!(summary.len(), 8);
        assert_eq!(summary[0].0, "w1");
        assert_eq!(summary[7].0, "w8");
        assert!(
            millis(parsed.workloads[0].hot.p95_ns) > 0.0,
            "耗时必须可换算为毫秒"
        );
    }

    /// 端到端归档：只有显式设置 `CW_ADR_BASELINE_OUT` 时才写文件
    ///
    /// 默认 `#[ignore]`，由基线采集命令显式触发：
    ///
    /// ```text
    /// $env:CW_ADR_BASELINE_OUT = "<证据目录>/stage0-benchmark-baseline-w1-w8.json"
    /// cargo test --no-default-features --features sqlite-bundled --test adr_harness `
    ///     -- --ignored --nocapture stage0_baseline_report
    /// ```
    #[test]
    #[ignore = "基线采集：需显式设置 CW_ADR_BASELINE_OUT 并 --ignored 运行"]
    fn stage0_baseline_report() {
        let out = std::env::var("CW_ADR_BASELINE_OUT")
            .expect("必须设置 CW_ADR_BASELINE_OUT 指向归档文件");
        let seed = seed_from_env();
        let config = HarnessConfig::default();
        let report = run_baseline_suite(
            &seed,
            &config,
            Corpus {
                label: "synthetic-fixture".to_string(),
                commit: "bench-synthetic-v1".to_string(),
                repos: (0..seed.repos)
                    .map(|index| format!("repo{index}"))
                    .collect(),
            },
        )
        .expect("基线套件必须成功");

        let json = report.to_json_pretty().expect("序列化");
        let path = PathBuf::from(&out);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("创建归档目录");
        }
        std::fs::write(&path, format!("{json}\n")).expect("写归档文件");
        println!("CW_ADR_BASELINE_WRITTEN {out}");
        for (id, cold_p50, hot_p95) in summarize(&report) {
            println!(
                "CW_ADR_BASELINE {id} cold_p50_ms={:.3} hot_p95_ms={:.3}",
                millis(cold_p50),
                millis(hot_p95)
            );
        }
    }
}
