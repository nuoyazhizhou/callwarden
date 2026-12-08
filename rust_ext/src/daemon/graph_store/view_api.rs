//! view_api —— K-native 只读视图 API（切库规划 §5 CG-A0）。
//!
//! 给定 `(workspace_id, base_snapshot_id, scope_prefix)`，返回按 `rel_path`
//! 升序的文件条目：`{rel_path, path_id, blob_id, parses:[{parse_id, language,
//! status}]}`，即把 `paths → snapshot_entries/overlay_entries → blobs →
//! blob_parses` 这条 K-native 链一次走通，供后续 CG-A1/A2/A3 切面复用。
//!
//! 组成方式（不重复实现既有视图）：
//! 1. `workspace_view::files_of` 给出 base snapshot ⊕ overlay 的
//!    `(rel_path, blob_id)` 集合；
//! 2. `paths.rel_path` 全局唯一（`schema.rs:120-123`）⇒ 按 rel_path 批量反查
//!    `path_id`；
//! 3. 按 `blob_id` 批量查 `blob_parses`（同 blob 多语言可有多行）。
//!
//! ## 边界（本卡冻结约束）
//!
//! - **不新增表、不写任何表**：本模块纯只读，等价于 `files_of` 的只读语义；
//! - **不改任何现有查询调用点**：只提供新 API，接线在 CG-A1/A2/A3；
//! - **fail-closed**：`base snapshot` 不存在 / `scope_prefix` 非法由
//!   `files_of` 报错；`paths` 反查缺失时同样报错（不静默丢弃条目）。
//!
//! ## 决策披露
//!
//! 1. **不返回 `local_id` / 符号行**：符号读取属 CG-A1 范围，本卡只到
//!    `parse_id` 粒度（规划 §5 表 A0 验收口径）；
//! 2. **`parses` 含全部 status**：`ok`/`failed`/`skipped_too_large` 一并返回，
//!    由消费方按需过滤——避免在视图层隐藏"解析失败"这一事实（Req 6.6 可观测性）；
//! 3. **批量 SQL 分块**：`IN (...)` 占位符按 [`SQL_CHUNK`] 切块，避免超 SQLite
//!    变量上限（大 workspace 数千文件时必需）。

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use rusqlite::{params, params_from_iter, Connection, OptionalExtension};
use serde_json::{json, Value};

use crate::impact::CodeLayerEntry;

use super::blob_store::{BlobStore, BlobSymbol};
use super::workspace_view::{self, WorkspaceViewError};

/// view_api 自身失败（SQL / 内部不变量）。
pub const E_VIEW_API_FAILED: &str = "E_VIEW_API_FAILED";

/// 单次 `IN (...)` 的最大占位符数量（远低于 SQLite 变量上限）。
const SQL_CHUNK: usize = 500;

/// 查询结果行数上限（与 `query_compat_handlers::MAX_RESULT_ROWS` 同值，
/// CG-B3 五族的 limit 口径对齐）。
const MAX_QUERY_ROWS: i64 = 500;

// ============================================
// 错误
// ============================================

/// view_api 失败：稳定错误码 + 人读消息。
///
/// 来自 `workspace_view` 的错误保留其原始错误码（如
/// `E_WORKSPACE_VIEW_FAILED`），以便调用侧按既有口径分支。
#[derive(Debug, thiserror::Error)]
#[error("{code}: {message}")]
pub struct ViewApiError {
    /// 稳定错误码
    pub code: String,
    /// 人读信息
    pub message: String,
}

impl From<WorkspaceViewError> for ViewApiError {
    fn from(e: WorkspaceViewError) -> Self {
        Self {
            code: e.code,
            message: e.message,
        }
    }
}

fn api_err(message: String) -> ViewApiError {
    ViewApiError {
        code: E_VIEW_API_FAILED.to_string(),
        message,
    }
}

fn sql_err(e: rusqlite::Error) -> ViewApiError {
    ViewApiError {
        code: E_VIEW_API_FAILED.to_string(),
        message: format!("view_api SQL 失败: {e}"),
    }
}

// ============================================
// 符号身份（cutover-plan §9 决策 4）
// ============================================

/// 对外符号定位器：`locator{path,start_line,end_line}`。
///
/// `path` 为 POSIX 相对路径（legacy `rel_path`），行号 1-based 闭区间。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SymbolLocator {
    /// 相对路径（POSIX）
    pub path: String,
    /// 起始行（1-based）
    pub start_line: i64,
    /// 结束行（含）
    pub end_line: i64,
}

impl SymbolLocator {
    pub fn new(path: impl Into<String>, start_line: i64, end_line: i64) -> Self {
        Self {
            path: path.into(),
            start_line,
            end_line,
        }
    }

    pub fn to_json(&self) -> Value {
        json!({
            "path": self.path,
            "start_line": self.start_line,
            "end_line": self.end_line,
        })
    }
}

/// 对外符号身份：`symbol_id` 值恒等于 `symbol_hash`（64-hex sha256 内容哈希）。
///
/// 决策 4 口径：
/// - `symbol_hash` 是**内容寻址**（`sha256(符号正文)`），同一 snapshot 内稳定但
///   不保证唯一（同正文不同位置会重值）；
/// - 唯一身份 = `(symbol_id, locator)`；
/// - 跨 snapshot：正文不变 ⇒ `symbol_id` 不变，正文变更 ⇒ `symbol_id` 变更，
///   `locator` 随文件移动/行号漂移变化；
/// - 内部身份 `(parse_id, local_id)` 不下发（本结构不含该字段）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SymbolIdentity {
    /// 对外稳定身份（= `symbol_hash`，字段名保留 1 个版本 deprecation）
    pub symbol_id: String,
    /// 内容哈希（64-hex sha256）
    pub symbol_hash: String,
    /// 定位器
    pub locator: SymbolLocator,
}

impl SymbolIdentity {
    pub fn new(symbol_hash: impl Into<String>, locator: SymbolLocator) -> Self {
        let symbol_hash = symbol_hash.into();
        Self {
            symbol_id: symbol_hash.clone(),
            symbol_hash,
            locator,
        }
    }

    /// 唯一序列化点：只输出 `symbol_id`/`symbol_hash`/`locator` 三键，
    /// 不含任何内部 identity 字段。
    pub fn to_json(&self) -> Value {
        json!({
            "symbol_id": self.symbol_id,
            "symbol_hash": self.symbol_hash,
            "locator": self.locator.to_json(),
        })
    }
}

// ============================================
// 数据结构
// ============================================

/// 某 blob 的一个解析产物（`blob_parses` 一行）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedBlob {
    /// `blob_parses.parse_id`
    pub parse_id: i64,
    /// 解析语言（`blob_parses.language`）
    pub language: String,
    /// `ok` / `failed` / `skipped_too_large`（随行返回，不隐藏失败事实）
    pub status: String,
}

/// 视图条目：一个 `rel_path` 在给定 workspace/snapshot 下的当前 blob 与解析集。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ViewFileEntry {
    /// 仓库相对路径（POSIX，升序输出）
    pub rel_path: String,
    /// `paths.path_id`（rel_path 全局唯一）
    pub path_id: i64,
    /// base ⊕ overlay 合并后的最终 blob
    pub blob_id: i64,
    /// 该 blob 的全部 parse（按 `parse_id` 升序；可能为空 = 尚未解析）
    pub parses: Vec<ParsedBlob>,
}

// ============================================
// 主入口
// ============================================

/// 生成 `IN (?,?,..)` 占位符串。
fn placeholders(n: usize) -> String {
    (0..n).map(|_| "?").collect::<Vec<_>>().join(",")
}

/// 按 chunk 批量执行 `SELECT rel_path, path_id FROM paths WHERE rel_path IN (..)`。
fn load_path_ids(
    conn: &Connection,
    rel_paths: &[&str],
) -> Result<HashMap<String, i64>, ViewApiError> {
    let mut map = HashMap::with_capacity(rel_paths.len());
    for chunk in rel_paths.chunks(SQL_CHUNK) {
        let sql = format!(
            "SELECT rel_path, path_id FROM paths WHERE rel_path IN ({})",
            placeholders(chunk.len())
        );
        let mut stmt = conn.prepare(&sql).map_err(sql_err)?;
        let rows = stmt
            .query_map(params_from_iter(chunk.iter()), |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
            })
            .map_err(sql_err)?;
        for row in rows {
            let (rel_path, path_id) = row.map_err(sql_err)?;
            map.insert(rel_path, path_id);
        }
    }
    Ok(map)
}

/// 按 chunk 批量执行 `SELECT blob_id, parse_id, language, status FROM blob_parses`。
fn load_parses(
    conn: &Connection,
    blob_ids: &[i64],
) -> Result<HashMap<i64, Vec<ParsedBlob>>, ViewApiError> {
    let mut map: HashMap<i64, Vec<ParsedBlob>> = HashMap::with_capacity(blob_ids.len());
    for chunk in blob_ids.chunks(SQL_CHUNK) {
        let sql = format!(
            "SELECT blob_id, parse_id, language, status FROM blob_parses
             WHERE blob_id IN ({}) ORDER BY blob_id, parse_id",
            placeholders(chunk.len())
        );
        let mut stmt = conn.prepare(&sql).map_err(sql_err)?;
        let rows = stmt
            .query_map(params_from_iter(chunk.iter()), |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    ParsedBlob {
                        parse_id: r.get::<_, i64>(1)?,
                        language: r.get::<_, String>(2)?,
                        status: r.get::<_, String>(3)?,
                    },
                ))
            })
            .map_err(sql_err)?;
        for row in rows {
            let (blob_id, parsed) = row.map_err(sql_err)?;
            map.entry(blob_id).or_default().push(parsed);
        }
    }
    Ok(map)
}

/// `view_files(workspace, base_snapshot, scope_prefix)`：K-native 只读视图。
///
/// - `workspace_id`：overlay 所属 checkout workspace 行 id；
/// - `base_snapshot_id`：基准 snapshot，`None` 表示只有 overlay（未索引）；
/// - `scope_prefix`：空串为整仓，非空为 POSIX 子目录前缀（无尾斜杠）。
///
/// 返回按 `rel_path` 升序的条目；空集合返回空 Vec（不报错）。
/// 纯只读：不写 snapshots / overlay_entries / blobs / blob_parses 任何行。
pub fn view_files(
    store: &BlobStore,
    workspace_id: i64,
    base_snapshot_id: Option<i64>,
    scope_prefix: &str,
) -> Result<Vec<ViewFileEntry>, ViewApiError> {
    let files = workspace_view::files_of(store, workspace_id, base_snapshot_id, scope_prefix)?;
    if files.is_empty() {
        return Ok(Vec::new());
    }

    let rel_paths: Vec<&str> = files.iter().map(|f| f.rel_path.as_str()).collect();
    let mut blob_ids: Vec<i64> = files.iter().map(|f| f.blob_id).collect();
    blob_ids.sort_unstable();
    blob_ids.dedup();

    let conn = store.conn().lock().expect("blob store 连接锁");
    let path_ids = load_path_ids(&conn, &rel_paths)?;
    let parses = load_parses(&conn, &blob_ids)?;
    drop(conn);

    let mut out = Vec::with_capacity(files.len());
    for f in files {
        // fail-closed：files_of 的 rel_path 来自 paths 表，缺失即内部不变量被破坏
        let path_id = *path_ids
            .get(&f.rel_path)
            .ok_or_else(|| api_err(format!("paths 中缺少 rel_path: {}", f.rel_path)))?;
        let mut entry_parses = parses.get(&f.blob_id).cloned().unwrap_or_default();
        entry_parses.sort_by_key(|p| p.parse_id);
        out.push(ViewFileEntry {
            rel_path: f.rel_path,
            path_id,
            blob_id: f.blob_id,
            parses: entry_parses,
        });
    }
    Ok(out)
}

// ============================================
// CG-A1：单文件符号读取（query.file 切面数据源）
// ============================================

/// `file_symbols` 输出行：`blob_symbols` 一行 + 旧 RPC 兼容字段所需的最小集。
///
/// `snapshot_state.rs` 的 query.file 切面把它映射为与旧
/// `query_local_file_symbols` 同构的 JSON（字段名一致；`id` 用 parse 内
/// `local_id`、`file_instance_id` 填 0——K 层无旧库数值 id，属已披露的
/// 口径变化，对拍口径为 name/kind/start_line/end_line）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ViewFileSymbol {
    /// `blob_symbols.local_id`（parse 内稳定）
    pub local_id: i64,
    /// `blob_symbols.symbol_hash`
    pub symbol_hash: String,
    /// 短名
    pub name: String,
    /// 符号种类（fn/struct/…）
    pub kind: String,
    /// 可见性（K 层 NOT NULL）
    pub visibility: String,
    /// 起始行（1-based）
    pub start_line: i64,
    /// 结束行（含）
    pub end_line: i64,
    /// 起始列
    pub start_col: i64,
    /// 结束列
    pub end_col: i64,
    /// 签名文本（K 层 NOT NULL，可能为空串）
    pub signature: String,
    /// parse 内限定名
    pub local_qualified_name: String,
    /// 词法嵌套深度
    pub depth: i64,
}

impl ViewFileSymbol {
    /// 对外身份（决策 4）：`symbol_id`=`symbol_hash` + `locator{path, lines}`。
    pub fn identity(&self, rel_path: &str) -> SymbolIdentity {
        SymbolIdentity::new(
            self.symbol_hash.clone(),
            SymbolLocator::new(rel_path, self.start_line, self.end_line),
        )
    }
}

/// rel_path 防御性校验：POSIX 相对路径、无尾斜杠、不含空段/`.`/`..`。
/// 非法输入由调用侧回落旧读路径（返回 false）。
fn is_valid_rel_path(rel_path: &str) -> bool {
    !rel_path.is_empty()
        && !rel_path.starts_with('/')
        && !rel_path.ends_with('/')
        && !rel_path.contains('\\')
        && rel_path
            .split('/')
            .all(|seg| !seg.is_empty() && seg != "." && seg != "..")
}

/// `rel_path` 是否落在 `scope_prefix` 范围内（`scope` 为空 = 整仓）。
fn path_within_scope(rel_path: &str, scope_prefix: &str) -> bool {
    scope_prefix.is_empty()
        || rel_path == scope_prefix
        || rel_path.starts_with(&format!("{scope_prefix}/"))
}

/// 单文件视图条目：在 `view_files` 基础上按 `rel_path` 精确定位。
///
/// 先校验 `rel_path` 落在 `scope_prefix`（workspace 范围）内；再用
/// `rel_path` 的父目录作为 `scope_prefix` 缩小合并集合（父目录不深于
/// workspace 范围时退回 scope 本身），避免全量列举大 workspace。
/// 找不到返回 `Ok(None)`。
pub fn view_file_entry(
    store: &BlobStore,
    workspace_id: i64,
    base_snapshot_id: Option<i64>,
    scope_prefix: &str,
    rel_path: &str,
) -> Result<Option<ViewFileEntry>, ViewApiError> {
    if !is_valid_rel_path(rel_path) {
        return Ok(None);
    }
    if !path_within_scope(rel_path, scope_prefix) {
        return Ok(None);
    }
    let parent = rel_path.rfind('/').map(|idx| &rel_path[..idx]);
    let prefix = match parent {
        Some(p)
            if !p.is_empty()
                && (scope_prefix.is_empty() || p.starts_with(&format!("{scope_prefix}/"))) =>
        {
            p
        }
        _ => scope_prefix,
    };
    let files = view_files(store, workspace_id, base_snapshot_id, prefix)?;
    Ok(files.into_iter().find(|e| e.rel_path == rel_path))
}

/// `file_symbols(workspace, base_snapshot, scope_prefix, rel_path)`：
/// K 层单文件符号读取。
///
/// 链路：`view_file_entry` → 选该 blob 的 `status='ok'` parse（多个时取
/// 最小 `parse_id`，确定性）→ `BlobStore::symbols_of` → 按
/// `(start_line, start_col)` 升序（与旧 `ORDER BY s.start_line` 对齐）。
///
/// 返回 `None` 的情形（调用侧回落旧读路径）：路径不存在于 workspace
/// 视图、落在 scope 外、blob 尚无成功 parse（未解析 / failed /
/// skipped_too_large）。
pub fn file_symbols(
    store: &BlobStore,
    workspace_id: i64,
    base_snapshot_id: Option<i64>,
    scope_prefix: &str,
    rel_path: &str,
) -> Result<Option<Vec<ViewFileSymbol>>, ViewApiError> {
    let entry = match view_file_entry(store, workspace_id, base_snapshot_id, scope_prefix, rel_path)? {
        Some(entry) => entry,
        None => return Ok(None),
    };
    let parse_id = entry
        .parses
        .iter()
        .filter(|p| p.status == "ok")
        .map(|p| p.parse_id)
        .min();
    let parse_id = match parse_id {
        Some(parse_id) => parse_id,
        None => return Ok(None),
    };
    let rows = store
        .symbols_of(parse_id)
        .map_err(|e| ViewApiError { code: e.code, message: e.message })?;
    let mut symbols: Vec<ViewFileSymbol> = rows
        .into_iter()
        .map(|s| ViewFileSymbol {
            local_id: s.local_id,
            symbol_hash: s.symbol_hash,
            name: s.name,
            kind: s.kind,
            visibility: s.visibility,
            start_line: s.start_line,
            end_line: s.end_line,
            start_col: s.start_col,
            end_col: s.end_col,
            signature: s.signature,
            local_qualified_name: s.local_qualified_name,
            depth: s.depth,
        })
        .collect();
    symbols.sort_by_key(|s| (s.start_line, s.start_col));
    Ok(Some(symbols))
}

/// 1 版本 deprecation 期兼容反查：由旧载荷的 `locator` 求新 `symbol_id`。
///
/// 决策 4 规定「兼容层读旧值时按 `locator` 反查」。旧值可能是 legacy 数值
/// `symbols.id` 或 legacy 16-hex `content_hash`，两者与 K 层 64-hex
/// `symbol_hash` 均不同源，**不得等值比较**；因此只按
/// `(rel_path, start_line, end_line)` 精确匹配定位 K 层符号。
///
/// 多候选（同文件同行范围的重复符号）按 `local_id` 最小确定性选取；
/// 路径不可解析 / 行范围无命中返回 `Ok(None)`（调用侧保持旧值或回落 legacy）。
pub fn resolve_symbol_hash_by_locator(
    store: &BlobStore,
    workspace_id: i64,
    base_snapshot_id: Option<i64>,
    scope_prefix: &str,
    rel_path: &str,
    start_line: i64,
    end_line: i64,
) -> Result<Option<String>, ViewApiError> {
    let Some(symbols) = file_symbols(
        store,
        workspace_id,
        base_snapshot_id,
        scope_prefix,
        rel_path,
    )?
    else {
        return Ok(None);
    };
    let mut hits: Vec<&ViewFileSymbol> = symbols
        .iter()
        .filter(|s| s.start_line == start_line && s.end_line == end_line)
        .collect();
    hits.sort_by_key(|s| s.local_id);
    Ok(hits.first().map(|s| s.symbol_hash.clone()))
}

// ============================================
// CG-A2：单文件 raw_calls 读取（K 层读路径补建）
// ============================================

/// `raw_calls` 输出行：`blob_raw_calls` 一行。
///
/// 规划稿（cutover-plan §5）声称 `query.raw_calls` RPC 存在，但实测
/// daemon dispatch / MCP / Python 全链路均无该路由——属规划事实错误，
/// 已在 CG-A2 report 披露。本读取按任务卡预判分支补建为 K 层读路径，
/// 供后续 RPC/E 组接线复用（无既有 RPC 对拍要求，验收为单测全绿）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ViewRawCall {
    /// 调用方符号的 parse 内 `local_id`（未解析调用方为 `None`）
    pub caller_local_id: Option<i64>,
    /// 被调方文本（未解析态，保留原文）
    pub callee_text: String,
    /// 调用发生行（1-based）
    pub call_line: i64,
    /// 同行内序号
    pub call_ordinal: i64,
}

/// `raw_calls(workspace, base_snapshot, scope_prefix, rel_path)`：
/// K 层单文件 raw_calls 读取。
///
/// 链路与 `file_symbols` 同构：`view_file_entry` → 选该 blob 的
/// `status='ok'` parse（多个时取最小 `parse_id`）→ `BlobStore::raw_calls_of`
/// （已按 `(call_line, call_ordinal)` 升序）。
///
/// 返回 `None` 的情形（与 `file_symbols` 一致）：路径不存在于 workspace
/// 视图、落在 scope 外、blob 尚无成功 parse。
pub fn raw_calls(
    store: &BlobStore,
    workspace_id: i64,
    base_snapshot_id: Option<i64>,
    scope_prefix: &str,
    rel_path: &str,
) -> Result<Option<Vec<ViewRawCall>>, ViewApiError> {
    let entry = match view_file_entry(store, workspace_id, base_snapshot_id, scope_prefix, rel_path)? {
        Some(entry) => entry,
        None => return Ok(None),
    };
    let parse_id = entry
        .parses
        .iter()
        .filter(|p| p.status == "ok")
        .map(|p| p.parse_id)
        .min();
    let parse_id = match parse_id {
        Some(parse_id) => parse_id,
        None => return Ok(None),
    };
    let rows = store
        .raw_calls_of(parse_id)
        .map_err(|e| ViewApiError { code: e.code, message: e.message })?;
    let calls = rows
        .into_iter()
        .map(|c| ViewRawCall {
            caller_local_id: c.caller_local_id,
            callee_text: c.callee_text,
            call_line: c.call_line,
            call_ordinal: c.call_ordinal,
        })
        .collect();
    Ok(Some(calls))
}

// ============================================
// CG-B1：版本化符号详情 / 调用查询（query.symbol / query.callers 数据源）
// ============================================

/// legacy 口径的 rel_path 去扩展名（`Path::with_extension("")` 语义）。
///
/// 只在文件名部分（最后一个 `/` 之后）找最后一个 `.`；点位于文件名首字符
/// （如 `.hidden`）不算扩展名。生产 legacy 实测口径：
/// `db/db_build.py` → `db/db_build`（斜杠保留）。
fn strip_extension(rel_path: &str) -> &str {
    let file_start = rel_path.rfind('/').map(|idx| idx + 1).unwrap_or(0);
    let file_name = &rel_path[file_start..];
    match file_name.rfind('.') {
        Some(dot) if dot > 0 => &rel_path[..file_start + dot],
        _ => rel_path,
    }
}

/// legacy 口径 `module_path`：rel_path 去扩展名（斜杠保留）。
fn legacy_module_path(rel_path: &str) -> String {
    strip_extension(rel_path).to_string()
}

/// legacy 口径完整限定名：`rel_path 去扩展名 + "." + local_qualified_name`。
///
/// 生产实测（`file_symbol_versions.qualified_name`）：
/// `db/db_build.BuildMixin`、`rust_ext/src/daemon/snapshot_state.BranchSymbol`
/// （斜杠保留、`.` 拼接）。注意与 `view_paths::derive_module_path`（剥
/// `src/` 前缀、点分）**不同源**——本函数是 legacy 生产口径在 K 层的复现。
fn legacy_view_qn(rel_path: &str, local_qualified_name: &str) -> String {
    if local_qualified_name.is_empty() {
        strip_extension(rel_path).to_string()
    } else {
        format!("{}.{}", strip_extension(rel_path), local_qualified_name)
    }
}

/// `symbol_detail` 的 `calls_out` 行（与 legacy `query_calls_out` 同构）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ViewCallOut {
    /// 被调方完整限定名（已解析派生 legacy QN；未解析为外部文本）
    pub target_name: String,
    /// 被调方 module_path（外部调用为空串）
    pub target_module: String,
    /// 被调方 rel_path（外部调用为空串）
    pub target_file: String,
    /// 调用发生行（1-based）
    pub call_line: i64,
    /// 被调方对外身份；未解析的外部调用为 `None`（无 locator 可给）
    pub target_identity: Option<SymbolIdentity>,
}

/// `symbol_detail` 的 `called_by` 行（与 legacy `query_called_by` 同构）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ViewCalledBy {
    /// 调用方完整限定名
    pub caller_name: String,
    /// 调用方哈希（K 层 `resolved_edges` 无 caller_hash 列，恒为空串）
    pub caller_hash: String,
    /// 调用发生行（1-based）
    pub call_line: i64,
    /// 调用方 rel_path
    pub caller_file: String,
    /// 调用方对外身份（K 层 `resolved_edges` 定位键可解析出 locator）
    pub caller_identity: Option<SymbolIdentity>,
}

/// `symbol_detail` 输出：与 legacy `query_symbol_detail` 主对象同形。
///
/// 已披露差异：`has_comment`/`comment_content` K 层无注释列恒空值；
/// `abs_path`/`id` legacy 输出本就无此键（`_file_instance_id` 在组装时
/// 被 remove，仅用于 issues 查询）；`issues` 由调用侧恒填 0/[]
/// （graph.db 无 semgrep/guardrail findings 表）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ViewSymbolDetail {
    pub qualified_name: String,
    pub module_path: String,
    pub start_line: i64,
    pub end_line: i64,
    pub depth: i64,
    pub name: String,
    pub kind: String,
    pub signature: String,
    /// K 层无注释列，恒 false（已披露差异）
    pub has_comment: bool,
    /// K 层无注释列，恒空串（已披露差异）
    pub comment_content: String,
    /// `blob_symbols.symbol_hash`
    pub content_hash: String,
    /// rel_path（legacy 的 file_path）
    pub file_path: String,
    /// 对外身份（决策 4：`symbol_id` + `locator`）
    pub identity: SymbolIdentity,
    pub calls_out: Vec<ViewCallOut>,
    pub called_by: Vec<ViewCalledBy>,
}

/// `symbol_callers` 输出行（与 legacy `handle_query_callers` 8 字段同构；
/// `caller_id`/`callee_id` K 层无旧库数值 id，由调用侧填 0）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ViewCallerEdge {
    pub caller_name: String,
    pub caller_qualified_name: String,
    pub caller_file: String,
    pub caller_module: String,
    pub call_line: i64,
    pub is_cross_file: bool,
    /// 调用方对外身份（决策 4：`symbol_id` + `locator`）
    pub caller_identity: SymbolIdentity,
}

/// `resolved_edges` 行的内部投影（只取边组装所需列）。
#[derive(Debug, Clone)]
struct ResolvedEdge {
    caller_path_id: i64,
    caller_parse_id: i64,
    caller_local_id: i64,
    callee_path_id: Option<i64>,
    callee_parse_id: Option<i64>,
    callee_local_id: Option<i64>,
    callee_external_text: Option<String>,
    call_line: i64,
}

/// 视图内符号扫描条目（`symbol_detail` / `symbol_callers` 共用）。
struct ScannedSymbol {
    path_id: i64,
    rel_path: String,
    parse_id: i64,
    symbol: BlobSymbol,
}

/// 扫描 scope 内全部文件的 `status='ok'` parse 符号集
/// （`file_symbols` 的多文件版；每文件取最小 ok `parse_id`）。
fn scan_view_symbols(
    store: &BlobStore,
    workspace_id: i64,
    base_snapshot_id: Option<i64>,
    scope_prefix: &str,
) -> Result<Vec<ScannedSymbol>, ViewApiError> {
    let files = view_files(store, workspace_id, base_snapshot_id, scope_prefix)?;
    let mut out = Vec::new();
    for f in files {
        let Some(parse_id) = f
            .parses
            .iter()
            .filter(|p| p.status == "ok")
            .map(|p| p.parse_id)
            .min()
        else {
            continue;
        };
        let symbols = store
            .symbols_of(parse_id)
            .map_err(|e| ViewApiError {
                code: e.code,
                message: e.message,
            })?;
        for symbol in symbols {
            out.push(ScannedSymbol {
                path_id: f.path_id,
                rel_path: f.rel_path.clone(),
                parse_id,
                symbol,
            });
        }
    }
    Ok(out)
}

/// 读取 base snapshot 的已解析边：`resolution_scopes` 中
/// `kind='snapshot' AND scope_key='snapshot:<base>' AND status='ready'`
/// 的 scope 下全部 `resolved_edges`；scope 不存在 / 未 ready / base 为
/// `None`（纯 overlay）时返回空 Vec（K 层无调用数据，不报错）。
fn load_resolved_edges(
    conn: &Connection,
    base_snapshot_id: Option<i64>,
) -> Result<Vec<ResolvedEdge>, ViewApiError> {
    let Some(scope_id) = ready_snapshot_scope_id(conn, base_snapshot_id)? else {
        return Ok(Vec::new());
    };
    let mut stmt = conn
        .prepare(
            "SELECT caller_path_id, caller_parse_id, caller_local_id,
                    callee_path_id, callee_parse_id, callee_local_id,
                    callee_external_text, call_line
             FROM resolved_edges WHERE scope_id = ?1",
        )
        .map_err(sql_err)?;
    let rows = stmt
        .query_map(params![scope_id], |r| {
            Ok(ResolvedEdge {
                caller_path_id: r.get(0)?,
                caller_parse_id: r.get(1)?,
                caller_local_id: r.get(2)?,
                callee_path_id: r.get(3)?,
                callee_parse_id: r.get(4)?,
                callee_local_id: r.get(5)?,
                callee_external_text: r.get(6)?,
                call_line: r.get(7)?,
            })
        })
        .map_err(sql_err)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(sql_err)
}

/// 按 `(parse_id, local_id)` 批量查 `(name, local_qualified_name)`
/// （可含 view 外的 parse，如被调方在 scope 外）。
fn load_symbol_names(
    conn: &Connection,
    keys: &[(i64, i64)],
) -> Result<HashMap<(i64, i64), (String, String)>, ViewApiError> {
    let mut map = HashMap::new();
    if keys.is_empty() {
        return Ok(map);
    }
    let key_set: HashSet<(i64, i64)> = keys.iter().copied().collect();
    let mut parse_ids: Vec<i64> = keys.iter().map(|k| k.0).collect();
    parse_ids.sort_unstable();
    parse_ids.dedup();
    for chunk in parse_ids.chunks(SQL_CHUNK) {
        let sql = format!(
            "SELECT parse_id, local_id, name, local_qualified_name FROM blob_symbols
             WHERE parse_id IN ({})",
            placeholders(chunk.len())
        );
        let mut stmt = conn.prepare(&sql).map_err(sql_err)?;
        let rows = stmt
            .query_map(params_from_iter(chunk.iter()), |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                ))
            })
            .map_err(sql_err)?;
        for row in rows {
            let (parse_id, local_id, name, lqn) = row.map_err(sql_err)?;
            if key_set.contains(&(parse_id, local_id)) {
                map.insert((parse_id, local_id), (name, lqn));
            }
        }
    }
    Ok(map)
}

/// 符号行投影：名字 + 对外身份原料（`symbol_hash` 与行范围）。
#[derive(Debug, Clone)]
struct SymbolRow {
    name: String,
    local_qualified_name: String,
    symbol_hash: String,
    start_line: i64,
    end_line: i64,
}

impl SymbolRow {
    fn identity(&self, rel_path: &str) -> SymbolIdentity {
        SymbolIdentity::new(
            self.symbol_hash.clone(),
            SymbolLocator::new(rel_path, self.start_line, self.end_line),
        )
    }
}

/// 按 `(parse_id, local_id)` 批量查名字 + 身份原料（决策 4 载荷用）。
fn load_symbol_rows(
    conn: &Connection,
    keys: &[(i64, i64)],
) -> Result<HashMap<(i64, i64), SymbolRow>, ViewApiError> {
    let mut map = HashMap::new();
    if keys.is_empty() {
        return Ok(map);
    }
    let key_set: HashSet<(i64, i64)> = keys.iter().copied().collect();
    let mut parse_ids: Vec<i64> = keys.iter().map(|k| k.0).collect();
    parse_ids.sort_unstable();
    parse_ids.dedup();
    for chunk in parse_ids.chunks(SQL_CHUNK) {
        let sql = format!(
            "SELECT parse_id, local_id, name, local_qualified_name, symbol_hash, \
             start_line, end_line FROM blob_symbols WHERE parse_id IN ({})",
            placeholders(chunk.len())
        );
        let mut stmt = conn.prepare(&sql).map_err(sql_err)?;
        let rows = stmt
            .query_map(params_from_iter(chunk.iter()), |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, i64>(1)?,
                    SymbolRow {
                        name: r.get::<_, String>(2)?,
                        local_qualified_name: r.get::<_, String>(3)?,
                        symbol_hash: r.get::<_, String>(4)?,
                        start_line: r.get::<_, i64>(5)?,
                        end_line: r.get::<_, i64>(6)?,
                    },
                ))
            })
            .map_err(sql_err)?;
        for row in rows {
            let (parse_id, local_id, symbol_row) = row.map_err(sql_err)?;
            if key_set.contains(&(parse_id, local_id)) {
                map.insert((parse_id, local_id), symbol_row);
            }
        }
    }
    Ok(map)
}

/// 按 `path_id` 批量查 `rel_path`（可含 view 外的 path）。
fn load_path_rels(
    conn: &Connection,
    path_ids: &[i64],
) -> Result<HashMap<i64, String>, ViewApiError> {
    let mut map = HashMap::new();
    if path_ids.is_empty() {
        return Ok(map);
    }
    for chunk in path_ids.chunks(SQL_CHUNK) {
        let sql = format!(
            "SELECT path_id, rel_path FROM paths WHERE path_id IN ({})",
            placeholders(chunk.len())
        );
        let mut stmt = conn.prepare(&sql).map_err(sql_err)?;
        let rows = stmt
            .query_map(params_from_iter(chunk.iter()), |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
            })
            .map_err(sql_err)?;
        for row in rows {
            let (path_id, rel_path) = row.map_err(sql_err)?;
            map.insert(path_id, rel_path);
        }
    }
    Ok(map)
}

/// `symbol_detail(workspace, base_snapshot, scope_prefix, qualified_name)`：
/// K 层完整符号详情——legacy `query_symbol_detail` 的 (path_id, snapshot)
/// 起点复现。
///
/// 链路：`scan_view_symbols` → 内存派生 legacy QN 精确匹配（多匹配取
/// `(rel_path, local_id)` 最小，与 legacy `LIMIT 1` 的确定性对齐）→
/// `resolved_edges` 组装 calls_out / called_by。
///
/// 边读口径：只取 base snapshot 的 `resolution_scopes`（kind='snapshot'、
/// scope_key='snapshot:<base>'、status='ready'）下的边；已解析对端派生
/// 完整 legacy QN，未解析对端回退 `callee_external_text`；无 scope /
/// base 为 `None` 时出边入边均为空。
///
/// 返回 `Ok(None)`：scope 内不存在该 QN 的符号。
pub fn symbol_detail(
    store: &BlobStore,
    workspace_id: i64,
    base_snapshot_id: Option<i64>,
    scope_prefix: &str,
    qualified_name: &str,
) -> Result<Option<ViewSymbolDetail>, ViewApiError> {
    let scanned = scan_view_symbols(store, workspace_id, base_snapshot_id, scope_prefix)?;
    let mut hits: Vec<&ScannedSymbol> = scanned
        .iter()
        .filter(|s| {
            legacy_view_qn(&s.rel_path, &s.symbol.local_qualified_name) == qualified_name
        })
        .collect();
    hits.sort_by(|a, b| {
        (&a.rel_path, a.symbol.local_id).cmp(&(&b.rel_path, b.symbol.local_id))
    });
    let Some(hit) = hits.into_iter().next() else {
        return Ok(None);
    };

    let conn = store.conn().lock().expect("blob store 连接锁");
    let edges = load_resolved_edges(&conn, base_snapshot_id)?;

    // 出边：caller 三元组 = 本符号；入边：callee 三元组 = 本符号
    let outgoing: Vec<&ResolvedEdge> = edges
        .iter()
        .filter(|e| {
            e.caller_path_id == hit.path_id
                && (e.caller_parse_id, e.caller_local_id)
                    == (hit.parse_id, hit.symbol.local_id)
        })
        .collect();
    let incoming: Vec<&ResolvedEdge> = edges
        .iter()
        .filter(|e| {
            match (e.callee_path_id, e.callee_parse_id, e.callee_local_id) {
                (Some(p), Some(pa), Some(l)) => {
                    (p, pa, l) == (hit.path_id, hit.parse_id, hit.symbol.local_id)
                }
                _ => false,
            }
        })
        .collect();

    // 批量收集对端 (parse_id, local_id) 与 path_id（出边 caller 为本符号，
    // 递归调用时入出边共享，重复收集无害——后续 dedup）
    let mut peer_keys: Vec<(i64, i64)> = Vec::new();
    let mut peer_paths: Vec<i64> = Vec::new();
    for e in outgoing.iter().chain(incoming.iter()) {
        peer_keys.push((e.caller_parse_id, e.caller_local_id));
        peer_paths.push(e.caller_path_id);
        if let (Some(p), Some(pa), Some(l)) =
            (e.callee_path_id, e.callee_parse_id, e.callee_local_id)
        {
            peer_keys.push((pa, l));
            peer_paths.push(p);
        }
    }
    peer_keys.sort_unstable();
    peer_keys.dedup();
    peer_paths.sort_unstable();
    peer_paths.dedup();
    let names = load_symbol_rows(&conn, &peer_keys)?;
    let rels = load_path_rels(&conn, &peer_paths)?;
    drop(conn);

    let mut calls_out: Vec<ViewCallOut> = Vec::new();
    for e in outgoing {
        // 已解析对端派生 legacy QN；未解析回退外部文本（legacy
        // COALESCE(NULLIF(callee_qualified,''), callee_name) 的 K 层映射）
        let (target_name, target_module, target_file, target_identity) = match (
            e.callee_path_id,
            e.callee_parse_id,
            e.callee_local_id,
        ) {
            (Some(p), Some(pa), Some(l)) => {
                match (rels.get(&p), names.get(&(pa, l))) {
                    (Some(rel), Some(row)) => (
                        legacy_view_qn(rel, &row.local_qualified_name),
                        legacy_module_path(rel),
                        rel.clone(),
                        Some(row.identity(rel)),
                    ),
                    // 已解析但对端行缺失：退回外部文本（不中断整个查询）
                    _ => (
                        e.callee_external_text.clone().unwrap_or_default(),
                        String::new(),
                        String::new(),
                        None,
                    ),
                }
            }
            _ => (
                e.callee_external_text.clone().unwrap_or_default(),
                String::new(),
                String::new(),
                None,
            ),
        };
        calls_out.push(ViewCallOut {
            target_name,
            target_module,
            target_file,
            call_line: e.call_line,
            target_identity,
        });
    }

    // 入边 caller 列 NOT NULL；解析缺失属内部不变量破坏，fail-closed
    let mut called_by: Vec<ViewCalledBy> = Vec::new();
    for e in incoming {
        let rel = rels.get(&e.caller_path_id).ok_or_else(|| {
            api_err(format!("paths 中缺少 path_id: {}", e.caller_path_id))
        })?;
        let row = names
            .get(&(e.caller_parse_id, e.caller_local_id))
            .ok_or_else(|| {
                api_err(format!(
                    "blob_symbols 中缺少 (parse_id={}, local_id={})",
                    e.caller_parse_id, e.caller_local_id
                ))
            })?;
        called_by.push(ViewCalledBy {
            caller_name: legacy_view_qn(rel, &row.local_qualified_name),
            // K 层 resolved_edges 无 caller_hash 列（已披露差异）
            caller_hash: String::new(),
            call_line: e.call_line,
            caller_file: rel.clone(),
            caller_identity: Some(row.identity(rel)),
        });
    }

    // legacy DISTINCT + ORDER BY 语义：全元组去重，按名字排序
    calls_out.sort_by(|a, b| a.target_name.cmp(&b.target_name));
    calls_out.dedup();
    called_by.sort_by(|a, b| a.caller_name.cmp(&b.caller_name));
    called_by.dedup();

    Ok(Some(ViewSymbolDetail {
        qualified_name: qualified_name.to_string(),
        module_path: legacy_module_path(&hit.rel_path),
        start_line: hit.symbol.start_line,
        end_line: hit.symbol.end_line,
        depth: hit.symbol.depth,
        name: hit.symbol.name.clone(),
        kind: hit.symbol.kind.clone(),
        signature: hit.symbol.signature.clone(),
        has_comment: false,
        comment_content: String::new(),
        content_hash: hit.symbol.symbol_hash.clone(),
        file_path: hit.rel_path.clone(),
        identity: SymbolIdentity::new(
            hit.symbol.symbol_hash.clone(),
            SymbolLocator::new(
                hit.rel_path.clone(),
                hit.symbol.start_line,
                hit.symbol.end_line,
            ),
        ),
        calls_out,
        called_by,
    }))
}

/// `symbol_callers(workspace, base_snapshot, scope_prefix, callee_name,
/// qualified_name)`：K 层反向调用查询——legacy `handle_query_callers` 的
/// (path_id, snapshot) 起点复现。
///
/// - `qualified_name` 分支（`Some`）：按 legacy QN 定位唯一目标（多匹配取
///   `(rel_path, local_id)` 最小），未命中返回空 Vec；
/// - 短名分支（`None`）：匹配视图内全部同名符号（legacy `callee_name_idx`
///   语义）。
///
/// 入边归属：只取 `resolved_edges` 中 callee 三元组精确命中的边
/// （仅有 `callee_symbol_hash`、无定位列的边不归属——已披露的口径限制）。
/// 输出按 `(caller_file, call_line)` 升序，与 legacy 排序一致。
pub fn symbol_callers(
    store: &BlobStore,
    workspace_id: i64,
    base_snapshot_id: Option<i64>,
    scope_prefix: &str,
    callee_name: &str,
    qualified_name: Option<&str>,
) -> Result<Vec<ViewCallerEdge>, ViewApiError> {
    let scanned = scan_view_symbols(store, workspace_id, base_snapshot_id, scope_prefix)?;

    let targets: Vec<&ScannedSymbol> = match qualified_name {
        Some(qn) => {
            let mut hits: Vec<&ScannedSymbol> = scanned
                .iter()
                .filter(|s| {
                    legacy_view_qn(&s.rel_path, &s.symbol.local_qualified_name) == qn
                })
                .collect();
            hits.sort_by(|a, b| {
                (&a.rel_path, a.symbol.local_id).cmp(&(&b.rel_path, b.symbol.local_id))
            });
            hits.into_iter().take(1).collect()
        }
        None => scanned
            .iter()
            .filter(|s| s.symbol.name == callee_name)
            .collect(),
    };
    if targets.is_empty() {
        return Ok(Vec::new());
    }

    let conn = store.conn().lock().expect("blob store 连接锁");
    let edges = load_resolved_edges(&conn, base_snapshot_id)?;
    let target_keys: HashSet<(i64, i64, i64)> = targets
        .iter()
        .map(|t| (t.path_id, t.parse_id, t.symbol.local_id))
        .collect();
    let incoming: Vec<&ResolvedEdge> = edges
        .iter()
        .filter(|e| {
            match (e.callee_path_id, e.callee_parse_id, e.callee_local_id) {
                (Some(p), Some(pa), Some(l)) => target_keys.contains(&(p, pa, l)),
                _ => false,
            }
        })
        .collect();

    let mut caller_keys: Vec<(i64, i64)> = incoming
        .iter()
        .map(|e| (e.caller_parse_id, e.caller_local_id))
        .collect();
    let mut caller_paths: Vec<i64> = incoming.iter().map(|e| e.caller_path_id).collect();
    caller_keys.sort_unstable();
    caller_keys.dedup();
    caller_paths.sort_unstable();
    caller_paths.dedup();
    let names = load_symbol_rows(&conn, &caller_keys)?;
    let rels = load_path_rels(&conn, &caller_paths)?;
    drop(conn);

    let mut out: Vec<ViewCallerEdge> = Vec::new();
    for e in incoming {
        let Some(callee_path_id) = e.callee_path_id else {
            continue;
        };
        let rel = rels.get(&e.caller_path_id).ok_or_else(|| {
            api_err(format!("paths 中缺少 path_id: {}", e.caller_path_id))
        })?;
        let row = names
            .get(&(e.caller_parse_id, e.caller_local_id))
            .ok_or_else(|| {
                api_err(format!(
                    "blob_symbols 中缺少 (parse_id={}, local_id={})",
                    e.caller_parse_id, e.caller_local_id
                ))
            })?;
        out.push(ViewCallerEdge {
            caller_name: row.name.clone(),
            caller_qualified_name: legacy_view_qn(rel, &row.local_qualified_name),
            caller_file: rel.clone(),
            caller_module: legacy_module_path(rel),
            call_line: e.call_line,
            is_cross_file: e.caller_path_id != callee_path_id,
            caller_identity: row.identity(rel),
        });
    }
    out.sort_by(|a, b| {
        (&a.caller_file, a.call_line).cmp(&(&b.caller_file, b.call_line))
    });
    Ok(out)
}

// ============================================
// CG-B2：impact / evolution / tests 只读面
// （query.impact / query.defect_correlation / query.churn_analysis /
//   query.tests 的 K 层数据源。调用侧在 `level_allows` 命中时尝试本节；
//   返回 `Ok(None)` 或 `Err` 一律回落 legacy 读路径，服务连续。）
// ============================================

/// legacy `symbols` 行的索引投影（impact 的 K↔legacy 身份映射用）。
#[derive(Debug, Clone)]
struct LegacySymbolRow {
    id: i64,
    symbol_hash: String,
    qualified_name: String,
    name: String,
    module_path: String,
    file_path: String,
    visibility: String,
    kind: String,
    /// legacy `symbols.start_line`（历史数据可为 NULL）
    start_line: Option<i64>,
    /// legacy `symbols.end_line`（历史数据可为 NULL）
    end_line: Option<i64>,
}

impl LegacySymbolRow {
    /// legacy `SymbolMetadata` 7 键（services/impact.rs 同构）+ 决策 4 身份。
    ///
    /// `symbol_id` 取本载荷既有的 `symbol_hash` 值（K↔legacy 映射后的
    /// 同一值空间，保证输入/输出可往返）；`locator` 由 legacy 行号给出，
    /// 行号缺失（历史 NULL）时为 `null`。
    fn to_json(&self) -> Value {
        let mut value = json!({
            "symbol_hash": self.symbol_hash,
            "qualified_name": self.qualified_name,
            "name": self.name,
            "module_path": self.module_path,
            "file_path": self.file_path,
            "visibility": self.visibility,
            "kind": self.kind,
        });
        if let Value::Object(map) = &mut value {
            map.insert("symbol_id".to_string(), json!(self.symbol_hash));
            let locator = match (self.start_line, self.end_line) {
                (Some(start_line), Some(end_line)) => {
                    SymbolLocator::new(self.file_path.clone(), start_line, end_line).to_json()
                }
                _ => Value::Null,
            };
            map.insert("locator".to_string(), locator);
        }
        value
    }

    /// `crate::impact::CodeLayerEntry`（cross_layer_impact_core 输入）。
    fn to_code_layer(&self) -> CodeLayerEntry {
        CodeLayerEntry {
            qualified_name: self.qualified_name.clone(),
            name: self.name.clone(),
            module_path: self.module_path.clone(),
            visibility: self.visibility.clone(),
            kind: self.kind.clone(),
            file_path: self.file_path.clone(),
        }
    }
}

/// 一次性加载 legacy workspace 全部符号索引（`symbols ⋈ file_instances`）。
///
/// 键一：`symbol_hash` → 行；键二：`(rel_path, name)` → 行。重复键
/// `or_insert` 保留首插（`ORDER BY s.id ASC` ⇒ 最小 id，等价 legacy
/// `LIMIT 1` 口径）。archived 文件排除（legacy 查询口径）。
fn load_legacy_symbol_index(
    conn: &Connection,
    legacy_workspace_id: i64,
) -> Result<
    (
        HashMap<String, LegacySymbolRow>,
        HashMap<(String, String), LegacySymbolRow>,
    ),
    ViewApiError,
> {
    let mut by_hash: HashMap<String, LegacySymbolRow> = HashMap::new();
    let mut by_path_name: HashMap<(String, String), LegacySymbolRow> = HashMap::new();
    let mut stmt = conn
        .prepare(
            "SELECT s.id, s.symbol_hash, COALESCE(s.qualified_name, ''),
                    COALESCE(s.name, ''), COALESCE(s.module_path, ''),
                    COALESCE(fi.rel_path, ''), COALESCE(s.visibility, ''),
                    COALESCE(s.kind, ''), s.start_line, s.end_line
             FROM symbols s
             JOIN file_instances fi ON s.file_instance_id = fi.id
             WHERE fi.workspace_id = ?1 AND fi.status != 'archived'
             ORDER BY s.id ASC",
        )
        .map_err(sql_err)?;
    let rows = stmt
        .query_map(params![legacy_workspace_id], |r| {
            Ok(LegacySymbolRow {
                id: r.get::<_, i64>(0)?,
                symbol_hash: r.get::<_, String>(1)?,
                qualified_name: r.get::<_, String>(2)?,
                name: r.get::<_, String>(3)?,
                module_path: r.get::<_, String>(4)?,
                file_path: r.get::<_, String>(5)?,
                visibility: r.get::<_, String>(6)?,
                kind: r.get::<_, String>(7)?,
                start_line: r.get::<_, Option<i64>>(8)?,
                end_line: r.get::<_, Option<i64>>(9)?,
            })
        })
        .map_err(sql_err)?;
    for row in rows {
        let row = row.map_err(sql_err)?;
        by_hash
            .entry(row.symbol_hash.clone())
            .or_insert_with(|| row.clone());
        by_path_name
            .entry((row.file_path.clone(), row.name.clone()))
            .or_insert(row);
    }
    Ok((by_hash, by_path_name))
}

/// K 层符号引用（`scan_view_symbols` 投影的最小键）。
#[derive(Debug, Clone)]
struct KSymbolRef {
    k_hash: String,
    rel_path: String,
    name: String,
}

/// 扫描 K 视图构建两张映射：`k_hash → KSymbolRef` 与
/// `legacy_view_qn(rel_path, local_qualified_name) → KSymbolRef`。
///
/// 扫描结果按 `(rel_path, local_id)` 升序后 `or_insert`，重复键保留
/// 首个（确定性，等价 legacy 最小 id 口径）。
fn scan_view_maps(
    store: &BlobStore,
    workspace_id: i64,
    base_snapshot_id: Option<i64>,
    scope_prefix: &str,
) -> Result<(HashMap<String, KSymbolRef>, HashMap<String, KSymbolRef>), ViewApiError> {
    let scanned = scan_view_symbols(store, workspace_id, base_snapshot_id, scope_prefix)?;
    let mut sorted = scanned;
    sorted.sort_by(|a, b| (&a.rel_path, a.symbol.local_id).cmp(&(&b.rel_path, b.symbol.local_id)));
    let mut by_k_hash: HashMap<String, KSymbolRef> = HashMap::new();
    let mut by_qn: HashMap<String, KSymbolRef> = HashMap::new();
    for s in sorted {
        let key = KSymbolRef {
            k_hash: s.symbol.symbol_hash.clone(),
            rel_path: s.rel_path.clone(),
            name: s.symbol.name.clone(),
        };
        by_k_hash
            .entry(s.symbol.symbol_hash.clone())
            .or_insert_with(|| key.clone());
        by_qn
            .entry(legacy_view_qn(&s.rel_path, &s.symbol.local_qualified_name))
            .or_insert(key);
    }
    Ok((by_k_hash, by_qn))
}

/// K hash → legacy 符号行的两跳映射：
/// `k_hash --(K 视图)--> (rel_path, name) --(legacy 索引)--> 行`。
/// 任一跳缺失即 fail-closed（调用侧整体回落 legacy 读路径）。
fn map_k_hash_to_legacy<'a>(
    k_hash: &str,
    by_k_hash: &HashMap<String, KSymbolRef>,
    by_path_name: &'a HashMap<(String, String), LegacySymbolRow>,
) -> Result<&'a LegacySymbolRow, ViewApiError> {
    let kref = by_k_hash
        .get(k_hash)
        .ok_or_else(|| api_err(format!("K 视图中缺少 symbol_hash: {k_hash}")))?;
    by_path_name
        .get(&(kref.rel_path.clone(), kref.name.clone()))
        .ok_or_else(|| {
            api_err(format!(
                "legacy 符号索引中缺少 ({}, {})",
                kref.rel_path, kref.name
            ))
        })
}

/// `query.impact` 的 K 层切面（对齐 `services::impact::query_impact_with_store`
/// 输出形状：6 键 + layers 内 SymbolMetadata 7 键 + by_layer 4 桶计数）。
///
/// 语义分工：
/// - K 层提供 BFS 边集（复用 [`crate::daemon::impact::blast_radius`]，
///   含 0→1 深度钳制与 exact/import_resolved 置信度过滤）；
/// - legacy 身份（qualified_name / module_path / visibility …）经 K↔legacy
///   双向映射还原（K hash → (rel_path, name) → legacy 行）；
/// - 直接调用者（code_layer / by_layer.code 输入）独立查询 resolved_edges；
/// - 源符号 content 从 legacy `symbol_contents` 读（K 层无源码正文列）。
///
/// `Ok(None)` = K 层无法等价产出（legacy 无此源 hash / K 视图无同 QN 符号 /
/// 无 base snapshot / 无 ready snapshot scope / scope 内无 resolved_edges），
/// 调用侧**必须回落 legacy 读路径**，不得把 None 当空结果直接返回。
#[allow(clippy::too_many_arguments)]
pub fn impact_report(
    store: &BlobStore,
    workspace_id: i64,
    base_snapshot_id: Option<i64>,
    scope_prefix: &str,
    legacy_conn: &Connection,
    legacy_workspace_id: i64,
    symbol_hash: &str,
    requested_depth: i64,
) -> Result<Option<Value>, ViewApiError> {
    // legacy 无源 hash → K 层不可产出（legacy 对未知源返回 empty_result 结构）
    let (by_hash, by_path_name) = load_legacy_symbol_index(legacy_conn, legacy_workspace_id)?;
    let source_row = match by_hash.get(symbol_hash) {
        Some(row) => row.clone(),
        None => return Ok(None),
    };
    // K 视图无同 QN 符号 → K 层不可产出
    let (by_k_hash, by_qn) = scan_view_maps(store, workspace_id, base_snapshot_id, scope_prefix)?;
    let ksym = match by_qn.get(&source_row.qualified_name) {
        Some(k) => k.clone(),
        None => return Ok(None),
    };
    // 无 base snapshot → 无 resolution scope 可用
    let Some(base) = base_snapshot_id else {
        return Ok(None);
    };
    let conn = store.conn().lock().expect("blob store 连接锁");
    // 必须存在 ready 的 snapshot scope，且其中至少有一条 resolved_edge
    let scope_id: i64 = conn
        .query_row(
            "SELECT scope_id FROM resolution_scopes
             WHERE kind = 'snapshot' AND scope_key = ?1 AND status = 'ready'
             ORDER BY scope_id LIMIT 1",
            params![format!("snapshot:{base}")],
            |r| r.get::<_, i64>(0),
        )
        .optional()
        .map_err(sql_err)?
        .ok_or_else(|| api_err("K 层无 ready snapshot resolution scope".to_string()))?;
    let has_edges: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM resolved_edges WHERE scope_id = ?1)",
            params![scope_id],
            |r| r.get::<_, i64>(0),
        )
        .map_err(sql_err)?
        != 0;
    if !has_edges {
        return Ok(None);
    }

    // BFS（daemon::impact 复用：0→1 钳制 + exact/import_resolved 过滤均在其内）
    let bounded_depth = requested_depth
        .max(0)
        .min(crate::daemon::services::impact::MAX_IMPACT_DEPTH as i64)
        as u32;
    let report =
        crate::daemon::impact::blast_radius(&conn, scope_id, &ksym.k_hash, bounded_depth, false)
            .map_err(|e| ViewApiError {
                code: e.code,
                message: e.message,
            })?;

    // 层映射：K hash → legacy 行；同 legacy id 去重后按 id 升序
    let mut layers: Vec<Value> = Vec::with_capacity(report.layers.len());
    let mut total_impacted = 0usize;
    for (depth, layer) in report.layers.iter().enumerate() {
        let mut rows: Vec<&LegacySymbolRow> = Vec::with_capacity(layer.symbols.len());
        for k_hash in &layer.symbols {
            rows.push(map_k_hash_to_legacy(k_hash, &by_k_hash, &by_path_name)?);
        }
        rows.sort_by_key(|row| row.id);
        rows.dedup_by_key(|row| row.id);
        if rows.is_empty() {
            continue;
        }
        total_impacted += rows.len();
        let symbols: Vec<Value> = rows.iter().map(|row| row.to_json()).collect();
        layers.push(json!({
            "depth": depth,
            "symbols": symbols,
        }));
    }

    // 直接调用者独立查询（code_layer / by_layer.code 只含直接调用者，对齐 legacy）
    let mut stmt = conn
        .prepare(
            "SELECT DISTINCT bs.symbol_hash
             FROM resolved_edges re
             JOIN blob_symbols bs
               ON bs.parse_id = re.caller_parse_id AND bs.local_id = re.caller_local_id
             WHERE re.scope_id = ?1
               AND re.callee_symbol_hash = ?2
               AND re.confidence IN ('exact', 'import_resolved')
             ORDER BY bs.symbol_hash ASC",
        )
        .map_err(sql_err)?;
    let caller_hashes = stmt
        .query_map(params![scope_id, ksym.k_hash], |r| r.get::<_, String>(0))
        .map_err(sql_err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(sql_err)?;
    drop(stmt);
    let mut callers: Vec<&LegacySymbolRow> = Vec::with_capacity(caller_hashes.len());
    for k_hash in &caller_hashes {
        callers.push(map_k_hash_to_legacy(k_hash, &by_k_hash, &by_path_name)?);
    }
    callers.sort_by_key(|row| row.id);
    callers.dedup_by_key(|row| row.id);
    let code_layer: Vec<CodeLayerEntry> = callers.iter().map(|row| row.to_code_layer()).collect();

    // 源符号 content（legacy symbol_contents；cross_layer 层正则需要源码正文）
    let content: String = legacy_conn
        .query_row(
            "SELECT content FROM symbol_contents WHERE content_hash = ?1",
            params![source_row.symbol_hash],
            |r| r.get::<_, Option<String>>(0),
        )
        .optional()
        .map_err(sql_err)?
        .flatten()
        .unwrap_or_default();

    let cross = crate::impact::cross_layer_impact_core(
        &source_row.qualified_name,
        &source_row.name,
        &content,
        code_layer,
    );

    Ok(Some(json!({
        "source_symbol": source_row.qualified_name,
        "source_hash": symbol_hash,
        "depth": requested_depth,
        "layers": layers,
        "total_impacted": total_impacted,
        "by_layer": {
            "code": cross.code.len(),
            "db": cross.db.len(),
            "api": cross.api.len(),
            "config": cross.config.len(),
        },
    })))
}

// ============================================
// CG-B2：query.tests K 层切面（恒空，依据 precheck 实测）
// ============================================

/// `query.tests` 正向 K 层切面：K 层无 test_runs / test_case_relations，
/// 恒返回空数组（precheck 实测 legacy 亦恒空，对拍等价）。
pub fn view_test_cases() -> Value {
    Value::Array(Vec::new())
}

/// `query.tests --reverse` K 层切面：恒返回空数组。
pub fn view_tested_functions() -> Value {
    Value::Array(Vec::new())
}

/// `query.tests --history` K 层切面：恒返回 `empty_stability` 形状
/// （issues_tests.rs 同构 5 键）。
pub fn view_test_stability() -> Value {
    json!({
        "total_runs": 0,
        "pass_rate": 0.0,
        "avg_duration_ms": 0,
        "recent_failures": [],
        "by_test": {},
    })
}

// ============================================
// CG-B2：evolution K 层切面（defect_correlation / churn_analysis）
// ============================================

/// `query.defect_correlation` K 层切面（复刻 legacy 初始装配：版本计数 +
/// 缺陷 findings 恒空——K 层无缺陷知识库表，不读 semgrep_findings）。
///
/// `total_changes` = K 层该 symbol_hash 的历史版本行数
/// （file_symbol_versions ⋈ file_versions ⋈ file_instance_map）。
/// legacy 初始 SQL 无 archived 过滤，这里同样不过滤（已披露）。
/// `total_changes = 0` → `Ok(None)`，调用侧回落 legacy 读路径（legacy
/// 对 0 变更返回全零结构）。
pub fn evolution_defect_correlation(
    store: &BlobStore,
    workspace_id: i64,
    symbol_hash: &str,
) -> Result<Option<Value>, ViewApiError> {
    let conn = store.conn().lock().expect("blob store 连接锁");
    let total_changes: i64 = conn
        .query_row(
            "SELECT COUNT(*)
             FROM file_symbol_versions fsv
             JOIN file_versions fv ON fsv.file_version_id = fv.id
             JOIN file_instance_map fim ON fv.file_instance_id = fim.file_instance_id
             WHERE fim.workspace_id = ?1 AND fsv.symbol_hash = ?2",
            params![workspace_id, symbol_hash],
            |r| r.get::<_, i64>(0),
        )
        .map_err(sql_err)?;
    if total_changes == 0 {
        return Ok(None);
    }
    Ok(Some(json!({
        "symbol_hash": symbol_hash,
        // 决策 4：`symbol_id` 与 `symbol_hash` 同值；本切面只接收 hash
        // 入参，无路径/行号来源，`locator` 恒 null（已披露）。
        "symbol_id": symbol_hash,
        "locator": Value::Null,
        "total_changes": total_changes,
        "defects_after_change": 0,
        "defect_types": {},
        "findings": [],
    })))
}

/// 复刻 `snapshot_state::parse_time_window_evolution`（Python
/// `db_evolution.py:_parse_time_window` 的正则 `^\s*(\d+)\s*([dwmy])\s*$`）：
/// 允许前导/中间/尾部空白；单位仅小写 d/w/m/y；无法匹配 → 0.0（无限制）。
fn parse_window_cutoff(time_window: &str) -> f64 {
    if time_window.is_empty() {
        return 0.0;
    }
    let bytes = time_window.as_bytes();
    let n = bytes.len();
    let mut i = 0;
    // \s* 前导空白
    while i < n && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    // (\d+) 数字
    let digits_start = i;
    while i < n && bytes[i].is_ascii_digit() {
        i += 1;
    }
    if i == digits_start {
        return 0.0;
    }
    let num_str = &time_window[digits_start..i];
    // \s* 中间空白
    while i < n && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    if i >= n {
        return 0.0;
    }
    // ([dwmy]) 单位
    let unit = bytes[i];
    i += 1;
    // \s*$ 尾部空白
    while i < n && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    if i != n {
        return 0.0;
    }
    let seconds = match unit as char {
        'd' => 86400.0,
        'w' => 7.0 * 86400.0,
        'm' => 30.0 * 86400.0,
        'y' => 365.0 * 86400.0,
        _ => return 0.0,
    };
    let num: u64 = num_str.parse().unwrap_or(0);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0);
    now - num as f64 * seconds
}

/// 复刻 `snapshot_state::local_date_key`：委托 SQLite strftime 本地时区
/// 格化（与 Python `time.strftime("%Y-%m-%d", time.localtime(ts))` 一致）；
/// 失败返回空串（原样落桶，聚合不中断）。
fn local_date_key(conn: &Connection, ts: f64) -> String {
    conn.query_row(
        "SELECT strftime('%Y-%m-%d', ?1, 'unixepoch', 'localtime')",
        [ts],
        |row| row.get::<_, String>(0),
    )
    .unwrap_or_default()
}

/// `query.churn_analysis` K 层切面（复刻 legacy fallback 语义：file_versions
/// 相邻版本 total_lines 差值近似——legacy 首分支走 git_file_changes 真实行数，
/// K 层无 git_file_changes，仅复刻 fallback；已披露）。
///
/// - legacy 的 SQL 级 `module_path LIKE 'x%'` 前缀过滤在 K 层无 module_path
///   列，改为 Rust 侧 `legacy_module_path(rel_path).to_lowercase().starts_with()`
///   （ASCII 范围内与 SQLite LIKE 的大小写不敏感一致，已披露的近似）；
/// - 过滤后无任何版本行 → `Ok(None)`，调用侧回落 legacy 读路径。
pub fn evolution_churn(
    store: &BlobStore,
    workspace_id: i64,
    module_filter: &str,
    time_window: &str,
) -> Result<Option<Value>, ViewApiError> {
    let cutoff = parse_window_cutoff(time_window);
    let conn = store.conn().lock().expect("blob store 连接锁");

    let mut sql = String::from(
        "SELECT fv.file_instance_id, fv.total_lines, fv.parsed_at, p.rel_path
         FROM file_versions fv
         JOIN file_instance_map fim ON fv.file_instance_id = fim.file_instance_id
         JOIN paths p ON fim.path_id = p.path_id
         WHERE fim.workspace_id = ?1",
    );
    let mut binds: Vec<rusqlite::types::Value> =
        vec![rusqlite::types::Value::Integer(workspace_id)];
    if cutoff > 0.0 {
        sql.push_str(" AND fv.parsed_at >= ?2");
        binds.push(rusqlite::types::Value::Real(cutoff));
    }
    sql.push_str(" ORDER BY fv.file_instance_id, fv.version_num ASC");
    let mut stmt = conn.prepare(&sql).map_err(sql_err)?;
    let rows = stmt
        .query_map(params_from_iter(binds), |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, Option<i64>>(1)?,
                r.get::<_, f64>(2)?,
                r.get::<_, String>(3)?,
            ))
        })
        .map_err(sql_err)?;
    // 模块前缀过滤（Rust 侧近似 legacy SQL LIKE）先于分组
    let filter_lower = module_filter.to_lowercase();
    let mut by_file: BTreeMap<i64, Vec<(Option<i64>, f64, String)>> = BTreeMap::new();
    for row in rows {
        let (file_instance_id, total_lines, parsed_at, rel_path) = row.map_err(sql_err)?;
        if !filter_lower.is_empty()
            && !legacy_module_path(&rel_path)
                .to_lowercase()
                .starts_with(&filter_lower)
        {
            continue;
        }
        by_file
            .entry(file_instance_id)
            .or_default()
            .push((total_lines, parsed_at, rel_path));
    }
    drop(stmt);
    if by_file.is_empty() {
        return Ok(None);
    }

    let mut total_churned_lines: i64 = 0;
    let mut changed_files: i64 = 0;
    let mut total_lines_current: i64 = 0;
    let mut file_churn_records: Vec<Value> = Vec::new();
    let mut trend_buckets: BTreeMap<String, i64> = BTreeMap::new();

    for (file_instance_id, fversions) in &by_file {
        // changed_files 计数在 len<2 检查之前（legacy 原样）
        changed_files += 1;
        total_lines_current += fversions.last().and_then(|v| v.0).unwrap_or(0);

        if fversions.len() < 2 {
            let rel_path = fversions[0].2.clone();
            file_churn_records.push(json!({
                "file_instance_id": file_instance_id,
                "rel_path": rel_path,
                "change_count": 1,
                "churned_lines": 0,
            }));
            continue;
        }

        let mut file_churn: i64 = 0;
        let mut change_count: i64 = 1;
        for i in 1..fversions.len() {
            let prev_lines = fversions[i - 1].0.unwrap_or(0);
            let curr_lines = fversions[i].0.unwrap_or(0);
            let diff = (curr_lines - prev_lines).abs();
            file_churn += diff;
            change_count += 1;
            if diff > 0 {
                // 桶 key 取较新版本的 parsed_at（legacy 原样）
                let bucket_key = local_date_key(&conn, fversions[i].1);
                *trend_buckets.entry(bucket_key).or_insert(0) += diff;
            }
        }
        total_churned_lines += file_churn;
        let rel_path = fversions[0].2.clone();
        file_churn_records.push(json!({
            "file_instance_id": file_instance_id,
            "rel_path": rel_path,
            "change_count": change_count,
            "churned_lines": file_churn,
        }));
    }

    let churn_rate = if total_lines_current > 0 {
        total_churned_lines as f64 / total_lines_current as f64
    } else {
        0.0
    };

    file_churn_records.sort_by(|a, b| {
        let a_churn = a.get("churned_lines").and_then(Value::as_i64).unwrap_or(0);
        let b_churn = b.get("churned_lines").and_then(Value::as_i64).unwrap_or(0);
        b_churn.cmp(&a_churn)
    });
    let top_files: Vec<Value> = file_churn_records.into_iter().take(10).collect();
    let trend: Vec<Value> = trend_buckets
        .iter()
        .map(|(k, v)| json!({"date": k, "churned_lines": v}))
        .collect();

    Ok(Some(json!({
        "churn_rate": (churn_rate * 10000.0).round() / 10000.0,
        "total_churned_lines": total_churned_lines,
        "changed_files": changed_files,
        "total_lines_current": total_lines_current,
        "top_churned_files": top_files,
        "trend": trend,
    })))
}

// ============================================
// CG-B3：orphan / heatmap / comment-coverage / top-callers / deepest 只读面
// （get_top_callers / get_orphan_symbols / get_deepest_functions /
//   get_comment_coverage / get_call_heatmap 的 K 层数据源。调用侧在
//   `level_allows` 命中时尝试本节；返回 `Ok(None)` 或 `Err` 一律回落
//   legacy `query_compat_handlers` 实现，服务连续。）
// ============================================

/// legacy 侧 `module_filter` → SQL 模式串的转义口径。
///
/// 与 `query_compat_handlers` 逐字一致：仅转义 `\` 与 `%`，`_` 保留通配，
/// 外层固定 `%...%`（子串匹配）。
fn legacy_like_pattern(filter: &str) -> String {
    format!("%{}%", filter.replace('\\', "\\\\").replace('%', "\\%"))
}

/// LIKE 模式 token（仅本模块使用的内部表示）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LikeToken {
    /// 字面字符
    Literal(char),
    /// `_`：任意单字符
    Single,
    /// `%`：任意长度（含 0）
    Any,
}

/// 复刻 SQLite `LIKE ... ESCAPE '\'`：`%`/`_` 通配、`\` 转义、
/// **仅 ASCII 范围大小写不敏感**（非 ASCII 逐字符精确比较）。
fn legacy_like_match(text: &str, pattern: &str) -> bool {
    let mut tokens: Vec<LikeToken> = Vec::new();
    let mut chars = pattern.chars();
    while let Some(ch) = chars.next() {
        match ch {
            '\\' => match chars.next() {
                Some(escaped) => tokens.push(LikeToken::Literal(escaped)),
                None => tokens.push(LikeToken::Literal('\\')),
            },
            '%' => tokens.push(LikeToken::Any),
            '_' => tokens.push(LikeToken::Single),
            other => tokens.push(LikeToken::Literal(other)),
        }
    }
    let text: Vec<char> = text.chars().collect();
    // dp[j] = tokens[..j] 是否匹配 text[..i]（i 随外层推进）
    let mut dp = vec![false; tokens.len() + 1];
    dp[0] = true;
    for j in 1..=tokens.len() {
        if tokens[j - 1] == LikeToken::Any {
            dp[j] = dp[j - 1];
        }
    }
    for i in 1..=text.len() {
        let mut next = vec![false; tokens.len() + 1];
        for j in 1..=tokens.len() {
            next[j] = match tokens[j - 1] {
                LikeToken::Any => next[j - 1] || dp[j],
                LikeToken::Single => dp[j - 1],
                LikeToken::Literal(expected) => dp[j - 1] && like_char_eq(text[i - 1], expected),
            };
        }
        dp = next;
    }
    dp[tokens.len()]
}

/// LIKE 单字符比较：ASCII 折叠大小写，其余精确比较。
fn like_char_eq(a: char, b: char) -> bool {
    if a.is_ascii() && b.is_ascii() {
        a.eq_ignore_ascii_case(&b)
    } else {
        a == b
    }
}

/// base snapshot 的 ready resolution scope（`kind='snapshot'` + `status='ready'`）。
///
/// `None` 表示调用边**未物化**：任何依赖「被调集合」的族都不可等价产出
/// （无 scope 时把全部符号判成孤儿、或把 heatmap/top_callers 判成空，
/// 都与 legacy 语义相反），调用侧必须回落。
fn ready_snapshot_scope_id(
    conn: &Connection,
    base_snapshot_id: Option<i64>,
) -> Result<Option<i64>, ViewApiError> {
    let Some(base) = base_snapshot_id else {
        return Ok(None);
    };
    let scope_key = format!("snapshot:{base}");
    conn.query_row(
        "SELECT scope_id FROM resolution_scopes
         WHERE kind = 'snapshot' AND scope_key = ?1 AND status = 'ready'",
        params![scope_key],
        |r| r.get(0),
    )
    .optional()
    .map_err(sql_err)
}

/// workspace 视图内的已解析边（caller 必须落在视图路径集内）。
///
/// legacy `call_versions` 行归属于「调用所在文件」，故按 caller 归属过滤；
/// 跨 workspace 的共享 snapshot 不会把别的 workspace 调用计入本 workspace。
fn load_view_edges(
    conn: &Connection,
    scope_id: i64,
    view_paths: &HashSet<i64>,
) -> Result<Vec<ResolvedEdge>, ViewApiError> {
    let mut stmt = conn
        .prepare(
            "SELECT caller_path_id, caller_parse_id, caller_local_id,
                    callee_path_id, callee_parse_id, callee_local_id,
                    callee_external_text, call_line
             FROM resolved_edges WHERE scope_id = ?1",
        )
        .map_err(sql_err)?;
    let rows = stmt
        .query_map(params![scope_id], |r| {
            Ok(ResolvedEdge {
                caller_path_id: r.get(0)?,
                caller_parse_id: r.get(1)?,
                caller_local_id: r.get(2)?,
                callee_path_id: r.get(3)?,
                callee_parse_id: r.get(4)?,
                callee_local_id: r.get(5)?,
                callee_external_text: r.get(6)?,
                call_line: r.get(7)?,
            })
        })
        .map_err(sql_err)?;
    let mut out = Vec::new();
    for row in rows {
        let edge = row.map_err(sql_err)?;
        if view_paths.contains(&edge.caller_path_id) {
            out.push(edge);
        }
    }
    Ok(out)
}

/// 一条已解析边在 **legacy 身份口径**下的投影。
struct ViewEdgeIdentity {
    caller_qn: String,
    callee_qn: String,
}

/// 把视图内边批量还原为 legacy 身份（QN / rel_path / module_path）。
///
/// 仅保留 legacy 会计入的边：`callee_qualified != ''`（即有 callee 三元组）。
/// 任一端点在 `blob_symbols` / `paths` 中缺失时返回 `Ok(None)`——静默丢行
/// 会让计数与 legacy 不等价，必须回落。
fn load_view_edge_identities(
    conn: &Connection,
    scope_id: i64,
    view_paths: &HashSet<i64>,
) -> Result<Option<Vec<ViewEdgeIdentity>>, ViewApiError> {
    let edges = load_view_edges(conn, scope_id, view_paths)?;
    let mut keys: Vec<(i64, i64)> = Vec::new();
    let mut path_ids: Vec<i64> = Vec::new();
    for edge in &edges {
        keys.push((edge.caller_parse_id, edge.caller_local_id));
        path_ids.push(edge.caller_path_id);
        if let (Some(cp), Some(cl)) = (edge.callee_parse_id, edge.callee_local_id) {
            keys.push((cp, cl));
        }
        if let Some(cp) = edge.callee_path_id {
            path_ids.push(cp);
        }
    }
    keys.sort_unstable();
    keys.dedup();
    path_ids.sort_unstable();
    path_ids.dedup();
    let names = load_symbol_names(conn, &keys)?;
    let rels = load_path_rels(conn, &path_ids)?;

    let mut out = Vec::new();
    for edge in &edges {
        let (Some(callee_path_id), Some(callee_parse_id), Some(callee_local_id)) = (
            edge.callee_path_id,
            edge.callee_parse_id,
            edge.callee_local_id,
        ) else {
            // legacy 口径：callee_qualified 为空的行不计入
            continue;
        };
        let Some((_, caller_lqn)) = names.get(&(edge.caller_parse_id, edge.caller_local_id)) else {
            return Ok(None);
        };
        let Some((_, callee_lqn)) = names.get(&(callee_parse_id, callee_local_id)) else {
            return Ok(None);
        };
        let Some(caller_rel) = rels.get(&edge.caller_path_id) else {
            return Ok(None);
        };
        let Some(callee_rel) = rels.get(&callee_path_id) else {
            return Ok(None);
        };
        out.push(ViewEdgeIdentity {
            caller_qn: legacy_view_qn(caller_rel, caller_lqn),
            callee_qn: legacy_view_qn(callee_rel, callee_lqn),
        });
    }
    Ok(Some(out))
}

/// `get_top_callers` K 层切面（复刻 `query_compat_handlers::handle_get_top_callers`）。
///
/// 分组键 `callee_qualified`，`caller_count = COUNT(DISTINCT caller_qualified)`、
/// `call_count = COUNT(*)`；`module_filter` 走 `%filter%` 子串 LIKE。
/// `Ok(None)`：无 ready scope、边集为空、端点身份缺失（任一都不能等价产出）。
pub fn top_callers(
    store: &BlobStore,
    workspace_id: i64,
    base_snapshot_id: Option<i64>,
    scope_prefix: &str,
    module_filter: &str,
    limit: i64,
) -> Result<Option<Value>, ViewApiError> {
    let files = view_files(store, workspace_id, base_snapshot_id, scope_prefix)?;
    let view_paths: HashSet<i64> = files.iter().map(|f| f.path_id).collect();
    let conn = store.conn().lock().expect("blob store 连接锁");
    let Some(scope_id) = ready_snapshot_scope_id(&conn, base_snapshot_id)? else {
        return Ok(None);
    };
    let Some(identities) = load_view_edge_identities(&conn, scope_id, &view_paths)? else {
        return Ok(None);
    };
    drop(conn);
    if identities.is_empty() {
        // 无法区分「确实无调用」与「解析未产出被调信息」，按 fail-closed 回落
        return Ok(None);
    }

    let pattern = if module_filter.is_empty() {
        None
    } else {
        Some(legacy_like_pattern(module_filter))
    };
    let mut agg: BTreeMap<String, (HashSet<String>, i64)> = BTreeMap::new();
    for edge in &identities {
        if let Some(p) = &pattern {
            if !legacy_like_match(&edge.callee_qn, p) {
                continue;
            }
        }
        let entry = agg.entry(edge.callee_qn.clone()).or_default();
        entry.0.insert(edge.caller_qn.clone());
        entry.1 += 1;
    }
    // legacy 仅按 caller_count DESC；并列时 SQLite 顺序不确定，这里补
    // (call_count DESC, qualified_name ASC) 以保证可重复（非语义变更）
    let mut rows: Vec<(String, i64, i64)> = agg
        .into_iter()
        .map(|(qn, (callers, calls))| (qn, callers.len() as i64, calls))
        .collect();
    rows.sort_by(|a, b| b.1.cmp(&a.1).then(b.2.cmp(&a.2)).then(a.0.cmp(&b.0)));
    let out: Vec<Value> = rows
        .into_iter()
        .take(limit.max(0) as usize)
        .map(|(qn, caller_count, call_count)| {
            json!({
                "qualified_name": qn,
                "caller_count": caller_count,
                "call_count": call_count,
            })
        })
        .collect();
    Ok(Some(Value::Array(out)))
}

/// `get_call_heatmap` K 层切面（复刻 `handle_get_call_heatmap`）。
///
/// **保留 legacy 的同文件口径**：legacy SQL 用 `fsv.file_version_id = fv.id`
/// 把被调方限定在调用方同一 file_version 内（跨文件调用不计入，属既有行为），
/// 故此处只统计 `caller_path_id == callee_path_id` 的边。
/// `group_by` 非 `module|file` 时 legacy 返回空数组，本函数返回 `Ok(None)` 回落。
pub fn call_heatmap(
    store: &BlobStore,
    workspace_id: i64,
    base_snapshot_id: Option<i64>,
    scope_prefix: &str,
    group_by: &str,
    top_n: i64,
) -> Result<Option<Value>, ViewApiError> {
    if group_by != "module" && group_by != "file" {
        return Ok(None);
    }
    let files = view_files(store, workspace_id, base_snapshot_id, scope_prefix)?;
    let view_paths: HashSet<i64> = files.iter().map(|f| f.path_id).collect();
    let conn = store.conn().lock().expect("blob store 连接锁");
    let Some(scope_id) = ready_snapshot_scope_id(&conn, base_snapshot_id)? else {
        return Ok(None);
    };
    let edges = load_view_edges(&conn, scope_id, &view_paths)?;
    let mut keys: Vec<(i64, i64)> = Vec::new();
    let mut path_ids: Vec<i64> = Vec::new();
    for edge in &edges {
        keys.push((edge.caller_parse_id, edge.caller_local_id));
        path_ids.push(edge.caller_path_id);
        if let (Some(cp), Some(cl)) = (edge.callee_parse_id, edge.callee_local_id) {
            keys.push((cp, cl));
        }
        if let Some(cp) = edge.callee_path_id {
            path_ids.push(cp);
        }
    }
    keys.sort_unstable();
    keys.dedup();
    path_ids.sort_unstable();
    path_ids.dedup();
    let names = load_symbol_names(&conn, &keys)?;
    let rels = load_path_rels(&conn, &path_ids)?;
    drop(conn);

    // group key → (总调用数, caller 集合, callee 集合)
    let mut agg: BTreeMap<String, (i64, HashSet<String>, HashSet<String>)> = BTreeMap::new();
    for edge in &edges {
        let (Some(callee_path_id), Some(callee_parse_id), Some(callee_local_id)) = (
            edge.callee_path_id,
            edge.callee_parse_id,
            edge.callee_local_id,
        ) else {
            continue;
        };
        if callee_path_id != edge.caller_path_id {
            // legacy 同文件 join 口径
            continue;
        }
        let (Some((_, caller_lqn)), Some((_, callee_lqn))) = (
            names.get(&(edge.caller_parse_id, edge.caller_local_id)),
            names.get(&(callee_parse_id, callee_local_id)),
        ) else {
            return Ok(None);
        };
        let (Some(caller_rel), Some(callee_rel)) =
            (rels.get(&edge.caller_path_id), rels.get(&callee_path_id))
        else {
            return Ok(None);
        };
        let group_key = if group_by == "module" {
            legacy_module_path(callee_rel)
        } else {
            callee_rel.clone()
        };
        if group_key.is_empty() {
            continue;
        }
        let entry = agg.entry(group_key).or_default();
        entry.0 += 1;
        entry.1.insert(legacy_view_qn(caller_rel, caller_lqn));
        entry.2.insert(legacy_view_qn(callee_rel, callee_lqn));
    }
    if agg.is_empty() {
        return Ok(None);
    }
    let mut rows: Vec<(String, i64, i64, i64)> = agg
        .into_iter()
        .map(|(group, (total, callers, callees))| {
            (group, total, callers.len() as i64, callees.len() as i64)
        })
        .collect();
    rows.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    // legacy 先按 top_n*2 取、再截断 top_n（保持等价输出上限）
    let fetch_limit = (top_n * 2).clamp(1, MAX_QUERY_ROWS);
    let out: Vec<Value> = rows
        .into_iter()
        .take(fetch_limit as usize)
        .take(top_n.max(0) as usize)
        .map(|(group, total_calls, unique_callers, unique_callees)| {
            json!({
                "group": group,
                "total_calls": total_calls,
                "unique_callers": unique_callers,
                "unique_callees": unique_callees,
            })
        })
        .collect();
    Ok(Some(Value::Array(out)))
}

/// `get_orphan_symbols` K 层切面（复刻 `handle_get_orphan_symbols`）。
///
/// 语义 = 「符号集 − 被调集合」。无 ready scope / 边集为空时被调集合不可信
/// （会把全部符号误判为孤儿）⇒ `Ok(None)` 回落。
pub fn orphan_symbols(
    store: &BlobStore,
    workspace_id: i64,
    base_snapshot_id: Option<i64>,
    scope_prefix: &str,
    kind: &str,
    module_filter: &str,
    limit: i64,
) -> Result<Option<Value>, ViewApiError> {
    let scanned = scan_view_symbols(store, workspace_id, base_snapshot_id, scope_prefix)?;
    let view_paths: HashSet<i64> = scanned.iter().map(|s| s.path_id).collect();
    let conn = store.conn().lock().expect("blob store 连接锁");
    let Some(scope_id) = ready_snapshot_scope_id(&conn, base_snapshot_id)? else {
        return Ok(None);
    };
    let Some(identities) = load_view_edge_identities(&conn, scope_id, &view_paths)? else {
        return Ok(None);
    };
    drop(conn);
    if identities.is_empty() {
        return Ok(None);
    }
    let called: HashSet<String> = identities.into_iter().map(|e| e.callee_qn).collect();

    let pattern = if module_filter.is_empty() {
        None
    } else {
        Some(legacy_like_pattern(module_filter))
    };
    // legacy `SELECT DISTINCT (qualified_name, module_path, name, kind)`
    // 决策 4：行内附对外身份；DISTINCT 折叠口径不变，代表元按
    // `(rel_path, local_id)` 最小确定性选取。
    let mut rows: BTreeMap<(String, String, String, String), (String, i64, SymbolIdentity)> =
        BTreeMap::new();
    for entry in &scanned {
        if entry.symbol.kind != kind {
            continue;
        }
        let qn = legacy_view_qn(&entry.rel_path, &entry.symbol.local_qualified_name);
        if called.contains(&qn) {
            continue;
        }
        let module_path = legacy_module_path(&entry.rel_path);
        if let Some(p) = &pattern {
            if !legacy_like_match(&module_path, p) {
                continue;
            }
        }
        let key = (
            module_path,
            qn,
            entry.symbol.name.clone(),
            entry.symbol.kind.clone(),
        );
        let candidate = (
            entry.rel_path.clone(),
            entry.symbol.local_id,
            SymbolIdentity::new(
                entry.symbol.symbol_hash.clone(),
                SymbolLocator::new(
                    entry.rel_path.clone(),
                    entry.symbol.start_line,
                    entry.symbol.end_line,
                ),
            ),
        );
        match rows.get(&key) {
            Some((rel, local_id, _))
                if (rel.as_str(), *local_id)
                    <= (candidate.0.as_str(), candidate.1) => {}
            _ => {
                rows.insert(key, candidate);
            }
        }
    }
    // legacy `ORDER BY fsv.module_path, fsv.qualified_name`
    let out: Vec<Value> = rows
        .into_iter()
        .take(limit.max(0) as usize)
        .map(|((module_path, qn, name, kind), (_, _, identity))| {
            let mut value = json!({
                "qualified_name": qn,
                "module_path": module_path,
                "name": name,
                "kind": kind,
            });
            if let (Value::Object(map), Value::Object(id)) = (&mut value, identity.to_json()) {
                for (k, v) in id {
                    map.insert(k, v);
                }
            }
            value
        })
        .collect();
    Ok(Some(Value::Array(out)))
}

/// `get_deepest_functions` K 层切面（复刻 `handle_get_deepest_functions`）。
///
/// 依赖 `blob_symbols.depth`；视图内没有任何 `depth >= 0` 的符号时
/// （深度未计算）`Ok(None)` 回落——否则会与 legacy 的 `depth >= 0` 行集不等价。
pub fn deepest_functions(
    store: &BlobStore,
    workspace_id: i64,
    base_snapshot_id: Option<i64>,
    scope_prefix: &str,
    kind: &str,
    module_filter: &str,
    limit: i64,
) -> Result<Option<Value>, ViewApiError> {
    let scanned = scan_view_symbols(store, workspace_id, base_snapshot_id, scope_prefix)?;
    if !scanned.iter().any(|s| s.symbol.depth >= 0) {
        return Ok(None);
    }
    let pattern = if module_filter.is_empty() {
        None
    } else {
        Some(legacy_like_pattern(module_filter))
    };
    // legacy `SELECT DISTINCT (qualified_name, module_path, depth, kind)`
    // 决策 4：行内附对外身份；DISTINCT 折叠口径不变，代表元按
    // `(rel_path, local_id)` 最小确定性选取。
    let mut rows: BTreeMap<(i64, String, String, String), (String, i64, SymbolIdentity)> =
        BTreeMap::new();
    for entry in &scanned {
        if entry.symbol.kind != kind || entry.symbol.depth < 0 {
            continue;
        }
        let module_path = legacy_module_path(&entry.rel_path);
        if let Some(p) = &pattern {
            if !legacy_like_match(&module_path, p) {
                continue;
            }
        }
        let key = (
            entry.symbol.depth,
            legacy_view_qn(&entry.rel_path, &entry.symbol.local_qualified_name),
            module_path,
            entry.symbol.kind.clone(),
        );
        let candidate = (
            entry.rel_path.clone(),
            entry.symbol.local_id,
            SymbolIdentity::new(
                entry.symbol.symbol_hash.clone(),
                SymbolLocator::new(
                    entry.rel_path.clone(),
                    entry.symbol.start_line,
                    entry.symbol.end_line,
                ),
            ),
        );
        match rows.get(&key) {
            Some((rel, local_id, _))
                if (rel.as_str(), *local_id)
                    <= (candidate.0.as_str(), candidate.1) => {}
            _ => {
                rows.insert(key, candidate);
            }
        }
    }
    // legacy `ORDER BY fsv.depth DESC, fsv.qualified_name`
    let mut ordered: Vec<((i64, String, String, String), (String, i64, SymbolIdentity))> =
        rows.into_iter().collect();
    ordered.sort_by(|a, b| b.0 .0.cmp(&a.0 .0).then(a.0 .1.cmp(&b.0 .1)));
    let out: Vec<Value> = ordered
        .into_iter()
        .take(limit.max(0) as usize)
        .map(|((depth, qn, module_path, kind), (_, _, identity))| {
            let mut value = json!({
                "qualified_name": qn,
                "module_path": module_path,
                "depth": depth,
                "kind": kind,
            });
            if let (Value::Object(map), Value::Object(id)) = (&mut value, identity.to_json()) {
                for (k, v) in id {
                    map.insert(k, v);
                }
            }
            value
        })
        .collect();
    Ok(Some(Value::Array(out)))
}

/// `get_comment_coverage` K 层切面：**无等价来源，恒 `Ok(None)`**。
///
/// legacy 口径依赖 `symbol_contents.has_comment` / `comment_content`
/// （解析期 doc 注释标志）；K 层 `blob_symbols` 无该列，H 层 `comments` 是
/// 人工注释（`comment_type`）且当前 0 行，语义不等价。
/// 结构缺口 G-B3-3 归 CG-C3 / schema 扩展卡（`blob_symbols` 增列或独立
/// parse-comment 表）。保留该入口是为了让接线侧有显式回落契约，
/// 避免出现「以为切了但恒空」的静默差异。
pub fn comment_coverage() -> Result<Option<Value>, ViewApiError> {
    Ok(None)
}

// ============================================
// 测试
// ============================================

#[cfg(test)]
mod tests {
    use super::super::overlay::refresh_overlay;
    use super::super::snapshot_git::build_snapshot;
    use super::*;
    use std::path::Path;
    use std::process::Command;

    fn temp_store() -> (tempfile::TempDir, BlobStore) {
        let dir = tempfile::tempdir().expect("tempdir");
        let conn = rusqlite::Connection::open(dir.path().join("graph.db")).expect("open");
        let store = BlobStore::open_with_schema(conn).expect("store");
        (dir, store)
    }

    fn git(root: &Path, args: &[&str]) {
        let out = Command::new("git")
            .arg("-C")
            .arg(root)
            .args(args)
            .output()
            .expect("git");
        assert!(
            out.status.success(),
            "git {:?} 失败: {}",
            args,
            String::from_utf8_lossy(&out.stderr)
        );
    }

    fn init_repo(root: &Path) {
        std::fs::create_dir_all(root).expect("mkdir");
        git(root, &["init", "-q"]);
        git(root, &["config", "user.email", "t@example.com"]);
        git(root, &["config", "user.name", "t"]);
    }

    fn commit_all(root: &Path, msg: &str) {
        git(root, &["add", "-A"]);
        git(root, &["commit", "-q", "-m", msg]);
    }

    fn write_file(root: &Path, rel: &str, content: &str) {
        let p = root.join(rel);
        if let Some(parent) = p.parent() {
            std::fs::create_dir_all(parent).expect("mkdir");
        }
        std::fs::write(p, content).expect("write");
    }

    fn rules() -> crate::daemon::ignore_rules::IgnoreRules {
        crate::daemon::ignore_rules::IgnoreRules::from_patterns(vec!["*.log".to_string()])
    }

    fn paths_of(entries: &[ViewFileEntry]) -> Vec<String> {
        entries.iter().map(|e| e.rel_path.clone()).collect()
    }

    #[test]
    fn view_files_base_snapshot_returns_path_id_and_parses() {
        let (dir, store) = temp_store();
        let root = dir.path().join("ws");
        init_repo(&root);
        write_file(&root, "main.rs", "fn main() {}\n");
        write_file(&root, "sub/lib.rs", "fn lib() {}\n");
        commit_all(&root, "init");
        let snap = build_snapshot(&store, &root, 1, "HEAD", &rules()).expect("snapshot");

        let entries = view_files(&store, 7, Some(snap.snapshot_id), "").expect("view");
        assert_eq!(paths_of(&entries), vec!["main.rs", "sub/lib.rs"]);

        for e in &entries {
            // path_id 已解析且非零；blob_id 与 parses 均已给出
            assert!(e.path_id > 0, "path_id: {}", e.rel_path);
            assert!(e.blob_id > 0, "blob_id: {}", e.rel_path);
            assert_eq!(e.parses.len(), 1, "parses: {}", e.rel_path);
            let p = &e.parses[0];
            assert_eq!(p.language, "rust");
            assert_eq!(p.status, "ok");
            assert!(p.parse_id > 0);
        }
        // 不同路径不同 blob，parse_id 亦不同
        assert_ne!(entries[0].blob_id, entries[1].blob_id);
        assert_ne!(entries[0].parses[0].parse_id, entries[1].parses[0].parse_id);
    }

    #[test]
    fn view_files_overlay_override_and_deletion() {
        let (dir, store) = temp_store();
        let root = dir.path().join("ws");
        init_repo(&root);
        write_file(&root, "main.rs", "fn main() {}\n");
        write_file(&root, "gone.rs", "fn gone() {}\n");
        commit_all(&root, "init");
        let snap = build_snapshot(&store, &root, 1, "HEAD", &rules()).expect("snapshot");
        let base = view_files(&store, 7, Some(snap.snapshot_id), "").expect("base view");
        assert_eq!(paths_of(&base), vec!["gone.rs", "main.rs"]);

        // overlay：改 main.rs + 删 gone.rs
        write_file(&root, "main.rs", "fn main_changed() {}\n");
        std::fs::remove_file(root.join("gone.rs")).expect("rm");
        refresh_overlay(&store, &root, 7, &rules()).expect("overlay");

        let entries = view_files(&store, 7, Some(snap.snapshot_id), "").expect("view");
        assert_eq!(paths_of(&entries), vec!["main.rs"]);
        // 覆盖后 blob 与 parse 都换新
        let base_main = base
            .iter()
            .find(|e| e.rel_path == "main.rs")
            .expect("base main");
        assert_ne!(entries[0].blob_id, base_main.blob_id);
        assert_ne!(entries[0].parses[0].parse_id, base_main.parses[0].parse_id);
        // path_id 稳定（同一 rel_path）
        assert_eq!(entries[0].path_id, base_main.path_id);
    }

    #[test]
    fn view_files_missing_snapshot_fails_closed() {
        let (_dir, store) = temp_store();
        let err = view_files(&store, 7, Some(999_999), "").expect_err("must fail");
        assert_eq!(err.code, workspace_view::E_WORKSPACE_VIEW_FAILED);
        assert!(err.message.contains("不存在"));
    }

    #[test]
    fn view_files_scope_prefix_boundary() {
        let (dir, store) = temp_store();
        let root = dir.path().join("ws");
        init_repo(&root);
        write_file(&root, "top.rs", "fn top() {}\n");
        write_file(&root, "sub/lib.rs", "fn lib() {}\n");
        write_file(&root, "sub/deep/a.rs", "fn a() {}\n");
        write_file(&root, "sub2/other.rs", "fn other() {}\n");
        commit_all(&root, "init");
        let snap = build_snapshot(&store, &root, 1, "HEAD", &rules()).expect("snapshot");

        let all = view_files(&store, 7, Some(snap.snapshot_id), "").expect("all");
        assert_eq!(
            paths_of(&all),
            vec!["sub/deep/a.rs", "sub/lib.rs", "sub2/other.rs", "top.rs"]
        );

        // "sub" 含嵌套但不含 sub2
        let sub = view_files(&store, 7, Some(snap.snapshot_id), "sub").expect("sub");
        assert_eq!(paths_of(&sub), vec!["sub/deep/a.rs", "sub/lib.rs"]);

        // 非法前缀 fail-closed（沿用 files_of 校验）
        let err = view_files(&store, 7, Some(snap.snapshot_id), "sub/").expect_err("must fail");
        assert_eq!(err.code, workspace_view::E_WORKSPACE_VIEW_FAILED);
    }

    #[test]
    fn view_files_reports_non_ok_parse_status() {
        let (dir, store) = temp_store();
        // 解析体量阈值压到 1 字节 ⇒ 已入库 blob 记为 skipped_too_large，
        // 视图层不得隐藏非 ok 状态（披露 2）
        store.set_max_parse_bytes(1);
        let root = dir.path().join("ws");
        init_repo(&root);
        write_file(&root, "big.rs", "fn big() {}\n");
        commit_all(&root, "init");
        let snap = build_snapshot(&store, &root, 1, "HEAD", &rules()).expect("snapshot");

        let entries = view_files(&store, 7, Some(snap.snapshot_id), "").expect("view");
        assert_eq!(paths_of(&entries), vec!["big.rs"]);
        assert!(entries[0].blob_id > 0);
        assert_eq!(entries[0].parses.len(), 1);
        assert_eq!(entries[0].parses[0].status, "skipped_too_large");
    }

    #[test]
    fn file_symbols_returns_symbols_sorted_by_start_line() {
        let (dir, store) = temp_store();
        let root = dir.path().join("ws");
        init_repo(&root);
        write_file(&root, "lib.rs", "fn alpha() {}\nstruct Beta {}\n");
        commit_all(&root, "init");
        let snap = build_snapshot(&store, &root, 1, "HEAD", &rules()).expect("snapshot");

        let symbols =
            file_symbols(&store, 7, Some(snap.snapshot_id), "", "lib.rs").expect("query");
        let symbols = symbols.expect("文件存在且有 ok parse");
        let names: Vec<&str> = symbols.iter().map(|s| s.name.as_str()).collect();
        assert!(names.contains(&"alpha"), "names: {names:?}");
        assert!(names.contains(&"Beta"), "names: {names:?}");
        // 按 (start_line, start_col) 升序（与旧 ORDER BY s.start_line 对齐）
        let lines: Vec<i64> = symbols.iter().map(|s| s.start_line).collect();
        let mut sorted = lines.clone();
        sorted.sort_unstable();
        assert_eq!(lines, sorted);
        // K 层必填列非空
        for s in &symbols {
            assert!(!s.symbol_hash.is_empty());
            assert!(!s.kind.is_empty());
        }
    }

    // ========================================
    // CG-C3：符号身份契约（cutover-plan §9 决策 4）
    // ========================================

    #[test]
    fn symbol_identity_json_has_no_internal_identity() {
        let hash = "a".repeat(64);
        let identity = SymbolIdentity::new(hash.clone(), SymbolLocator::new("lib.rs", 3, 7));
        let value = identity.to_json();
        // symbol_id 值恒等于 symbol_hash
        assert_eq!(value["symbol_id"], hash);
        assert_eq!(value["symbol_hash"], hash);
        assert_eq!(
            value["locator"],
            json!({"path": "lib.rs", "start_line": 3, "end_line": 7})
        );
        // 内部身份 (parse_id, local_id) 不出现在对外载荷
        assert!(value.get("local_id").is_none());
        assert!(value.get("parse_id").is_none());
        assert!(value.get("id").is_none());
    }

    #[test]
    fn resolve_symbol_hash_by_locator_round_trips_with_file_symbols() {
        let (dir, store) = temp_store();
        let root = dir.path().join("ws");
        init_repo(&root);
        write_file(&root, "lib.rs", "fn alpha() {}\n\nfn beta() {}\n");
        commit_all(&root, "init");
        let snap = build_snapshot(&store, &root, 1, "HEAD", &rules()).expect("snapshot");

        let symbols =
            file_symbols(&store, 7, Some(snap.snapshot_id), "", "lib.rs")
                .expect("query")
                .expect("ok parse");
        assert_eq!(symbols.len(), 2);
        for s in &symbols {
            let resolved = resolve_symbol_hash_by_locator(
                &store,
                7,
                Some(snap.snapshot_id),
                "",
                "lib.rs",
                s.start_line,
                s.end_line,
            )
            .expect("resolve");
            assert_eq!(
                resolved.as_deref(),
                Some(s.symbol_hash.as_str()),
                "locator → symbol_id 往返失败: {}",
                s.name
            );
        }
        // 行范围无命中
        assert_eq!(
            resolve_symbol_hash_by_locator(&store, 7, Some(snap.snapshot_id), "", "lib.rs", 900, 901)
                .expect("resolve"),
            None
        );
        // 路径不存在
        assert_eq!(
            resolve_symbol_hash_by_locator(&store, 7, Some(snap.snapshot_id), "", "nope.rs", 1, 1)
                .expect("resolve"),
            None
        );
    }

    #[test]
    fn symbol_id_stable_in_snapshot_and_semantics_across_snapshots() {
        let (dir, store) = temp_store();
        let root = dir.path().join("ws");
        init_repo(&root);
        write_file(&root, "lib.rs", "fn stable() {}\nfn changing() { 1; }\n");
        commit_all(&root, "init");
        let snap1 = build_snapshot(&store, &root, 1, "HEAD", &rules()).expect("snapshot1");

        let syms1 = file_symbols(&store, 7, Some(snap1.snapshot_id), "", "lib.rs")
            .expect("query")
            .expect("ok parse");
        let stable1 = syms1
            .iter()
            .find(|s| s.name == "stable")
            .expect("stable")
            .clone();
        let changing1 = syms1
            .iter()
            .find(|s| s.name == "changing")
            .expect("changing")
            .clone();
        // 同 snapshot 内确定性：重复查询同 id
        let syms1b = file_symbols(&store, 7, Some(snap1.snapshot_id), "", "lib.rs")
            .expect("query")
            .expect("ok parse");
        assert_eq!(
            syms1b
                .iter()
                .find(|s| s.name == "stable")
                .expect("stable")
                .symbol_hash,
            stable1.symbol_hash
        );
        // 身份三键：symbol_id == symbol_hash，locator 指向本文件行范围
        let identity1 = stable1.identity("lib.rs");
        assert_eq!(identity1.symbol_id, identity1.symbol_hash);
        assert_eq!(identity1.locator.path, "lib.rs");
        assert_eq!(identity1.locator.start_line, stable1.start_line);
        assert_eq!(identity1.locator.end_line, stable1.end_line);

        // 仅改 changing 的函数体（stable 正文不变）
        write_file(&root, "lib.rs", "fn stable() {}\nfn changing() { 2; }\n");
        commit_all(&root, "changing body");
        let snap2 = build_snapshot(&store, &root, 1, "HEAD", &rules()).expect("snapshot2");
        let syms2 = file_symbols(&store, 7, Some(snap2.snapshot_id), "", "lib.rs")
            .expect("query")
            .expect("ok parse");
        let stable2 = syms2.iter().find(|s| s.name == "stable").expect("stable");
        let changing2 = syms2.iter().find(|s| s.name == "changing").expect("changing");

        // 正文不变 ⇒ 跨 snapshot 身份稳定
        assert_eq!(
            stable1.symbol_hash, stable2.symbol_hash,
            "正文不变必须保持同一 symbol_id"
        );
        // 正文变更 ⇒ 身份变更
        assert_ne!(
            changing1.symbol_hash, changing2.symbol_hash,
            "正文变更必须产生新的 symbol_id"
        );
    }

    #[test]
    fn callers_and_b3_rows_carry_symbol_identity() {
        let (_dir, store, snap_id) = fixture_with_edges();

        // callers：每条边带调用方身份（id/hash 一致 + locator 指向调用方文件）
        let edges = symbol_callers(&store, 7, Some(snap_id), "", "callee", Some("lib.callee"))
            .expect("callers");
        assert_eq!(edges.len(), 2);
        for e in &edges {
            assert_eq!(e.caller_identity.symbol_id, e.caller_identity.symbol_hash);
            assert_eq!(e.caller_identity.locator.path, e.caller_file);
            assert!(e.caller_identity.locator.start_line >= 1);
        }

        // deepest：生产态 depth 恒 -1（B3 已披露），temp store 置 0 后校验身份字段
        {
            let conn = store.conn().lock().expect("lock");
            conn.execute("UPDATE blob_symbols SET depth = 0", rusqlite::params![])
                .expect("set depth");
        }
        let deepest = deepest_functions(&store, 7, Some(snap_id), "", "fn", "", 100)
            .expect("deepest")
            .expect("depth>=0 可产出");
        let rows = deepest.as_array().expect("array");
        assert!(!rows.is_empty());
        for row in rows {
            let sid = row["symbol_id"].as_str().expect("symbol_id");
            assert_eq!(Some(sid), row["symbol_hash"].as_str());
            assert!(row["locator"]["path"].as_str().is_some());
            assert!(row["locator"]["start_line"].as_i64().unwrap_or(0) >= 1);
        }

        // orphan：ready scope 下产出，行内同样带身份
        let orphans = orphan_symbols(&store, 7, Some(snap_id), "", "fn", "", 100)
            .expect("orphan")
            .expect("ready scope 可产出");
        let orows = orphans.as_array().expect("array");
        assert!(!orows.is_empty());
        for row in orows {
            assert!(row["symbol_id"].as_str().is_some());
            assert!(row["locator"]["start_line"].as_i64().unwrap_or(0) >= 1);
        }
    }

    #[test]
    fn impact_layers_carry_symbol_identity() {
        let (_dir, store, snap_id) = fixture_with_edges();
        let (_legacy_dir, legacy) = legacy_db();

        let value = impact_report(
            &store,
            7,
            Some(snap_id),
            "",
            &legacy,
            42,
            "0000000000000001",
            3,
        )
        .expect("query")
        .expect("K 层可产出");
        let layers = value["layers"].as_array().expect("layers");
        let l0 = layers[0]["symbols"].as_array().expect("l0");
        // 决策 4：symbol_id 与本载荷 symbol_hash 同值（可往返），locator 来自 legacy 行号
        assert_eq!(l0[0]["symbol_id"], l0[0]["symbol_hash"]);
        assert_eq!(l0[0]["symbol_id"], "0000000000000001");
        assert_eq!(l0[0]["locator"]["path"], "lib.rs");
        assert_eq!(l0[0]["locator"]["start_line"], 1);
        assert_eq!(l0[0]["locator"]["end_line"], 1);
        let l1 = layers[1]["symbols"].as_array().expect("l1");
        assert_eq!(l1[0]["locator"]["path"], "lib.rs");
        assert_eq!(l1[0]["locator"]["end_line"], 2);
    }

    #[test]
    fn file_symbols_nested_path_uses_parent_scope() {
        let (dir, store) = temp_store();
        let root = dir.path().join("ws");
        init_repo(&root);
        write_file(&root, "sub/lib.rs", "fn nested() {}\n");
        write_file(&root, "top.rs", "fn top() {}\n");
        commit_all(&root, "init");
        let snap = build_snapshot(&store, &root, 1, "HEAD", &rules()).expect("snapshot");

        let symbols =
            file_symbols(&store, 7, Some(snap.snapshot_id), "sub", "sub/lib.rs").expect("query");
        let symbols = symbols.expect("嵌套路径可定位");
        assert_eq!(symbols.len(), 1);
        assert_eq!(symbols[0].name, "nested");
    }

    #[test]
    fn file_symbols_outside_scope_is_none() {
        let (dir, store) = temp_store();
        let root = dir.path().join("ws");
        init_repo(&root);
        write_file(&root, "sub/lib.rs", "fn nested() {}\n");
        write_file(&root, "top.rs", "fn top() {}\n");
        commit_all(&root, "init");
        let snap = build_snapshot(&store, &root, 1, "HEAD", &rules()).expect("snapshot");

        // scope="sub" 时 top.rs 落在范围外 → None（不泄露范围外路径）
        let out =
            file_symbols(&store, 7, Some(snap.snapshot_id), "sub", "top.rs").expect("query");
        assert!(out.is_none(), "scope 外路径应返回 None");
    }

    #[test]
    fn file_symbols_missing_path_is_none() {
        let (dir, store) = temp_store();
        let root = dir.path().join("ws");
        init_repo(&root);
        write_file(&root, "lib.rs", "fn alpha() {}\n");
        commit_all(&root, "init");
        let snap = build_snapshot(&store, &root, 1, "HEAD", &rules()).expect("snapshot");

        let out = file_symbols(&store, 7, Some(snap.snapshot_id), "", "nope.rs").expect("query");
        assert!(out.is_none(), "不存在的路径应返回 None（回落旧路径）");
    }

    #[test]
    fn file_symbols_without_ok_parse_is_none() {
        let (dir, store) = temp_store();
        store.set_max_parse_bytes(1);
        let root = dir.path().join("ws");
        init_repo(&root);
        write_file(&root, "big.rs", "fn big() {}\n");
        commit_all(&root, "init");
        let snap = build_snapshot(&store, &root, 1, "HEAD", &rules()).expect("snapshot");

        let out = file_symbols(&store, 7, Some(snap.snapshot_id), "", "big.rs").expect("query");
        assert!(out.is_none(), "无 ok parse 应返回 None（回落旧路径）");
    }

    #[test]
    fn file_symbols_rejects_invalid_rel_path() {
        let (_dir, store) = temp_store();
        for bad in ["/abs.rs", "a\\b.rs", "sub/", "a/../b.rs", ""] {
            let out = file_symbols(&store, 7, None, "", bad).expect("query");
            assert!(out.is_none(), "非法 rel_path {bad:?} 应返回 None");
        }
    }

    #[test]
    fn raw_calls_returns_calls_for_ok_parse() {
        let (dir, store) = temp_store();
        let root = dir.path().join("ws");
        init_repo(&root);
        write_file(
            &root,
            "lib.rs",
            "fn callee() {}\nfn caller() { callee(); }\n",
        );
        commit_all(&root, "init");
        let snap = build_snapshot(&store, &root, 1, "HEAD", &rules()).expect("snapshot");

        let calls = raw_calls(&store, 7, Some(snap.snapshot_id), "", "lib.rs").expect("query");
        let calls = calls.expect("文件存在且有 ok parse");
        assert!(!calls.is_empty(), "至少一条 raw call");
        let callees: Vec<&str> = calls.iter().map(|c| c.callee_text.as_str()).collect();
        assert!(callees.contains(&"callee"), "callees: {callees:?}");
        // 按 (call_line, call_ordinal) 升序（store 层保证）
        let keys: Vec<(i64, i64)> = calls
            .iter()
            .map(|c| (c.call_line, c.call_ordinal))
            .collect();
        let mut sorted = keys.clone();
        sorted.sort_unstable();
        assert_eq!(keys, sorted);
    }

    #[test]
    fn raw_calls_missing_path_is_none() {
        let (dir, store) = temp_store();
        let root = dir.path().join("ws");
        init_repo(&root);
        write_file(&root, "lib.rs", "fn alpha() {}\n");
        commit_all(&root, "init");
        let snap = build_snapshot(&store, &root, 1, "HEAD", &rules()).expect("snapshot");

        let out = raw_calls(&store, 7, Some(snap.snapshot_id), "", "nope.rs").expect("query");
        assert!(out.is_none(), "不存在的路径应返回 None");
    }

    #[test]
    fn raw_calls_without_ok_parse_is_none() {
        let (dir, store) = temp_store();
        store.set_max_parse_bytes(1);
        let root = dir.path().join("ws");
        init_repo(&root);
        write_file(&root, "big.rs", "fn big() {}\n");
        commit_all(&root, "init");
        let snap = build_snapshot(&store, &root, 1, "HEAD", &rules()).expect("snapshot");

        let out = raw_calls(&store, 7, Some(snap.snapshot_id), "", "big.rs").expect("query");
        assert!(out.is_none(), "无 ok parse 应返回 None");
    }

    #[test]
    fn raw_calls_outside_scope_is_none() {
        let (dir, store) = temp_store();
        let root = dir.path().join("ws");
        init_repo(&root);
        write_file(&root, "sub/lib.rs", "fn nested() {}\n");
        write_file(&root, "top.rs", "fn top() {}\n");
        commit_all(&root, "init");
        let snap = build_snapshot(&store, &root, 1, "HEAD", &rules()).expect("snapshot");

        let out = raw_calls(&store, 7, Some(snap.snapshot_id), "sub", "top.rs").expect("query");
        assert!(out.is_none(), "scope 外路径应返回 None");
    }

    #[test]
    fn raw_calls_rejects_invalid_rel_path() {
        let (_dir, store) = temp_store();
        for bad in ["/abs.rs", "a\\b.rs", "sub/", "a/../b.rs", ""] {
            let out = raw_calls(&store, 7, None, "", bad).expect("query");
            assert!(out.is_none(), "非法 rel_path {bad:?} 应返回 None");
        }
    }

    // ============================================
    // CG-B1：symbol_detail / symbol_callers
    // ============================================

    #[test]
    fn legacy_view_qn_follows_production_derivation() {
        // 生产实测口径：rel_path 去扩展名 + "." + local_qualified_name（斜杠保留）
        assert_eq!(
            legacy_view_qn("db/db_build.py", "BuildMixin"),
            "db/db_build.BuildMixin"
        );
        assert_eq!(
            legacy_view_qn("rust_ext/src/daemon/snapshot_state.rs", "BranchSymbol"),
            "rust_ext/src/daemon/snapshot_state.BranchSymbol"
        );
        assert_eq!(legacy_view_qn("cw.py", "main"), "cw.main");
        assert_eq!(
            legacy_view_qn("server/mcp_server.py", "ensure_cache"),
            "server/mcp_server.ensure_cache"
        );
        // 无扩展名 / 目录带点 / 隐藏文件
        assert_eq!(legacy_view_qn("Makefile", "target"), "Makefile.target");
        assert_eq!(legacy_view_qn("a.b/c.d", "x"), "a.b/c.x");
        assert_eq!(legacy_view_qn(".hidden", "x"), ".hidden.x");
        // module_path 同源：rel_path 去扩展名
        assert_eq!(legacy_module_path("db/db_build.py"), "db/db_build");
        assert_eq!(legacy_module_path("a.b/c.d"), "a.b/c");
    }

    #[test]
    fn symbol_detail_returns_main_fields_with_legacy_qn() {
        let (dir, store) = temp_store();
        let root = dir.path().join("ws");
        init_repo(&root);
        write_file(&root, "lib.rs", "fn alpha() {}\nstruct Beta {}\n");
        commit_all(&root, "init");
        let snap = build_snapshot(&store, &root, 1, "HEAD", &rules()).expect("snapshot");

        // lib.rs → 去扩展名 "lib"，顶级 fn alpha → legacy QN "lib.alpha"
        let detail = symbol_detail(&store, 7, Some(snap.snapshot_id), "", "lib.alpha")
            .expect("query")
            .expect("命中 alpha");
        assert_eq!(detail.qualified_name, "lib.alpha");
        assert_eq!(detail.module_path, "lib");
        assert_eq!(detail.name, "alpha");
        assert_eq!(detail.kind, "fn");
        assert_eq!(detail.file_path, "lib.rs");
        assert_eq!(detail.start_line, 1);
        assert!(detail.end_line >= detail.start_line);
        assert!(!detail.content_hash.is_empty());
        // 已披露差异：K 层无注释列
        assert!(!detail.has_comment);
        assert_eq!(detail.comment_content, "");
        // legacy 输出无 id/abs_path 键（类型层不携带）
        // 未命中 → None（回落旧路径）
        let miss =
            symbol_detail(&store, 7, Some(snap.snapshot_id), "", "lib.nope").expect("query");
        assert!(miss.is_none(), "不存在的 QN 应返回 None");
    }

    /// 公共夹具：两个文件 + 手工插 snapshot resolution scope 与两条已解析边。
    ///
    /// lib.rs：`fn callee()` / `fn caller() { callee(); }`（行 2）
    /// other.rs：`fn second() { callee(); }`（行 1）
    /// 边 1：lib.caller → lib.callee（行 2，同文件）
    /// 边 2：other.second → lib.callee（行 1，跨文件）
    fn fixture_with_edges() -> (tempfile::TempDir, BlobStore, i64) {
        let (dir, store) = temp_store();
        let root = dir.path().join("ws");
        init_repo(&root);
        write_file(&root, "lib.rs", "fn callee() {}\nfn caller() { callee(); }\n");
        write_file(&root, "other.rs", "fn second() { callee(); }\n");
        commit_all(&root, "init");
        let snap = build_snapshot(&store, &root, 1, "HEAD", &rules()).expect("snapshot");

        let entries = view_files(&store, 7, Some(snap.snapshot_id), "").expect("view");
        let lib = entries
            .iter()
            .find(|e| e.rel_path == "lib.rs")
            .expect("lib.rs")
            .clone();
        let other = entries
            .iter()
            .find(|e| e.rel_path == "other.rs")
            .expect("other.rs")
            .clone();
        let lib_parse = lib.parses[0].parse_id;
        let other_parse = other.parses[0].parse_id;
        let lib_syms =
            file_symbols(&store, 7, Some(snap.snapshot_id), "", "lib.rs")
                .expect("syms")
                .expect("ok parse");
        let callee = lib_syms.iter().find(|s| s.name == "callee").expect("callee");
        let caller = lib_syms.iter().find(|s| s.name == "caller").expect("caller");
        let other_syms =
            file_symbols(&store, 7, Some(snap.snapshot_id), "", "other.rs")
                .expect("syms")
                .expect("ok parse");
        let second = other_syms.iter().find(|s| s.name == "second").expect("second");

        let conn = store.conn().lock().expect("lock");
        conn.execute_batch(&format!(
            "INSERT INTO resolution_scopes (kind, scope_key, member_snapshots, status)
             VALUES ('snapshot', 'snapshot:{}', '[]', 'ready');
             INSERT INTO resolved_edges (scope_id, caller_snapshot_id, caller_path_id,
                                         caller_parse_id, caller_local_id,
                                         callee_symbol_hash,
                                         callee_path_id, callee_parse_id, callee_local_id,
                                         call_line, confidence)
             VALUES (1, {}, {}, {}, {}, '{}', {}, {}, {}, 2, 'exact'),
                    (1, {}, {}, {}, {}, '{}', {}, {}, {}, 1, 'exact');",
            snap.snapshot_id,
            snap.snapshot_id,
            lib.path_id,
            lib_parse,
            caller.local_id,
            callee.symbol_hash,
            lib.path_id,
            lib_parse,
            callee.local_id,
            snap.snapshot_id,
            other.path_id,
            other_parse,
            second.local_id,
            callee.symbol_hash,
            lib.path_id,
            lib_parse,
            callee.local_id,
        ))
        .expect("insert scopes + edges");
        drop(conn);
        (dir, store, snap.snapshot_id)
    }

    #[test]
    fn symbol_detail_assembles_calls_from_resolved_edges() {
        let (_dir, store, snap_id) = fixture_with_edges();

        // callee：两条入边（lib.caller 行 2 / other.second 行 1），无出边
        let detail = symbol_detail(&store, 7, Some(snap_id), "", "lib.callee")
            .expect("query")
            .expect("命中 callee");
        assert_eq!(detail.qualified_name, "lib.callee");
        assert!(detail.calls_out.is_empty());
        assert_eq!(detail.called_by.len(), 2);
        // 按 caller_name 排序：lib.caller < other.second
        assert_eq!(detail.called_by[0].caller_name, "lib.caller");
        assert_eq!(detail.called_by[0].caller_file, "lib.rs");
        assert_eq!(detail.called_by[0].call_line, 2);
        assert_eq!(detail.called_by[0].caller_hash, "");
        assert_eq!(detail.called_by[1].caller_name, "other.second");
        assert_eq!(detail.called_by[1].caller_file, "other.rs");
        assert_eq!(detail.called_by[1].call_line, 1);

        // caller：一条出边（解析对端派生完整 legacy QN），无入边
        let detail_caller = symbol_detail(&store, 7, Some(snap_id), "", "lib.caller")
            .expect("query")
            .expect("命中 caller");
        assert!(detail_caller.called_by.is_empty());
        assert_eq!(detail_caller.calls_out.len(), 1);
        assert_eq!(detail_caller.calls_out[0].target_name, "lib.callee");
        assert_eq!(detail_caller.calls_out[0].target_module, "lib");
        assert_eq!(detail_caller.calls_out[0].target_file, "lib.rs");
        assert_eq!(detail_caller.calls_out[0].call_line, 2);
    }

    #[test]
    fn symbol_detail_unresolved_callee_falls_back_to_external_text() {
        let (dir, store) = temp_store();
        let root = dir.path().join("ws");
        init_repo(&root);
        write_file(&root, "lib.rs", "fn caller() { mystery(); }\n");
        commit_all(&root, "init");
        let snap = build_snapshot(&store, &root, 1, "HEAD", &rules()).expect("snapshot");
        let entries = view_files(&store, 7, Some(snap.snapshot_id), "").expect("view");
        let lib = &entries[0];
        let lib_parse = lib.parses[0].parse_id;
        let lib_syms =
            file_symbols(&store, 7, Some(snap.snapshot_id), "", "lib.rs")
                .expect("syms")
                .expect("ok parse");
        let caller = lib_syms.iter().find(|s| s.name == "caller").expect("caller");

        let conn = store.conn().lock().expect("lock");
        conn.execute_batch(&format!(
            "INSERT INTO resolution_scopes (kind, scope_key, member_snapshots, status)
             VALUES ('snapshot', 'snapshot:{}', '[]', 'ready');
             INSERT INTO resolved_edges (scope_id, caller_snapshot_id, caller_path_id,
                                         caller_parse_id, caller_local_id,
                                         callee_external_text, call_line, confidence)
             VALUES (1, {}, {}, {}, {}, 'mystery()', 1, 'name_only');",
            snap.snapshot_id, snap.snapshot_id, lib.path_id, lib_parse, caller.local_id,
        ))
        .expect("insert external edge");
        drop(conn);

        let detail = symbol_detail(&store, 7, Some(snap.snapshot_id), "", "lib.caller")
            .expect("query")
            .expect("命中 caller");
        assert_eq!(detail.calls_out.len(), 1);
        assert_eq!(detail.calls_out[0].target_name, "mystery()");
        assert_eq!(detail.calls_out[0].target_module, "");
        assert_eq!(detail.calls_out[0].target_file, "");
        assert_eq!(detail.calls_out[0].call_line, 1);
    }

    #[test]
    fn symbol_detail_without_resolution_scope_has_empty_edges() {
        let (dir, store) = temp_store();
        let root = dir.path().join("ws");
        init_repo(&root);
        write_file(&root, "lib.rs", "fn callee() {}\nfn caller() { callee(); }\n");
        commit_all(&root, "init");
        let snap = build_snapshot(&store, &root, 1, "HEAD", &rules()).expect("snapshot");

        // 未插 resolution_scopes → 出边入边均空（K 层无调用数据，不报错）
        let detail = symbol_detail(&store, 7, Some(snap.snapshot_id), "", "lib.callee")
            .expect("query")
            .expect("命中 callee");
        assert!(detail.calls_out.is_empty());
        assert!(detail.called_by.is_empty());
    }

    #[test]
    fn symbol_callers_by_qualified_name_and_short_name() {
        let (_dir, store, snap_id) = fixture_with_edges();

        // qualified_name 分支：lib.callee 的两条入边，按 (caller_file, call_line) 排序
        let edges = symbol_callers(&store, 7, Some(snap_id), "", "callee", Some("lib.callee"))
            .expect("query");
        assert_eq!(edges.len(), 2);
        assert_eq!(edges[0].caller_name, "caller");
        assert_eq!(edges[0].caller_qualified_name, "lib.caller");
        assert_eq!(edges[0].caller_file, "lib.rs");
        assert_eq!(edges[0].caller_module, "lib");
        assert_eq!(edges[0].call_line, 2);
        assert!(!edges[0].is_cross_file, "同文件调用");
        assert_eq!(edges[1].caller_qualified_name, "other.second");
        assert_eq!(edges[1].caller_file, "other.rs");
        assert_eq!(edges[1].caller_module, "other");
        assert_eq!(edges[1].call_line, 1);
        assert!(edges[1].is_cross_file, "跨文件调用");

        // 短名分支：视图内全部同名列（等价于 qualified_name 分支结果）
        let by_short =
            symbol_callers(&store, 7, Some(snap_id), "", "callee", None).expect("query");
        assert_eq!(by_short.len(), 2);
        assert_eq!(by_short[0].caller_qualified_name, "lib.caller");
        assert_eq!(by_short[1].caller_qualified_name, "other.second");

        // qualified_name 未命中 → 空
        let miss =
            symbol_callers(&store, 7, Some(snap_id), "", "callee", Some("lib.nope"))
                .expect("query");
        assert!(miss.is_empty(), "未命中的 QN 应返回空数组");

        // 短名未命中 → 空
        let miss_short =
            symbol_callers(&store, 7, Some(snap_id), "", "nope", None).expect("query");
        assert!(miss_short.is_empty());
    }

    #[test]
    fn symbol_callers_without_resolution_scope_is_empty() {
        let (dir, store) = temp_store();
        let root = dir.path().join("ws");
        init_repo(&root);
        write_file(&root, "lib.rs", "fn callee() {}\nfn caller() { callee(); }\n");
        commit_all(&root, "init");
        let snap = build_snapshot(&store, &root, 1, "HEAD", &rules()).expect("snapshot");

        let edges = symbol_callers(&store, 7, Some(snap.snapshot_id), "", "callee", None)
            .expect("query");
        assert!(edges.is_empty(), "无 resolution scope 时入边为空");
    }

    // ====
    // CG-B2：impact / evolution 切面
    // ====

    /// 最小 legacy DB（impact 的 K↔legacy 身份映射用）。
    ///
    /// ws=42，三行符号：1=lib.callee / 2=lib.caller / 3=other.second。
    fn legacy_db() -> (tempfile::TempDir, Connection) {
        let dir = tempfile::tempdir().expect("tempdir");
        let conn = Connection::open(dir.path().join("legacy.db")).expect("open legacy");
        conn.execute_batch(
            "CREATE TABLE file_instances (
                 id INTEGER PRIMARY KEY,
                 workspace_id INTEGER NOT NULL,
                 rel_path TEXT NOT NULL,
                 status TEXT DEFAULT 'indexed'
             );
             CREATE TABLE symbols (
                 id INTEGER PRIMARY KEY,
                 workspace_id INTEGER NOT NULL,
                 file_instance_id INTEGER NOT NULL,
                 symbol_hash TEXT NOT NULL,
                 qualified_name TEXT,
                 name TEXT,
                 module_path TEXT,
                 visibility TEXT,
                 kind TEXT,
                 start_line INTEGER DEFAULT 0,
                 end_line INTEGER DEFAULT 0
             );
             CREATE TABLE symbol_contents (
                 content_hash TEXT PRIMARY KEY,
                 content TEXT
             );
             INSERT INTO file_instances VALUES (1, 42, 'lib.rs', 'indexed'),
                                               (2, 42, 'other.rs', 'indexed');
             INSERT INTO symbols VALUES
                 (1, 42, 1, '0000000000000001', 'lib.callee', 'callee', 'lib', 'pub', 'fn', 1, 1),
                 (2, 42, 1, '0000000000000002', 'lib.caller', 'caller', 'lib', 'pub', 'fn', 2, 2),
                 (3, 42, 2, '0000000000000003', 'other.second', 'second', 'other', 'pub', 'fn', 1, 1);
             INSERT INTO symbol_contents VALUES ('0000000000000001', 'fn callee() {}');",
        )
        .expect("legacy schema");
        (dir, conn)
    }

    #[test]
    fn impact_report_assembles_layers_by_legacy_identity() {
        let (_dir, store, snap_id) = fixture_with_edges();
        let (_legacy_dir, legacy) = legacy_db();

        let value = impact_report(
            &store,
            7,
            Some(snap_id),
            "",
            &legacy,
            42,
            "0000000000000001",
            3,
        )
        .expect("query")
        .expect("K 层可产出");

        // 6 键装配与 services/impact.rs 同构；depth 原值透传
        assert_eq!(value["source_symbol"], "lib.callee");
        assert_eq!(value["source_hash"], "0000000000000001");
        assert_eq!(value["depth"], 3);
        assert_eq!(value["total_impacted"], 3);

        let layers = value["layers"].as_array().expect("layers");
        assert_eq!(layers.len(), 2);
        assert_eq!(layers[0]["depth"], 0);
        assert_eq!(layers[1]["depth"], 1);

        let l0 = layers[0]["symbols"].as_array().expect("l0");
        assert_eq!(l0.len(), 1, "第 0 层仅源符号");
        assert_eq!(l0[0]["qualified_name"], "lib.callee");

        // 第 1 层按 legacy id 升序：lib.caller(2) → other.second(3)
        let l1 = layers[1]["symbols"].as_array().expect("l1");
        assert_eq!(l1.len(), 2);
        assert_eq!(l1[0]["qualified_name"], "lib.caller");
        assert_eq!(l1[0]["file_path"], "lib.rs");
        assert_eq!(l1[0]["visibility"], "pub");
        assert_eq!(l1[0]["kind"], "fn");
        assert_eq!(l1[1]["qualified_name"], "other.second");
        assert_eq!(l1[1]["module_path"], "other");

        // by_layer.code 只含直接调用者（对齐 legacy code_layer 口径）
        assert_eq!(value["by_layer"]["code"], 2);
        assert_eq!(value["by_layer"]["db"], 0);
        assert_eq!(value["by_layer"]["api"], 0);
        assert_eq!(value["by_layer"]["config"], 0);
    }

    #[test]
    fn impact_report_depth_zero_returns_source_layer_only() {
        let (_dir, store, snap_id) = fixture_with_edges();
        let (_legacy_dir, legacy) = legacy_db();

        let value = impact_report(
            &store,
            7,
            Some(snap_id),
            "",
            &legacy,
            42,
            "0000000000000001",
            0,
        )
        .expect("query")
        .expect("K 层可产出");

        // daemon::impact 无 0→1 钳制：max_depth=0 ⇒ 仅第 0 层（源符号）
        let layers = value["layers"].as_array().expect("layers");
        assert_eq!(layers.len(), 1);
        assert_eq!(layers[0]["depth"], 0);
        assert_eq!(value["total_impacted"], 1);
        assert_eq!(value["depth"], 0);
    }

    #[test]
    fn impact_report_returns_none_when_k_layer_cannot_answer() {
        let (_dir, store, snap_id) = fixture_with_edges();
        let (_legacy_dir, legacy) = legacy_db();

        // ① legacy 无此源 hash → K 层不可产出
        assert!(impact_report(
            &store,
            7,
            Some(snap_id),
            "",
            &legacy,
            42,
            "ffffffffffffffff",
            3
        )
        .expect("query")
        .is_none());

        // ② K 视图无同 QN 符号 → 不可产出
        legacy
            .execute(
                "INSERT INTO symbols VALUES
                 (9, 42, 1, '0000000000000009', 'lib.ghost', 'ghost', 'lib', 'pub', 'fn', 9, 9)",
                [],
            )
            .expect("insert ghost");
        assert!(impact_report(
            &store,
            7,
            Some(snap_id),
            "",
            &legacy,
            42,
            "0000000000000009",
            3
        )
        .expect("query")
        .is_none());

        // ③ 无 base snapshot → 无 resolution scope 可用
        assert!(
            impact_report(&store, 7, None, "", &legacy, 42, "0000000000000001", 3)
                .expect("query")
                .is_none()
        );

        // ④ scope 内无 resolved_edges → 不可产出
        {
            let conn = store.conn().lock().expect("lock");
            conn.execute("DELETE FROM resolved_edges", [])
                .expect("delete edges");
        }
        assert!(impact_report(
            &store,
            7,
            Some(snap_id),
            "",
            &legacy,
            42,
            "0000000000000001",
            3
        )
        .expect("query")
        .is_none());
    }

    #[test]
    fn tests_aspects_return_empty_shapes() {
        assert_eq!(view_test_cases(), json!([]));
        assert_eq!(view_tested_functions(), json!([]));
        let stability = view_test_stability();
        assert_eq!(stability["total_runs"], 0);
        assert_eq!(stability["pass_rate"], 0.0);
        assert_eq!(stability["avg_duration_ms"], 0);
        assert_eq!(stability["recent_failures"], json!([]));
        assert_eq!(stability["by_test"], json!({}));
    }

    /// 插入演进夹具：paths 'evo/a.rs' + file_instance_map(ws 7) +
    /// 2 个版本（10→25 行）+ 1 条符号版本行（落在最新版本）。
    fn insert_evolution_rows(store: &BlobStore) {
        let conn = store.conn().lock().expect("lock");
        conn.execute(
            "INSERT INTO paths (path_id, rel_path) VALUES (1, 'evo/a.rs')",
            [],
        )
        .expect("paths");
        conn.execute(
            "INSERT INTO file_instance_map (file_instance_id, workspace_id, path_id, archived)
             VALUES (11, 7, 1, 0)",
            [],
        )
        .expect("fim");
        conn.execute(
            "INSERT INTO file_versions
                 (id, file_instance_id, version_num, content_hash, mtime, total_lines, parsed_at)
             VALUES (21, 11, 1, 'h1', 4000000000.0, 10, 4000000000.0),
                    (22, 11, 2, 'h2', 4000000001.0, 25, 4000000001.0)",
            [],
        )
        .expect("file_versions");
        conn.execute(
            "INSERT INTO file_symbol_versions
                 (file_version_id, symbol_hash, qualified_name, start_line, end_line)
             VALUES (22, '0000000000000001', 'evo.a.callee', 1, 1)",
            [],
        )
        .expect("fsv");
        drop(conn);
    }

    #[test]
    fn evolution_defect_correlation_counts_k_versions() {
        let (_dir, store) = temp_store();
        // 无版本行 → Ok(None)（legacy 对 0 变更返回全零结构，调用侧回落）
        assert!(evolution_defect_correlation(&store, 7, "0000000000000001")
            .expect("query")
            .is_none());

        insert_evolution_rows(&store);
        let value = evolution_defect_correlation(&store, 7, "0000000000000001")
            .expect("query")
            .expect("K 层可产出");
        assert_eq!(value["symbol_hash"], "0000000000000001");
        assert_eq!(value["total_changes"], 1);
        // K 层无缺陷知识库：findings 恒空（已披露）
        assert_eq!(value["defects_after_change"], 0);
        assert_eq!(value["defect_types"], json!({}));
        assert_eq!(value["findings"], json!([]));
    }

    #[test]
    fn evolution_churn_aggregates_adjacent_versions() {
        let (_dir, store) = temp_store();
        insert_evolution_rows(&store);

        let value = evolution_churn(&store, 7, "evo", "30d")
            .expect("query")
            .expect("K 层可产出");
        assert_eq!(value["changed_files"], 1);
        assert_eq!(value["total_churned_lines"], 15);
        assert_eq!(value["total_lines_current"], 25);
        assert_eq!(value["churn_rate"], 0.6);

        let top = value["top_churned_files"].as_array().expect("top");
        assert_eq!(top.len(), 1);
        assert_eq!(top[0]["rel_path"], "evo/a.rs");
        assert_eq!(top[0]["change_count"], 2);
        assert_eq!(top[0]["churned_lines"], 15);

        let trend = value["trend"].as_array().expect("trend");
        assert_eq!(trend.len(), 1);
        assert_eq!(trend[0]["churned_lines"], 15);

        // 模块前缀不匹配 → 过滤后为空 → Ok(None)
        assert!(evolution_churn(&store, 7, "zzz", "30d")
            .expect("query")
            .is_none());
    }

    #[test]
    fn parse_window_cutoff_matches_python_regex() {
        // 无法完整匹配 → 0.0（无限制）
        for invalid in ["", "abc", "30", "30x", "30D", "30dJunk", "  "] {
            assert_eq!(parse_window_cutoff(invalid), 0.0, "invalid: {invalid:?}");
        }
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_secs_f64();
        // 前导/中间/尾部空白容忍，单位小写 d/w
        assert!(
            (parse_window_cutoff(" 30 d ") - (now - 30.0 * 86400.0)).abs() < 5.0,
            "前导/中间/尾部空白应被容忍"
        );
        assert!(
            (parse_window_cutoff("2w") - (now - 2.0 * 7.0 * 86400.0)).abs() < 5.0,
            "w 单位 = 7 天"
        );
    }

    // ---- CG-B3：orphan / heatmap / top-callers / deepest / comment-coverage ----

    #[test]
    fn b3_like_matcher_matches_sqlite_semantics() {
        // 子串匹配（legacy 生成 %filter%）
        assert!(legacy_like_match("db/db_build", &legacy_like_pattern("db")));
        // ASCII 大小写不敏感
        assert!(legacy_like_match("Rust/Ext", &legacy_like_pattern("rust/")));
        // 非 ASCII 精确比较
        assert!(legacy_like_match("模块/子", &legacy_like_pattern("模块")));
        assert!(!legacy_like_match("模块/子", &legacy_like_pattern("模組")));
        // filter 含 % / \ 时按字面量（legacy 只转义这两个）
        assert!(legacy_like_match("cov 100% done", &legacy_like_pattern("100%")));
        assert!(legacy_like_match("a\\b", &legacy_like_pattern("a\\b")));
        // filter 含 _ 时 SQL 通配（legacy 不转义 _）：b_ 匹配 "b/" 与 "bx"
        assert!(legacy_like_match("db/x", &legacy_like_pattern("b_")));
        assert!(legacy_like_match("dbx", &legacy_like_pattern("b_")));
        assert!(!legacy_like_match("db", &legacy_like_pattern("b_")), "结尾无字符可匹配");
    }

    #[test]
    fn b3_top_callers_aggregates_ready_scope_edges() {
        let (_dir, store, snap_id) = fixture_with_edges();

        let value = top_callers(&store, 7, Some(snap_id), "", "", 20)
            .expect("query")
            .expect("ready scope 可产出");
        let rows = value.as_array().expect("array");
        assert_eq!(rows.len(), 1, "仅 lib.callee 被调用");
        assert_eq!(rows[0]["qualified_name"], "lib.callee");
        assert_eq!(rows[0]["caller_count"], 2);
        assert_eq!(rows[0]["call_count"], 2);

        // module_filter 不匹配 → 空数组（不是 None：ready scope 已证明物化完成）
        let filtered = top_callers(&store, 7, Some(snap_id), "", "zzz", 20)
            .expect("query")
            .expect("ready scope 可产出");
        assert_eq!(filtered, json!([]));
    }

    #[test]
    fn b3_call_heatmap_keeps_legacy_same_file_scope() {
        let (_dir, store, snap_id) = fixture_with_edges();

        // module 分组：legacy SQL 用 fsv.file_version_id = fv.id 限定同文件，
        // 跨文件的 other.second → lib.callee 不计入
        let value = call_heatmap(&store, 7, Some(snap_id), "", "module", 20)
            .expect("query")
            .expect("ready scope 可产出");
        let rows = value.as_array().expect("array");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["group"], "lib");
        assert_eq!(rows[0]["total_calls"], 1);
        assert_eq!(rows[0]["unique_callers"], 1);
        assert_eq!(rows[0]["unique_callees"], 1);

        // file 分组同源（同文件口径下 group 为 callee rel_path）
        let by_file = call_heatmap(&store, 7, Some(snap_id), "", "file", 20)
            .expect("query")
            .expect("ready scope 可产出");
        assert_eq!(by_file.as_array().expect("array")[0]["group"], "lib.rs");

        // group_by 非法 → 回落（legacy 返回空数组）
        assert!(call_heatmap(&store, 7, Some(snap_id), "", "weird", 20)
            .expect("query")
            .is_none());
    }

    #[test]
    fn b3_orphan_symbols_excludes_called_set() {
        let (_dir, store, snap_id) = fixture_with_edges();

        let value = orphan_symbols(&store, 7, Some(snap_id), "", "fn", "", 100)
            .expect("query")
            .expect("ready scope 可产出");
        let rows = value.as_array().expect("array");
        // lib.callee 被调 → 排除；lib.caller / other.second 为孤儿
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0]["qualified_name"], "lib.caller");
        assert_eq!(rows[0]["module_path"], "lib");
        assert_eq!(rows[0]["name"], "caller");
        assert_eq!(rows[0]["kind"], "fn");
        assert_eq!(rows[1]["qualified_name"], "other.second");
        assert_eq!(rows[1]["module_path"], "other");

        // module_filter 只保留 other
        let filtered = orphan_symbols(&store, 7, Some(snap_id), "", "fn", "other", 100)
            .expect("query")
            .expect("ready scope 可产出");
        let filtered_rows = filtered.as_array().expect("array");
        assert_eq!(filtered_rows.len(), 1);
        assert_eq!(filtered_rows[0]["qualified_name"], "other.second");
    }

    #[test]
    fn b3_deepest_functions_requires_materialized_depth() {
        let (_dir, store, snap_id) = fixture_with_edges();

        // depth 全为 -1（未计算）→ fail-closed 回落
        assert!(deepest_functions(&store, 7, Some(snap_id), "", "fn", "", 20)
            .expect("query")
            .is_none());

        // 物化 depth 后可产出，按 depth DESC, qualified_name 升序
        let conn = store.conn().lock().expect("lock");
        conn.execute(
            "UPDATE blob_symbols SET depth = 3 WHERE name = 'callee'",
            [],
        )
        .expect("update depth");
        conn.execute(
            "UPDATE blob_symbols SET depth = 1 WHERE name = 'second'",
            [],
        )
        .expect("update depth");
        drop(conn);

        let value = deepest_functions(&store, 7, Some(snap_id), "", "fn", "", 20)
            .expect("query")
            .expect("depth 已物化");
        let rows = value.as_array().expect("array");
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0]["qualified_name"], "lib.callee");
        assert_eq!(rows[0]["depth"], 3);
        assert_eq!(rows[1]["qualified_name"], "other.second");
        assert_eq!(rows[1]["depth"], 1);
    }

    #[test]
    fn b3_five_facets_fall_back_without_ready_scope() {
        let (dir, store) = temp_store();
        let root = dir.path().join("ws");
        init_repo(&root);
        write_file(&root, "lib.rs", "fn callee() {}\nfn caller() { callee(); }\n");
        commit_all(&root, "init");
        let snap = build_snapshot(&store, &root, 1, "HEAD", &rules()).expect("snapshot");

        // 未插 resolution_scopes：调用边未物化
        assert!(top_callers(&store, 7, Some(snap.snapshot_id), "", "", 20)
            .expect("query")
            .is_none());
        assert!(call_heatmap(&store, 7, Some(snap.snapshot_id), "", "module", 20)
            .expect("query")
            .is_none());
        assert!(
            orphan_symbols(&store, 7, Some(snap.snapshot_id), "", "fn", "", 100)
                .expect("query")
                .is_none(),
            "无 ready scope 时不得把全部符号判成孤儿"
        );
        assert!(deepest_functions(&store, 7, Some(snap.snapshot_id), "", "fn", "", 20)
            .expect("query")
            .is_none());
        // comment-coverage 结构缺口 G-B3-3：恒 None（与 scope 无关）
        assert!(comment_coverage().expect("query").is_none());
    }
}
