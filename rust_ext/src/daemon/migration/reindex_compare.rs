//! `reindex_compare`：重新索引后的符号数比对（tasks.md 16.2 / design §8.1 阶段 3）
//!
//! 设计基线：`.kiro/specs/architecture-adr-convergence/design.md` §8.1 阶段 3
//! 「每个生产 repo 的符号数与旧库同 workspace 去掉绝对路径重复后的符号数差异在
//! 阈值内（§12 U-11）」，阈值 [`DEFAULT_SYMBOL_COUNT_TOLERANCE`] = 1%。
//!
//! Requirements 覆盖：**15.5**（阶段 3 验收：符号数偏差 ≤1%、Layer_H 迁移计数
//! 一致）。
//!
//! 输入三类库（均以只读连接传入，本模块只发 `SELECT`）：
//!
//! - 旧库 `callwarden.db`：`symbols` × `file_instances` × `workspaces`；
//! - 新 `graph.db`：`snapshots` → `snapshot_entries` → `blob_parses`(ok) →
//!   `blob_symbols`（每个 repo 取最新 snapshot）；
//! - `governance.db`：`repos.data_class='production'` + `workspaces.repo_id`
//!   作为「生产 repo ↔ 旧 workspace root」映射（tasks.md 14.1 / 13.4 / 13.5 的产物）。
//!
//! 过滤口径（tasks.md 16.2 原文）：
//!
//! - **排除绝对路径重复行**：`rel_path` 为绝对路径的行（`/` 开头、盘符开头、
//!   UNC 双反斜杠开头）不计入旧库符号数——这些行是同一 checkout 的重复登记；
//! - **排除 `testcode/` 数据**：旧库 `rel_path` / `root_path` 与目标
//!   `paths.rel_path` 含 `testcode/` 的一律不计（design §5.5、§8.3 U-04）。

use std::collections::HashMap;
use std::path::Path;

use rusqlite::{Connection, OpenFlags};

use super::migrate_h_layer::HLayerMigrationReport;

// ============================================
// 常量
// ============================================

/// 阶段 3 符号数允许偏差（design §12 U-11 已确认 1%）。
pub const DEFAULT_SYMBOL_COUNT_TOLERANCE: f64 = 0.01;

/// 旧库读取失败。
pub const E_REINDEX_COMPARE_LEGACY_UNREADABLE: &str = "E_REINDEX_COMPARE_LEGACY_UNREADABLE";
/// 目标图库读取失败。
pub const E_REINDEX_COMPARE_GRAPH_UNREADABLE: &str = "E_REINDEX_COMPARE_GRAPH_UNREADABLE";
/// 治理库读取失败。
pub const E_REINDEX_COMPARE_GOVERNANCE_UNREADABLE: &str = "E_REINDEX_COMPARE_GOVERNANCE_UNREADABLE";

// ============================================
// 错误
// ============================================

/// 比对失败（数据源不可读或表结构不符）。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{code}: {message}")]
pub struct ReindexCompareError {
    /// 稳定错误码
    pub code: String,
    /// 人读信息
    pub message: String,
}

impl ReindexCompareError {
    fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.to_string(),
            message: message.into(),
        }
    }
}

// ============================================
// 配置与结果
// ============================================

/// 比对配置。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ReindexCompareOptions {
    /// 允许偏差（绝对值比例，默认 0.01 = 1%）
    pub tolerance: f64,
}

impl Default for ReindexCompareOptions {
    fn default() -> Self {
        Self {
            tolerance: DEFAULT_SYMBOL_COUNT_TOLERANCE,
        }
    }
}

/// 单个生产 repo 的比对结论。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ComparisonStatus {
    /// 偏差在阈值内
    WithinTolerance,
    /// 偏差超阈值
    Exceeded,
    /// 该 repo 没有匹配到任何旧 workspace 行，无旧基线可比较（不计入通过/失败）
    NoLegacyBaseline,
}

/// 单个生产 repo 的新旧符号数比对（逐路径口径）。
#[derive(Debug, Clone, PartialEq)]
pub struct RepoComparison {
    /// 治理库 repo_id
    pub repo_id: i64,
    /// 治理库 repo 身份键
    pub identity_key: String,
    /// **共有路径**上的旧库符号数（偏差判定基）
    pub legacy_symbols: u64,
    /// **共有路径**上的图库符号数（偏差判定基）
    pub graph_symbols: u64,
    /// 旧库全量符号数（含历史已删除文件，仅披露）
    pub legacy_total_symbols: u64,
    /// 图库全量符号数（含新增文件，仅披露）
    pub graph_total_symbols: u64,
    /// 参与比对的共有路径数
    pub compared_paths: u64,
    /// 仅旧库存在的路径数（历史已删除，不参与偏差）
    pub legacy_only_paths: u64,
    /// 仅图库存在的路径数（新增文件，不参与偏差）
    pub graph_only_paths: u64,
    /// 偏差比例（`|graph-legacy| / legacy`；legacy=0 时 graph=0 → 0，否则 ∞）
    pub deviation: f64,
    /// 结论
    pub status: ComparisonStatus,
}

/// 符号数比对报告（阶段 3 验收证据）。
#[derive(Debug, Clone, PartialEq)]
pub struct ReindexCompareReport {
    /// 使用的偏差阈值
    pub tolerance: f64,
    /// 逐 repo 比对（按 repo_id 升序）
    pub repos: Vec<RepoComparison>,
    /// 旧库中存在但未匹配任何 production repo 的 workspace root（披露/审计）
    pub unmatched_legacy_roots: Vec<String>,
}

impl ReindexCompareReport {
    /// Req 15.5：全部可比 repo 偏差均在阈值内（`NoLegacyBaseline` 不阻塞）。
    pub fn within_tolerance(&self) -> bool {
        !self
            .repos
            .iter()
            .any(|r| r.status == ComparisonStatus::Exceeded)
    }

    /// 超出阈值的 repo 列表。
    pub fn exceeded(&self) -> Vec<&RepoComparison> {
        self.repos
            .iter()
            .filter(|r| r.status == ComparisonStatus::Exceeded)
            .collect()
    }

    /// 无旧基线而未比对的 repo 列表。
    pub fn without_baseline(&self) -> Vec<&RepoComparison> {
        self.repos
            .iter()
            .filter(|r| r.status == ComparisonStatus::NoLegacyBaseline)
            .collect()
    }
}

/// 单表 Layer_H 迁移计数比对（Req 15.5「Layer_H 迁移计数一致」）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HLayerCountComparison {
    /// 表名
    pub table: String,
    /// 旧库当前实际行数（独立 COUNT(*) 复核）
    pub legacy_rows: u64,
    /// 迁移报告中的新写入行数
    pub inserted_rows: u64,
    /// 迁移报告中按自然键跳过的行数
    pub skipped_rows: u64,
    /// 目标库当前行数
    pub target_rows: u64,
    /// 迁移计数一致：`legacy_rows == inserted + skipped` 且 `target_rows >= legacy_rows`
    pub matched: bool,
}

// ============================================
// 路径入口
// ============================================

/// 以只读连接执行三类库的符号数比对（阶段 3 编排入口）。
pub fn compare_from_paths(
    legacy_path: &Path,
    graph_path: &Path,
    governance_path: &Path,
    options: &ReindexCompareOptions,
) -> Result<ReindexCompareReport, ReindexCompareError> {
    let legacy = open_readonly(legacy_path, E_REINDEX_COMPARE_LEGACY_UNREADABLE)?;
    let graph = open_readonly(graph_path, E_REINDEX_COMPARE_GRAPH_UNREADABLE)?;
    let governance = open_readonly(governance_path, E_REINDEX_COMPARE_GOVERNANCE_UNREADABLE)?;
    compare_reindexed_symbols(&legacy, &graph, &governance, options)
}

fn open_readonly(path: &Path, code: &str) -> Result<Connection, ReindexCompareError> {
    Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|err| {
        ReindexCompareError::new(
            code,
            format!("无法以只读方式打开 {}: {err}", path.display()),
        )
    })
}

// ============================================
// 比对主流程
// ============================================

/// 对每个生产 repo 比较新旧符号数，并返回偏差报告。
pub fn compare_reindexed_symbols(
    legacy: &Connection,
    graph: &Connection,
    governance: &Connection,
    options: &ReindexCompareOptions,
) -> Result<ReindexCompareReport, ReindexCompareError> {
    let production = production_repo_roots(governance)?;
    let legacy_counts = legacy_symbol_counts(legacy)?;
    let legacy_files = legacy_file_paths(legacy)?;
    let legacy_paths = legacy_symbol_counts_by_path(legacy)?;
    let legacy_roots = legacy_workspace_roots(legacy)?;
    let graph_counts = graph_symbol_counts(graph)?;
    let graph_files = graph_file_paths(graph)?;
    let graph_paths = graph_symbol_counts_by_path(graph)?;

    let mut legacy_by_repo: HashMap<i64, u64> = HashMap::new();
    // 逐路径口径：repo_id -> (rel_path -> 符号数)，先按文件清单填 0 再叠加符号数
    let mut legacy_paths_by_repo: HashMap<i64, HashMap<String, u64>> = HashMap::new();
    // 已登记旧 workspace 的 repo 视为「有基线」：即使 0 符号也要参与比对，
    // 避免把「旧库有登记但重索引后凭空多出符号」误判为无基线跳过。
    let mut matched_roots: HashMap<i64, u64> = HashMap::new();
    for root in &legacy_roots {
        if let Some(repo_id) = production.lookup.get(root) {
            matched_roots.entry(*repo_id).or_insert(0);
        }
    }
    for (root, count) in &legacy_counts {
        if let Some(repo_id) = production.lookup.get(root) {
            *legacy_by_repo.entry(*repo_id).or_insert(0) += count;
        }
    }
    for (root, rel_path) in &legacy_files {
        if let Some(repo_id) = production.lookup.get(root) {
            legacy_paths_by_repo
                .entry(*repo_id)
                .or_default()
                .entry(rel_path.clone())
                .or_insert(0);
        }
    }
    for (root, rel_path, count) in &legacy_paths {
        if let Some(repo_id) = production.lookup.get(root) {
            *legacy_paths_by_repo
                .entry(*repo_id)
                .or_default()
                .entry(rel_path.clone())
                .or_insert(0) += count;
        }
    }
    // 图库同样先按文件清单填 0，保证「图库有文件但 0 符号」也参与比对
    let mut graph_paths_by_repo: HashMap<i64, HashMap<String, u64>> = HashMap::new();
    for (repo_id, rel_paths) in &graph_files {
        for rel_path in rel_paths {
            graph_paths_by_repo
                .entry(*repo_id)
                .or_default()
                .entry(rel_path.clone())
                .or_insert(0);
        }
    }
    for (repo_id, rel_map) in &graph_paths {
        for (rel_path, count) in rel_map {
            *graph_paths_by_repo
                .entry(*repo_id)
                .or_default()
                .entry(rel_path.clone())
                .or_insert(0) += count;
        }
    }
    let mut unmatched_legacy_roots: Vec<String> = legacy_roots
        .iter()
        .filter(|root| !production.lookup.contains_key(*root))
        .cloned()
        .collect();
    unmatched_legacy_roots.sort();
    unmatched_legacy_roots.dedup();

    let mut repos: Vec<RepoComparison> = production
        .repos
        .iter()
        .map(|(repo_id, identity_key)| {
            let legacy_total = *legacy_by_repo.get(repo_id).unwrap_or(&0);
            let graph_total = *graph_counts.get(repo_id).unwrap_or(&0);
            // 逐路径口径（2026-12-04 用户授权）：只用两边**同一相对路径**的文件
            // 比较符号数；历史已删除文件（仅旧库）与新增文件（仅图库）单独披露。
            // 理由：旧库 symbols/file_instances 保留已删除文件，全量口径比的是
            // 「历史累积 vs 当前 commit」，无法验证「重新索引是否丢符号」。
            let empty_legacy: HashMap<String, u64> = HashMap::new();
            let empty_graph: HashMap<String, u64> = HashMap::new();
            let legacy_map = legacy_paths_by_repo.get(repo_id).unwrap_or(&empty_legacy);
            let graph_map = graph_paths_by_repo.get(repo_id).unwrap_or(&empty_graph);
            let mut legacy_symbols = 0u64;
            let mut graph_symbols = 0u64;
            let mut compared_paths = 0u64;
            let mut graph_only_paths = 0u64;
            for (rel_path, graph_count) in graph_map {
                match legacy_map.get(rel_path) {
                    Some(legacy_count) => {
                        compared_paths += 1;
                        legacy_symbols += *legacy_count;
                        graph_symbols += *graph_count;
                    }
                    None => graph_only_paths += 1,
                }
            }
            let legacy_only_paths = legacy_map
                .keys()
                .filter(|rel_path| !graph_map.contains_key(*rel_path))
                .count() as u64;
            let status = if !matched_roots.contains_key(repo_id) {
                ComparisonStatus::NoLegacyBaseline
            } else if deviation(legacy_symbols, graph_symbols) <= options.tolerance {
                ComparisonStatus::WithinTolerance
            } else {
                ComparisonStatus::Exceeded
            };
            RepoComparison {
                repo_id: *repo_id,
                identity_key: identity_key.clone(),
                legacy_symbols,
                graph_symbols,
                legacy_total_symbols: legacy_total,
                graph_total_symbols: graph_total,
                compared_paths,
                legacy_only_paths,
                graph_only_paths,
                deviation: deviation(legacy_symbols, graph_symbols),
                status,
            }
        })
        .collect();
    repos.sort_by_key(|r| r.repo_id);

    Ok(ReindexCompareReport {
        tolerance: options.tolerance,
        repos,
        unmatched_legacy_roots,
    })
}

/// 旧库文件清单：`(workspace root_path, 相对路径)`，**包含 0 符号文件**。
///
/// 逐路径比对必须区分「旧库有该文件但 0 符号」与「旧库根本没有该文件」：
/// 前者参与偏差（0 vs N 应判失败），后者属新增文件不参与。
fn legacy_file_paths(
    legacy: &Connection,
) -> Result<Vec<(String, String)>, ReindexCompareError> {
    let mut stmt = legacy
        .prepare(
            "SELECT w.root_path, fi.rel_path
             FROM file_instances fi
             JOIN workspaces w ON w.id = fi.workspace_id
             WHERE NOT (
                 fi.rel_path LIKE '/%'
                 OR fi.rel_path GLOB '[A-Za-z]:*'
                 OR substr(fi.rel_path, 1, 2) = char(92, 92)
             )
               AND instr(lower(replace(fi.rel_path, char(92), '/')), 'testcode/') = 0
               AND instr(lower(replace(w.root_path, char(92), '/')), 'testcode') = 0",
        )
        .map_err(|err| {
            ReindexCompareError::new(
                E_REINDEX_COMPARE_LEGACY_UNREADABLE,
                format!("读取旧库文件清单失败: {err}"),
            )
        })?;
    let rows = stmt
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .map_err(|err| {
            ReindexCompareError::new(
                E_REINDEX_COMPARE_LEGACY_UNREADABLE,
                format!("读取旧库文件清单失败: {err}"),
            )
        })?;
    let mut out = Vec::new();
    for row in rows {
        let (root, rel_path) = row.map_err(|err| {
            ReindexCompareError::new(
                E_REINDEX_COMPARE_LEGACY_UNREADABLE,
                format!("读取旧库文件清单行失败: {err}"),
            )
        })?;
        out.push((normalize_root(&root), rel_path.replace('\\', "/")));
    }
    Ok(out)
}

/// 图库文件清单：`repo_id -> [相对路径]`（最新 snapshot，**包含 0 符号文件**）。
fn graph_file_paths(
    graph: &Connection,
) -> Result<HashMap<i64, Vec<String>>, ReindexCompareError> {
    let mut stmt = graph
        .prepare(
            "SELECT snap.repo_id, p.rel_path
             FROM snapshots snap
             JOIN snapshot_entries e ON e.snapshot_id = snap.snapshot_id
             JOIN paths p ON p.path_id = e.path_id
             WHERE snap.snapshot_id = (
                 SELECT MAX(s2.snapshot_id) FROM snapshots s2
                 WHERE s2.repo_id = snap.repo_id
             )
               AND instr(lower(replace(p.rel_path, char(92), '/')), 'testcode/') = 0",
        )
        .map_err(|err| {
            ReindexCompareError::new(
                E_REINDEX_COMPARE_GRAPH_UNREADABLE,
                format!("读取图库文件清单失败: {err}"),
            )
        })?;
    let rows = stmt
        .query_map([], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
        })
        .map_err(|err| {
            ReindexCompareError::new(
                E_REINDEX_COMPARE_GRAPH_UNREADABLE,
                format!("读取图库文件清单失败: {err}"),
            )
        })?;
    let mut out: HashMap<i64, Vec<String>> = HashMap::new();
    for row in rows {
        let (repo_id, rel_path) = row.map_err(|err| {
            ReindexCompareError::new(
                E_REINDEX_COMPARE_GRAPH_UNREADABLE,
                format!("读取图库文件清单行失败: {err}"),
            )
        })?;
        out.entry(repo_id)
            .or_default()
            .push(rel_path.replace('\\', "/"));
    }
    Ok(out)
}

/// 逐路径统计旧库符号数：`(workspace root_path, 相对路径, 符号数)`。
///
/// 过滤条件与 [`legacy_symbol_counts`] 完全一致（排除绝对路径重复行与 testcode/），
/// 仅额外保留 `rel_path` 维度，供「同一路径」比对使用。
fn legacy_symbol_counts_by_path(
    legacy: &Connection,
) -> Result<Vec<(String, String, u64)>, ReindexCompareError> {
    let mut stmt = legacy
        .prepare(
            "SELECT w.root_path, fi.rel_path, COUNT(*)
             FROM symbols s
             JOIN file_instances fi ON fi.id = s.file_instance_id
             JOIN workspaces w ON w.id = fi.workspace_id
             WHERE NOT (
                 fi.rel_path LIKE '/%'
                 OR fi.rel_path GLOB '[A-Za-z]:*'
                 OR substr(fi.rel_path, 1, 2) = char(92, 92)
             )
               AND instr(lower(replace(fi.rel_path, char(92), '/')), 'testcode/') = 0
               AND instr(lower(replace(w.root_path, char(92), '/')), 'testcode') = 0
             GROUP BY w.root_path, fi.rel_path",
        )
        .map_err(|err| {
            ReindexCompareError::new(
                E_REINDEX_COMPARE_LEGACY_UNREADABLE,
                format!("读取旧库逐路径符号数失败: {err}"),
            )
        })?;
    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
            ))
        })
        .map_err(|err| {
            ReindexCompareError::new(
                E_REINDEX_COMPARE_LEGACY_UNREADABLE,
                format!("读取旧库逐路径符号数失败: {err}"),
            )
        })?;
    let mut out: Vec<(String, String, u64)> = Vec::new();
    for row in rows {
        let (root, rel_path, count) = row.map_err(|err| {
            ReindexCompareError::new(
                E_REINDEX_COMPARE_LEGACY_UNREADABLE,
                format!("读取旧库逐路径符号数行失败: {err}"),
            )
        })?;
        let rel = rel_path.replace('\\', "/");
        out.push((normalize_root(&root), rel, count.max(0) as u64));
    }
    Ok(out)
}

/// 逐路径统计图库符号数：`repo_id -> (相对路径 -> 符号数)`。
///
/// 口径与 [`graph_symbol_counts`] 一致（最新 snapshot、最新 ok parse、排除 testcode/）。
fn graph_symbol_counts_by_path(
    graph: &Connection,
) -> Result<HashMap<i64, HashMap<String, u64>>, ReindexCompareError> {
    let mut stmt = graph
        .prepare(
            "SELECT snap.repo_id, p.rel_path, COUNT(*)
             FROM snapshots snap
             JOIN snapshot_entries e ON e.snapshot_id = snap.snapshot_id
             JOIN paths p ON p.path_id = e.path_id
             JOIN blob_parses bp ON bp.blob_id = e.blob_id
                 AND bp.status = 'ok'
                 AND bp.parse_id = (
                     SELECT MAX(x.parse_id) FROM blob_parses x
                     WHERE x.blob_id = e.blob_id AND x.status = 'ok'
                 )
             JOIN blob_symbols bs ON bs.parse_id = bp.parse_id
             WHERE snap.snapshot_id = (
                 SELECT MAX(s2.snapshot_id) FROM snapshots s2
                 WHERE s2.repo_id = snap.repo_id
             )
               AND instr(lower(replace(p.rel_path, char(92), '/')), 'testcode/') = 0
             GROUP BY snap.repo_id, p.rel_path",
        )
        .map_err(|err| {
            ReindexCompareError::new(
                E_REINDEX_COMPARE_GRAPH_UNREADABLE,
                format!("读取图库逐路径符号数失败: {err}"),
            )
        })?;
    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
            ))
        })
        .map_err(|err| {
            ReindexCompareError::new(
                E_REINDEX_COMPARE_GRAPH_UNREADABLE,
                format!("读取图库逐路径符号数失败: {err}"),
            )
        })?;
    let mut out: HashMap<i64, HashMap<String, u64>> = HashMap::new();
    for row in rows {
        let (repo_id, rel_path, count) = row.map_err(|err| {
            ReindexCompareError::new(
                E_REINDEX_COMPARE_GRAPH_UNREADABLE,
                format!("读取图库逐路径符号数行失败: {err}"),
            )
        })?;
        *out.entry(repo_id)
            .or_default()
            .entry(rel_path.replace('\\', "/"))
            .or_insert(0) += count.max(0) as u64;
    }
    Ok(out)
}

/// 偏差比例：legacy=0 时 graph=0 → 0，graph>0 → ∞（视为 100% 偏离）。
fn deviation(legacy: u64, graph: u64) -> f64 {
    if legacy == 0 {
        if graph == 0 {
            0.0
        } else {
            f64::INFINITY
        }
    } else {
        (graph as f64 - legacy as f64).abs() / legacy as f64
    }
}

// ============================================
// 生产 repo ↔ 旧 workspace root 映射
// ============================================

struct ProductionRepos {
    repos: Vec<(i64, String)>,
    /// 规范化 root → repo_id（同一 repo 的 root_path / canonical_root /
    /// display_root 均入表，兼容旧库登记为相对或别名路径）
    lookup: HashMap<String, i64>,
}

fn production_repo_roots(governance: &Connection) -> Result<ProductionRepos, ReindexCompareError> {
    let mut stmt = governance
        .prepare(
            "SELECT r.repo_id, r.identity_key, w.root_path, w.canonical_root, w.display_root
             FROM repos r
             JOIN workspaces w ON w.repo_id = r.repo_id
             WHERE r.data_class = 'production' AND w.status = 'active'
             ORDER BY r.repo_id",
        )
        .map_err(|err| {
            ReindexCompareError::new(
                E_REINDEX_COMPARE_GOVERNANCE_UNREADABLE,
                format!("读取生产 repo 映射失败: {err}"),
            )
        })?;
    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
            ))
        })
        .map_err(|err| {
            ReindexCompareError::new(
                E_REINDEX_COMPARE_GOVERNANCE_UNREADABLE,
                format!("读取生产 repo 映射失败: {err}"),
            )
        })?;

    let mut repos: Vec<(i64, String)> = Vec::new();
    let mut lookup: HashMap<String, i64> = HashMap::new();
    for row in rows {
        let (repo_id, identity_key, root_path, canonical_root, display_root) =
            row.map_err(|err| {
                ReindexCompareError::new(
                    E_REINDEX_COMPARE_GOVERNANCE_UNREADABLE,
                    format!("读取生产 repo 映射行失败: {err}"),
                )
            })?;
        if !repos.iter().any(|(id, _)| *id == repo_id) {
            repos.push((repo_id, identity_key));
        }
        for raw in [root_path, canonical_root, display_root] {
            if !raw.trim().is_empty() {
                lookup.insert(normalize_root(&raw), repo_id);
            }
        }
    }
    Ok(ProductionRepos { repos, lookup })
}

/// 路径规范化（仅用于 root 匹配）：统一分隔符、去尾部分隔符、ASCII 小写
/// （Windows 大小写不敏感；Linux 下 normalize 后仍能自匹配）。
fn normalize_root(raw: &str) -> String {
    let unified = raw.trim().replace('\\', "/");
    let trimmed = unified.trim_end_matches('/');
    trimmed.to_ascii_lowercase()
}

// ============================================
// 旧库符号数
// ============================================

/// 旧库登记的全部 workspace root（规范化后）。用于区分「有基线但 0 符号」
/// 与「完全无旧登记」。
fn legacy_workspace_roots(legacy: &Connection) -> Result<Vec<String>, ReindexCompareError> {
    let mut stmt = legacy
        .prepare("SELECT root_path FROM workspaces")
        .map_err(|err| {
            ReindexCompareError::new(
                E_REINDEX_COMPARE_LEGACY_UNREADABLE,
                format!("读取旧库 workspace root 失败: {err}"),
            )
        })?;
    let rows = stmt
        .query_map([], |row| row.get::<_, String>(0))
        .map_err(|err| {
            ReindexCompareError::new(
                E_REINDEX_COMPARE_LEGACY_UNREADABLE,
                format!("读取旧库 workspace root 失败: {err}"),
            )
        })?;
    let mut roots = Vec::new();
    for row in rows {
        let raw = row.map_err(|err| {
            ReindexCompareError::new(
                E_REINDEX_COMPARE_LEGACY_UNREADABLE,
                format!("读取旧库 workspace root 行失败: {err}"),
            )
        })?;
        roots.push(normalize_root(&raw));
    }
    Ok(roots)
}

fn legacy_symbol_counts(legacy: &Connection) -> Result<HashMap<String, u64>, ReindexCompareError> {
    let mut stmt = legacy
        .prepare(
            "SELECT w.root_path, COUNT(*)
             FROM symbols s
             JOIN file_instances fi ON fi.id = s.file_instance_id
             JOIN workspaces w ON w.id = fi.workspace_id
             WHERE NOT (
                 fi.rel_path LIKE '/%'
                 OR fi.rel_path GLOB '[A-Za-z]:*'
                 OR substr(fi.rel_path, 1, 2) = char(92, 92)
             )
               AND instr(lower(replace(fi.rel_path, char(92), '/')), 'testcode/') = 0
               AND instr(lower(replace(w.root_path, char(92), '/')), 'testcode') = 0
             GROUP BY w.root_path",
        )
        .map_err(|err| {
            ReindexCompareError::new(
                E_REINDEX_COMPARE_LEGACY_UNREADABLE,
                format!("读取旧库符号数失败: {err}"),
            )
        })?;
    let rows = stmt
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
        })
        .map_err(|err| {
            ReindexCompareError::new(
                E_REINDEX_COMPARE_LEGACY_UNREADABLE,
                format!("读取旧库符号数失败: {err}"),
            )
        })?;

    let mut counts: HashMap<String, u64> = HashMap::new();
    for row in rows {
        let (root, count) = row.map_err(|err| {
            ReindexCompareError::new(
                E_REINDEX_COMPARE_LEGACY_UNREADABLE,
                format!("读取旧库符号数行失败: {err}"),
            )
        })?;
        *counts.entry(normalize_root(&root)).or_insert(0) += count.max(0) as u64;
    }
    Ok(counts)
}

// ============================================
// 新图库符号数
// ============================================

fn graph_symbol_counts(graph: &Connection) -> Result<HashMap<i64, u64>, ReindexCompareError> {
    // 每个 repo 取最新 snapshot；每个 blob 只取最新一条 ok parse（解析器指纹
    // 升级会留下多条 parse，重复计数会虚增符号数）。
    let mut stmt = graph
        .prepare(
            "SELECT snap.repo_id, COUNT(*)
             FROM snapshots snap
             JOIN snapshot_entries e ON e.snapshot_id = snap.snapshot_id
             JOIN paths p ON p.path_id = e.path_id
             JOIN blob_parses bp ON bp.blob_id = e.blob_id
                 AND bp.status = 'ok'
                 AND bp.parse_id = (
                     SELECT MAX(x.parse_id) FROM blob_parses x
                     WHERE x.blob_id = e.blob_id AND x.status = 'ok'
                 )
             JOIN blob_symbols bs ON bs.parse_id = bp.parse_id
             WHERE snap.snapshot_id = (
                 SELECT MAX(s2.snapshot_id) FROM snapshots s2
                 WHERE s2.repo_id = snap.repo_id
             )
               AND instr(lower(replace(p.rel_path, char(92), '/')), 'testcode/') = 0
             GROUP BY snap.repo_id",
        )
        .map_err(|err| {
            ReindexCompareError::new(
                E_REINDEX_COMPARE_GRAPH_UNREADABLE,
                format!("读取图库符号数失败: {err}"),
            )
        })?;
    let rows = stmt
        .query_map([], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)))
        .map_err(|err| {
            ReindexCompareError::new(
                E_REINDEX_COMPARE_GRAPH_UNREADABLE,
                format!("读取图库符号数失败: {err}"),
            )
        })?;

    let mut counts: HashMap<i64, u64> = HashMap::new();
    for row in rows {
        let (repo_id, count) = row.map_err(|err| {
            ReindexCompareError::new(
                E_REINDEX_COMPARE_GRAPH_UNREADABLE,
                format!("读取图库符号数行失败: {err}"),
            )
        })?;
        *counts.entry(repo_id).or_insert(0) += count.max(0) as u64;
    }
    Ok(counts)
}

// ============================================
// Layer_H 迁移计数比对
// ============================================

/// 对照 16.1 迁移报告核对每张 H 表的计数（Req 15.5）。
///
/// `legacy_rows` 独立重新 `COUNT(*)`，避免直接信任迁移时的快照计数。
pub fn compare_h_layer_counts(
    legacy: &Connection,
    report: &HLayerMigrationReport,
) -> Result<Vec<HLayerCountComparison>, ReindexCompareError> {
    let mut out = Vec::with_capacity(report.tables.len());
    for table in &report.tables {
        let legacy_rows = count_table(legacy, &table.table)?;
        let matched = legacy_rows == table.inserted_rows + table.skipped_rows
            && table.target_rows_after >= legacy_rows;
        out.push(HLayerCountComparison {
            table: table.table.clone(),
            legacy_rows,
            inserted_rows: table.inserted_rows,
            skipped_rows: table.skipped_rows,
            target_rows: table.target_rows_after,
            matched,
        });
    }
    Ok(out)
}

fn count_table(conn: &Connection, table: &str) -> Result<u64, ReindexCompareError> {
    let count: i64 = conn
        .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
            row.get(0)
        })
        .map_err(|err| {
            ReindexCompareError::new(
                E_REINDEX_COMPARE_LEGACY_UNREADABLE,
                format!("统计旧库表 {table} 行数失败: {err}"),
            )
        })?;
    Ok(count.max(0) as u64)
}

// ============================================
// 单元测试
// ============================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::daemon::governance_store::schema::create_governance_schema;
    use crate::daemon::graph_store::schema::ensure_graph_schema;
    use crate::daemon::migration::migrate_h_layer::migrate_h_layer;

    /// 旧库：最小符号三表 + H 层表
    fn legacy_db() -> Connection {
        let conn = Connection::open_in_memory().expect("内存旧库");
        conn.execute_batch(
            "CREATE TABLE workspaces (id INTEGER PRIMARY KEY, root_path TEXT NOT NULL);
             CREATE TABLE file_instances (
                 id INTEGER PRIMARY KEY,
                 workspace_id INTEGER NOT NULL,
                 rel_path TEXT NOT NULL,
                 abs_path TEXT NOT NULL DEFAULT ''
             );
             CREATE TABLE symbols (
                 id INTEGER PRIMARY KEY,
                 file_instance_id INTEGER NOT NULL,
                 symbol_hash TEXT NOT NULL
             );",
        )
        .expect("旧库符号表");
        ensure_graph_schema(&conn).expect("旧库 H 层表");
        conn
    }

    fn graph_db() -> Connection {
        let conn = Connection::open_in_memory().expect("内存图库");
        ensure_graph_schema(&conn).expect("图库 schema");
        conn
    }

    fn governance_db() -> Connection {
        let conn = Connection::open_in_memory().expect("内存治理库");
        create_governance_schema(&conn).expect("治理 schema");
        conn
    }

    fn insert_repo(conn: &Connection, repo_id: i64, key: &str, class: &str) {
        conn.execute(
            "INSERT INTO repos (repo_id, kind, identity_key, owner_key, data_class, created_at)
             VALUES (?1, 'plain', ?2, 'owner', ?3, 1.0)",
            rusqlite::params![repo_id, key, class],
        )
        .expect("插入 repo");
    }

    fn insert_workspace(conn: &Connection, id: i64, root: &str, repo_id: Option<i64>) {
        conn.execute(
            "INSERT INTO workspaces (id, name, root_path, canonical_root, display_root, created_at, repo_id)
             VALUES (?1, ?2, ?3, ?3, ?3, 1.0, ?4)",
            rusqlite::params![id, format!("ws-{id}"), root, repo_id],
        )
        .expect("插入 workspace");
    }

    fn insert_legacy_ws(conn: &Connection, id: i64, root: &str) {
        conn.execute(
            "INSERT INTO workspaces (id, root_path) VALUES (?1, ?2)",
            rusqlite::params![id, root],
        )
        .expect("旧库 workspace");
    }

    /// 旧库文件行 + 符号行（`symbols` 每行 1 个符号）
    fn insert_legacy_file(conn: &Connection, id: i64, ws: i64, rel_path: &str) {
        conn.execute(
            "INSERT INTO file_instances (id, workspace_id, rel_path, abs_path)
             VALUES (?1, ?2, ?3, ?3)",
            rusqlite::params![id, ws, rel_path],
        )
        .expect("旧库文件");
    }

    fn insert_symbols(conn: &Connection, file_id: i64, count: i64) {
        for i in 0..count {
            conn.execute(
                "INSERT INTO symbols (file_instance_id, symbol_hash)
                 VALUES (?1, ?2)",
                rusqlite::params![file_id, format!("h-{file_id}-{i}")],
            )
            .expect("旧库符号");
        }
    }

    /// 图库：一次 snapshot + 指定路径的 parse 与符号
    fn insert_graph_snapshot(
        graph: &Connection,
        repo_id: i64,
        snapshot_id: i64,
        files: &[(&str, i64)],
    ) {
        graph
            .execute(
                "INSERT INTO snapshots (snapshot_id, repo_id, tree_sha, manifest_hash, ignore_rules_hash, created_at)
                 VALUES (?1, ?2, ?3, 'm', 'r1', 1.0)",
                rusqlite::params![snapshot_id, repo_id, format!("tree-{snapshot_id}")],
            )
            .expect("snapshot");
        for (idx, (rel_path, symbol_count)) in files.iter().enumerate() {
            let path_id = graph
                .query_row(
                    "SELECT path_id FROM paths WHERE rel_path = ?1",
                    [rel_path],
                    |r| r.get::<_, i64>(0),
                )
                .ok()
                .unwrap_or_else(|| {
                    graph
                        .execute("INSERT INTO paths (rel_path) VALUES (?1)", [rel_path])
                        .expect("path");
                    graph.last_insert_rowid()
                });
            let blob_id = snapshot_id * 100 + idx as i64;
            graph
                .execute(
                    "INSERT INTO snapshot_entries (snapshot_id, path_id, blob_id, mode)
                     VALUES (?1, ?2, ?3, 33188)",
                    rusqlite::params![snapshot_id, path_id, blob_id],
                )
                .expect("snapshot_entry");
            let parse_id = graph
                .query_row(
                    "SELECT COALESCE(MAX(parse_id), 0) + 1 FROM blob_parses",
                    [],
                    |r| r.get::<_, i64>(0),
                )
                .expect("parse id");
            graph
                .execute(
                    "INSERT INTO blob_parses (parse_id, blob_id, language, parser_fingerprint, status)
                     VALUES (?1, ?2, 'rust', 'fp-1', 'ok')",
                    rusqlite::params![parse_id, blob_id],
                )
                .expect("blob_parse");
            for local in 0..*symbol_count {
                graph
                    .execute(
                        "INSERT INTO blob_symbols (parse_id, local_id, symbol_hash, name, local_qualified_name,
                            kind, visibility, start_line, end_line, start_col, end_col, signature, depth)
                         VALUES (?1, ?2, ?3, 's', 's', 'function', 'public', 1, 2, 0, 0, '', 0)",
                        rusqlite::params![parse_id, local, format!("sym-{blob_id}-{local}")],
                    )
                    .expect("blob_symbol");
            }
        }
    }

    /// 旧库过滤（绝对路径/testcode/未匹配 root）+ 多 workspace 汇总 + 阈值通过
    #[test]
    fn compares_production_repo_with_filters() {
        let legacy = legacy_db();
        insert_legacy_ws(&legacy, 1, "C:\\repo\\app");
        insert_legacy_ws(&legacy, 2, "C:\\repo\\app-alias");
        insert_legacy_ws(&legacy, 3, "C:\\bench\\testcode\\third");
        insert_legacy_ws(&legacy, 4, "C:\\unknown");
        // ws1：10 个相对路径符号 + 5 个绝对路径重复行（排除）+ 2 个 testcode 路径（排除）
        insert_legacy_file(&legacy, 10, 1, "src/a.rs");
        insert_symbols(&legacy, 10, 10);
        insert_legacy_file(&legacy, 11, 1, "C:\\repo\\app\\src\\a.rs");
        insert_symbols(&legacy, 11, 5);
        insert_legacy_file(&legacy, 12, 1, "testcode/vendor/b.c");
        insert_symbols(&legacy, 12, 2);
        // ws2：同一 repo 的别名登记，1 个符号
        insert_legacy_file(&legacy, 13, 2, "src/b.rs");
        insert_symbols(&legacy, 13, 1);
        // ws3：testcode 根（整根排除）
        insert_legacy_file(&legacy, 14, 3, "src/c.rs");
        insert_symbols(&legacy, 14, 4);
        // ws4：未匹配 production repo
        insert_legacy_file(&legacy, 15, 4, "src/d.rs");
        insert_symbols(&legacy, 15, 3);

        let governance = governance_db();
        insert_repo(&governance, 1, "repo-app", "production");
        insert_workspace(&governance, 1, "C:\\repo\\app", Some(1));
        insert_workspace(&governance, 2, "C:\\repo\\app-alias", Some(1));

        let graph = graph_db();
        insert_graph_snapshot(&graph, 1, 1, &[("src/a.rs", 10), ("src/b.rs", 1)]);

        let report = compare_reindexed_symbols(
            &legacy,
            &graph,
            &governance,
            &ReindexCompareOptions::default(),
        )
        .expect("比对成功");
        assert_eq!(report.repos.len(), 1);
        let repo = &report.repos[0];
        assert_eq!(repo.repo_id, 1);
        assert_eq!(repo.legacy_symbols, 11, "绝对路径/testcode 行必须排除");
        assert_eq!(repo.graph_symbols, 11);
        assert_eq!(repo.status, ComparisonStatus::WithinTolerance);
        assert!(report.within_tolerance());
        assert_eq!(
            report.unmatched_legacy_roots,
            vec![
                "c:/bench/testcode/third".to_string(),
                "c:/unknown".to_string()
            ]
        );
    }

    /// 1% 阈值边界：偏差恰好 1% 通过，超过 1% 失败
    #[test]
    fn tolerance_boundary_is_inclusive() {
        let legacy = legacy_db();
        insert_legacy_ws(&legacy, 1, "/repo/app");
        insert_legacy_file(&legacy, 10, 1, "src/a.rs");
        insert_symbols(&legacy, 10, 100);
        let governance = governance_db();
        insert_repo(&governance, 1, "repo-app", "production");
        insert_workspace(&governance, 1, "/repo/app", Some(1));

        let pass_graph = graph_db();
        insert_graph_snapshot(&pass_graph, 1, 1, &[("src/a.rs", 99)]);
        let pass = compare_reindexed_symbols(
            &legacy,
            &pass_graph,
            &governance,
            &ReindexCompareOptions::default(),
        )
        .expect("比对");
        assert!(pass.within_tolerance(), "99/100 偏差 1% 必须通过");

        let fail_graph = graph_db();
        insert_graph_snapshot(&fail_graph, 1, 1, &[("src/a.rs", 98)]);
        let fail = compare_reindexed_symbols(
            &legacy,
            &fail_graph,
            &governance,
            &ReindexCompareOptions::default(),
        )
        .expect("比对");
        assert!(!fail.within_tolerance(), "98/100 偏差 2% 必须失败");
        assert_eq!(fail.exceeded().len(), 1);
    }

    /// 逐路径口径（2026-12-04 用户授权）：历史已删除文件（仅旧库）与新增文件
    /// （仅图库）不参与偏差，只用同一相对路径比较符号数。
    #[test]
    fn single_sided_paths_do_not_affect_deviation() {
        let legacy = legacy_db();
        insert_legacy_ws(&legacy, 1, "/repo/app");
        insert_legacy_file(&legacy, 10, 1, "src/a.rs");
        insert_legacy_file(&legacy, 11, 1, "src/deleted.rs");
        insert_symbols(&legacy, 10, 10);
        insert_symbols(&legacy, 11, 400);
        let governance = governance_db();
        insert_repo(&governance, 1, "repo-app", "production");
        insert_workspace(&governance, 1, "/repo/app", Some(1));

        let graph = graph_db();
        insert_graph_snapshot(&graph, 1, 1, &[("src/a.rs", 10), ("src/new.rs", 50)]);

        let report = compare_reindexed_symbols(
            &legacy,
            &graph,
            &governance,
            &ReindexCompareOptions::default(),
        )
        .expect("比对");
        let repo = report.repos.iter().find(|r| r.repo_id == 1).expect("repo1");
        assert_eq!(repo.status, ComparisonStatus::WithinTolerance);
        assert_eq!(repo.compared_paths, 1);
        assert_eq!(repo.legacy_symbols, 10);
        assert_eq!(repo.graph_symbols, 10);
        assert_eq!(repo.legacy_only_paths, 1);
        assert_eq!(repo.graph_only_paths, 1);
        // 全量披露仍保留历史累积与新增
        assert_eq!(repo.legacy_total_symbols, 410);
        assert_eq!(repo.graph_total_symbols, 60);
    }

    /// 无旧基线不阻塞；旧库 0 而图库 >0 必须失败
    #[test]
    fn no_baseline_is_not_counted_but_zero_vs_positive_fails() {
        let legacy = legacy_db();
        insert_legacy_ws(&legacy, 1, "/repo/empty");
        insert_legacy_file(&legacy, 10, 1, "src/empty.rs");
        let governance = governance_db();
        insert_repo(&governance, 1, "repo-empty", "production");
        insert_workspace(&governance, 1, "/repo/empty", Some(1));
        insert_repo(&governance, 2, "repo-new", "production");
        insert_workspace(&governance, 2, "/repo/new", Some(2));

        let graph = graph_db();
        insert_graph_snapshot(&graph, 1, 1, &[("src/empty.rs", 2)]);
        insert_graph_snapshot(&graph, 2, 2, &[("src/new.rs", 3)]);

        let report = compare_reindexed_symbols(
            &legacy,
            &graph,
            &governance,
            &ReindexCompareOptions::default(),
        )
        .expect("比对");
        let repo_empty = report.repos.iter().find(|r| r.repo_id == 1).expect("repo1");
        assert_eq!(repo_empty.status, ComparisonStatus::Exceeded);
        let repo_new = report.repos.iter().find(|r| r.repo_id == 2).expect("repo2");
        assert_eq!(repo_new.status, ComparisonStatus::NoLegacyBaseline);
        assert_eq!(report.without_baseline().len(), 1);
    }

    /// 图库取最新 snapshot；非 ok parse 与 testcode 路径不计
    #[test]
    fn graph_counts_use_latest_snapshot_and_ok_parses() {
        let legacy = legacy_db();
        insert_legacy_ws(&legacy, 1, "/repo/app");
        insert_legacy_file(&legacy, 10, 1, "src/a.rs");
        insert_symbols(&legacy, 10, 5);
        let governance = governance_db();
        insert_repo(&governance, 1, "repo-app", "production");
        insert_workspace(&governance, 1, "/repo/app", Some(1));

        let graph = graph_db();
        // 旧 snapshot：3 个符号（不得计入）
        insert_graph_snapshot(&graph, 1, 1, &[("src/a.rs", 3)]);
        // 新 snapshot：5 个符号 + testcode 1 个（排除）
        insert_graph_snapshot(&graph, 1, 2, &[("src/a.rs", 5), ("testcode/x.rs", 1)]);
        // failed parse 的符号不计
        graph
            .execute(
                "INSERT INTO blob_parses (blob_id, language, parser_fingerprint, status)
                 VALUES (999, 'rust', 'fp-1', 'failed')",
                [],
            )
            .expect("failed parse");
        let failed_parse_id = graph.last_insert_rowid();
        graph
            .execute(
                "INSERT INTO blob_symbols (parse_id, local_id, symbol_hash, name, local_qualified_name,
                    kind, visibility, start_line, end_line, start_col, end_col, signature, depth)
                 VALUES (?1, 0, 'fail-1', 's', 's', 'function', 'public', 1, 2, 0, 0, '', 0)",
                rusqlite::params![failed_parse_id],
            )
            .expect("failed symbol");

        let report = compare_reindexed_symbols(
            &legacy,
            &graph,
            &governance,
            &ReindexCompareOptions::default(),
        )
        .expect("比对");
        assert_eq!(report.repos[0].graph_symbols, 5);
        assert!(report.within_tolerance());
    }

    /// Layer_H 计数一致性：迁移后 matched；旧库新增行后检出漂移
    #[test]
    fn h_layer_counts_detect_drift() {
        let legacy = legacy_db();
        legacy
            .execute_batch(
                "INSERT INTO comments (symbol_hash, content, created_at) VALUES ('h1', 'c1', 1.0);
                 INSERT INTO comments (symbol_hash, content, created_at) VALUES ('h2', 'c2', 2.0);",
            )
            .expect("旧库 H 行");
        let mut graph = graph_db();
        let report = migrate_h_layer(&legacy, &mut graph).expect("迁移");
        let compared = compare_h_layer_counts(&legacy, &report).expect("比对");
        let comments = compared
            .iter()
            .find(|c| c.table == "comments")
            .expect("comments 行");
        assert!(comments.matched);
        assert_eq!(comments.legacy_rows, 2);
        assert_eq!(comments.inserted_rows, 2);

        legacy
            .execute(
                "INSERT INTO comments (symbol_hash, content, created_at) VALUES ('h3', 'c3', 3.0)",
                [],
            )
            .expect("漂移行");
        let drift = compare_h_layer_counts(&legacy, &report).expect("比对");
        let comments = drift
            .iter()
            .find(|c| c.table == "comments")
            .expect("comments 行");
        assert!(!comments.matched, "旧库新增行必须检出计数漂移");
    }

    /// 路径入口：三库齐全时可只读比对
    #[test]
    fn from_paths_roundtrip() {
        let dir = tempfile::tempdir().expect("临时目录");
        let legacy_path = dir.path().join("callwarden.db");
        let graph_path = dir.path().join("graph.db");
        let governance_path = dir.path().join("governance.db");
        {
            let legacy = Connection::open(&legacy_path).expect("建旧库");
            legacy
                .execute_batch(
                    "CREATE TABLE workspaces (id INTEGER PRIMARY KEY, root_path TEXT NOT NULL);
                     CREATE TABLE file_instances (id INTEGER PRIMARY KEY, workspace_id INTEGER NOT NULL,
                         rel_path TEXT NOT NULL, abs_path TEXT NOT NULL DEFAULT '');
                     CREATE TABLE symbols (id INTEGER PRIMARY KEY, file_instance_id INTEGER NOT NULL,
                         symbol_hash TEXT NOT NULL);
                     INSERT INTO workspaces (id, root_path) VALUES (1, '/repo/app');
                     INSERT INTO file_instances (id, workspace_id, rel_path, abs_path)
                         VALUES (10, 1, 'src/a.rs', 'src/a.rs');
                     INSERT INTO symbols (file_instance_id, symbol_hash) VALUES (10, 'h1');
                     INSERT INTO symbols (file_instance_id, symbol_hash) VALUES (10, 'h2');",
                )
                .expect("旧库数据");
        }
        {
            let graph = Connection::open(&graph_path).expect("建图库");
            ensure_graph_schema(&graph).expect("图库 schema");
            insert_graph_snapshot(&graph, 1, 1, &[("src/a.rs", 2)]);
        }
        {
            let governance = Connection::open(&governance_path).expect("建治理库");
            create_governance_schema(&governance).expect("治理 schema");
            insert_repo(&governance, 1, "repo-app", "production");
            insert_workspace(&governance, 1, "/repo/app", Some(1));
        }

        let report = compare_from_paths(
            &legacy_path,
            &graph_path,
            &governance_path,
            &ReindexCompareOptions::default(),
        )
        .expect("路径比对");
        assert_eq!(report.repos.len(), 1);
        assert_eq!(report.repos[0].legacy_symbols, 2);
        assert_eq!(report.repos[0].graph_symbols, 2);
        assert!(report.within_tolerance());
    }
}
