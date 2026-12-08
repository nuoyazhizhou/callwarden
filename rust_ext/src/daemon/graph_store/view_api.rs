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

use std::collections::{HashMap, HashSet};

use rusqlite::{params, params_from_iter, Connection, OptionalExtension};

use super::blob_store::{BlobStore, BlobSymbol};
use super::workspace_view::{self, WorkspaceViewError};

/// view_api 自身失败（SQL / 内部不变量）。
pub const E_VIEW_API_FAILED: &str = "E_VIEW_API_FAILED";

/// 单次 `IN (...)` 的最大占位符数量（远低于 SQLite 变量上限）。
const SQL_CHUNK: usize = 500;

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
    let Some(base) = base_snapshot_id else {
        return Ok(Vec::new());
    };
    let scope_key = format!("snapshot:{base}");
    let scope_id: Option<i64> = conn
        .query_row(
            "SELECT scope_id FROM resolution_scopes
             WHERE kind = 'snapshot' AND scope_key = ?1 AND status = 'ready'",
            params![scope_key],
            |r| r.get(0),
        )
        .optional()
        .map_err(sql_err)?;
    let Some(scope_id) = scope_id else {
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
    let names = load_symbol_names(&conn, &peer_keys)?;
    let rels = load_path_rels(&conn, &peer_paths)?;
    drop(conn);

    let mut calls_out: Vec<ViewCallOut> = Vec::new();
    for e in outgoing {
        // 已解析对端派生 legacy QN；未解析回退外部文本（legacy
        // COALESCE(NULLIF(callee_qualified,''), callee_name) 的 K 层映射）
        let (target_name, target_module, target_file) = match (
            e.callee_path_id,
            e.callee_parse_id,
            e.callee_local_id,
        ) {
            (Some(p), Some(pa), Some(l)) => {
                match (rels.get(&p), names.get(&(pa, l))) {
                    (Some(rel), Some((_, lqn))) => (
                        legacy_view_qn(rel, lqn),
                        legacy_module_path(rel),
                        rel.clone(),
                    ),
                    // 已解析但对端行缺失：退回外部文本（不中断整个查询）
                    _ => (
                        e.callee_external_text.clone().unwrap_or_default(),
                        String::new(),
                        String::new(),
                    ),
                }
            }
            _ => (
                e.callee_external_text.clone().unwrap_or_default(),
                String::new(),
                String::new(),
            ),
        };
        calls_out.push(ViewCallOut {
            target_name,
            target_module,
            target_file,
            call_line: e.call_line,
        });
    }

    // 入边 caller 列 NOT NULL；解析缺失属内部不变量破坏，fail-closed
    let mut called_by: Vec<ViewCalledBy> = Vec::new();
    for e in incoming {
        let rel = rels.get(&e.caller_path_id).ok_or_else(|| {
            api_err(format!("paths 中缺少 path_id: {}", e.caller_path_id))
        })?;
        let (_, lqn) = names
            .get(&(e.caller_parse_id, e.caller_local_id))
            .ok_or_else(|| {
                api_err(format!(
                    "blob_symbols 中缺少 (parse_id={}, local_id={})",
                    e.caller_parse_id, e.caller_local_id
                ))
            })?;
        called_by.push(ViewCalledBy {
            caller_name: legacy_view_qn(rel, lqn),
            // K 层 resolved_edges 无 caller_hash 列（已披露差异）
            caller_hash: String::new(),
            call_line: e.call_line,
            caller_file: rel.clone(),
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
    let names = load_symbol_names(&conn, &caller_keys)?;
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
        let (name, lqn) = names
            .get(&(e.caller_parse_id, e.caller_local_id))
            .ok_or_else(|| {
                api_err(format!(
                    "blob_symbols 中缺少 (parse_id={}, local_id={})",
                    e.caller_parse_id, e.caller_local_id
                ))
            })?;
        out.push(ViewCallerEdge {
            caller_name: name.clone(),
            caller_qualified_name: legacy_view_qn(rel, lqn),
            caller_file: rel.clone(),
            caller_module: legacy_module_path(rel),
            call_line: e.call_line,
            is_cross_file: e.caller_path_id != callee_path_id,
        });
    }
    out.sort_by(|a, b| {
        (&a.caller_file, a.call_line).cmp(&(&b.caller_file, b.call_line))
    });
    Ok(out)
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
}
