//! 跨仓库调用解析器 ScopeResolver（tasks.md 15.1，design §6.5；Req 8.1/8.2/8.4/8.5/8.6）。
//!
//! # 两步算法（design L1095-1113）
//!
//! 1. **构建成员符号索引**：对 scope 的每个成员 snapshot，逐 entry 读
//!    `blob_symbols`，按 `type/name/hash_by_version` 组织（本实现按 name 索引，
//!    符号身份以 `symbol_hash` 表达）；
//! 2. **逐文件解析调用**：对每个成员的每个 entry，取 `blob_imports` 与
//!    `blob_raw_calls`，按「同文件 → 本文件 import 指向的模块 → 同 repo 同名 →
//!    其他成员 repo → external_symbols」顺序查找，逐边写 `resolved_edges`。
//!
//! # confidence 契约（Req 8.1）
//!
//! - `exact`：同文件命中（同文件符号天然可见，无需 import 证据）；
//! - `import_resolved`：经 import 命中（本成员或跨成员 repo 均可——只有经
//!    import 指向的调用才跨 repo 连边，design L1116）；
//! - `name_only`：无 import 证据的同名匹配（同 repo 或跨 repo），以及未命中
//!    的 external 兜底——默认不参与影响半径计算（§12 U-09，15.2 消费）。
//!
//! # scope 生命周期（Req 8.2/8.4/8.5/8.6）
//!
//! - `scope_key = {entity}:{sha256(排序去重后的成员 snapshot 列表)}`——含成员
//!   snapshot 列表哈希；成员变化产生新 key → 新 scope，同 entity 前缀的旧
//!   scope 置 `stale`（[`open_scope`]）；
//! - 失效触发可单独标 stale（[`mark_scope_stale`]，不触碰边数据）；
//! - 重算支持增量：[`resolve_scope_members`] 只重算指定成员的边（先删该成员
//!   的旧边再重算），未变化成员的边原样保留（AC「只重算变化成员」）；符号
//!   索引仍按全成员重建（跨成员查找需要）。
//!
//! # 列编码披露
//!
//! - `resolved_edges.caller_local_id` 为 NOT NULL，而 `blob_raw_calls` 的顶层
//!   调用 `caller_local_id` 为 NULL——本模块以 `0` 编码顶层调用；
//! - `resolution_scopes.member_snapshots` 以 JSON 数组文本存储（schema 披露 3）；
//! - import 匹配：规范化（`::`→`/`、去 `./` 前缀、小写）后与成员 entry 路径的
//!   `/` 分段后缀精确匹配（含扩展名）。

use std::collections::{HashMap, HashSet};

use rusqlite::{params, params_from_iter, Connection, OptionalExtension};

use crate::canonicalize::sha256_hex;

/// 解析读写失败（缺表、约束冲突等数据库错误）。
pub const E_SCOPE_RESOLVE_FAILED: &str = "E_SCOPE_RESOLVE_FAILED";
/// scope_id 不存在。
pub const E_SCOPE_NOT_FOUND: &str = "E_SCOPE_NOT_FOUND";
/// 非法参数（空成员列表、重算成员不属于该 scope 等）。
pub const E_SCOPE_INVALID: &str = "E_SCOPE_INVALID";

/// ScopeResolver 错误：稳定错误码 + 人类可读消息。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScopeResolverError {
    code: &'static str,
    message: String,
}

impl ScopeResolverError {
    /// 稳定错误码（`E_SCOPE_*`）。
    pub fn code(&self) -> &'static str {
        self.code
    }

    /// 人类可读消息。
    pub fn message(&self) -> &str {
        &self.message
    }

    fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    fn db(err: rusqlite::Error) -> Self {
        Self::new(
            E_SCOPE_RESOLVE_FAILED,
            format!("graph.db scope resolve failed: {err}"),
        )
    }
}

impl std::fmt::Display for ScopeResolverError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for ScopeResolverError {}

/// resolution_scopes.kind 合法值（DDL CHECK）。
pub const SCOPE_KIND_SNAPSHOT: &str = "snapshot";
/// workspace live overlay scope。
pub const SCOPE_KIND_WORKSPACE_LIVE: &str = "workspace_live";
/// project scope（跨仓库调用解析范围，design L45）。
pub const SCOPE_KIND_PROJECT: &str = "project";

/// 顶层调用的 `caller_local_id` 编码（DDL NOT NULL；见模块披露）。
pub const TOP_LEVEL_CALLER_LOCAL_ID: i64 = 0;

/// 排序去重后的成员列表 + JSON 数组文本（schema 披露 3 的存储形态）。
fn canonical_members(member_snapshots: &[i64]) -> (Vec<i64>, String) {
    let mut sorted: Vec<i64> = member_snapshots.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    let json = format!(
        "[{}]",
        sorted
            .iter()
            .map(|i| i.to_string())
            .collect::<Vec<_>>()
            .join(",")
    );
    (sorted, json)
}

/// 计算 `scope_key`：`{entity}:{sha256(entity + 成员列表)}`——含成员 snapshot
/// 列表哈希（Req 8.2），成员顺序无关。
pub fn compute_scope_key(entity: &str, member_snapshots: &[i64]) -> String {
    let (sorted, _) = canonical_members(member_snapshots);
    let payload = format!("{entity}:{}", serde_members(&sorted));
    format!("{entity}:{}", sha256_hex(payload.as_bytes()))
}

fn serde_members(sorted: &[i64]) -> String {
    format!(
        "[{}]",
        sorted
            .iter()
            .map(|i| i.to_string())
            .collect::<Vec<_>>()
            .join(",")
    )
}

/// [`open_scope`] 的结果：scope 行 + 本次是否新创建。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScopeHandle {
    /// `resolution_scopes.scope_id`
    pub scope_id: i64,
    /// scope_key（含成员列表哈希）
    pub scope_key: String,
    /// 本次是否新创建（false = 复用已有同 key scope）
    pub created: bool,
}

/// 打开（或创建）解析 scope：同 `scope_key` 复用已有行；新 key 创建时把同
/// entity 前缀的旧 scope 置 `stale`（Req 8.2「成员变化创建新 scope、旧 scope
/// 置 stale」）。
///
/// `entity` 是 scope 实体标识（如 `project:7`、`snapshot:12`），不得含空白；
/// 前缀匹配用 `substr` 比较，不经过 LIKE（避免通配符歧义）。
pub fn open_scope(
    conn: &Connection,
    kind: &str,
    entity: &str,
    member_snapshots: &[i64],
) -> Result<ScopeHandle, ScopeResolverError> {
    if member_snapshots.is_empty() {
        return Err(ScopeResolverError::new(
            E_SCOPE_INVALID,
            "scope 成员 snapshot 列表不能为空",
        ));
    }
    if entity.is_empty() || entity.chars().any(|c| c.is_whitespace()) {
        return Err(ScopeResolverError::new(
            E_SCOPE_INVALID,
            format!("entity {entity:?} 非法：不能为空或含空白"),
        ));
    }
    let (sorted, members_json) = canonical_members(member_snapshots);
    let scope_key = format!(
        "{entity}:{}",
        sha256_hex(format!("{entity}:{}", serde_members(&sorted)).as_bytes())
    );
    let existing: Option<i64> = conn
        .query_row(
            "SELECT scope_id FROM resolution_scopes WHERE scope_key = ?1",
            params![scope_key],
            |row| row.get(0),
        )
        .optional()
        .map_err(ScopeResolverError::db)?;
    if let Some(scope_id) = existing {
        return Ok(ScopeHandle {
            scope_id,
            scope_key,
            created: false,
        });
    }
    conn.execute(
        "INSERT INTO resolution_scopes (kind, scope_key, member_snapshots, status)
         VALUES (?1, ?2, ?3, 'building')",
        params![kind, scope_key, members_json],
    )
    .map_err(ScopeResolverError::db)?;
    let scope_id = conn.last_insert_rowid();
    // 同 entity 前缀的旧 scope（不同成员组合）置 stale（Req 8.2/8.5）
    conn.execute(
        "UPDATE resolution_scopes SET status = 'stale'
         WHERE substr(scope_key, 1, length(?1)) = ?1
           AND scope_key != ?2
           AND status != 'stale'",
        params![entity, scope_key],
    )
    .map_err(ScopeResolverError::db)?;
    Ok(ScopeHandle {
        scope_id,
        scope_key,
        created: true,
    })
}

/// 失效触发时单独把 scope 标 `stale`（Req 8.6），不触碰边数据。
pub fn mark_scope_stale(conn: &Connection, scope_id: i64) -> Result<(), ScopeResolverError> {
    let n = conn
        .execute(
            "UPDATE resolution_scopes SET status = 'stale' WHERE scope_id = ?1",
            params![scope_id],
        )
        .map_err(ScopeResolverError::db)?;
    if n == 0 {
        return Err(ScopeResolverError::new(
            E_SCOPE_NOT_FOUND,
            format!("scope_id {scope_id} 不存在"),
        ));
    }
    Ok(())
}

/// 读取 scope 的成员 snapshot 列表（JSON 数组解析）。
pub fn scope_members(conn: &Connection, scope_id: i64) -> Result<Vec<i64>, ScopeResolverError> {
    let json: Option<String> = conn
        .query_row(
            "SELECT member_snapshots FROM resolution_scopes WHERE scope_id = ?1",
            params![scope_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(ScopeResolverError::db)?;
    let Some(json) = json else {
        return Err(ScopeResolverError::new(
            E_SCOPE_NOT_FOUND,
            format!("scope_id {scope_id} 不存在"),
        ));
    };
    parse_members_json(&json)
}

fn parse_members_json(json: &str) -> Result<Vec<i64>, ScopeResolverError> {
    let inner = json.trim().trim_start_matches('[').trim_end_matches(']');
    if inner.trim().is_empty() {
        return Ok(Vec::new());
    }
    inner
        .split(',')
        .map(|part| {
            part.trim().parse::<i64>().map_err(|_| {
                ScopeResolverError::new(
                    E_SCOPE_RESOLVE_FAILED,
                    format!("member_snapshots JSON 非法: {json:?}"),
                )
            })
        })
        .collect()
}

/// 一次解析的报告。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolveReport {
    /// 解析的 scope
    pub scope_id: i64,
    /// 本次写入的边数
    pub edges_written: usize,
    /// 扫描的调用点数
    pub calls_seen: usize,
    /// 未命中（external 兜底）的调用点数
    pub external_calls: usize,
    /// 本次实际重算的成员 snapshot
    pub members_resolved: Vec<i64>,
}

/// 全量解析：重算 scope 全部成员的边，完成后置 `ready`。
pub fn resolve_scope(
    conn: &Connection,
    scope_id: i64,
) -> Result<ResolveReport, ScopeResolverError> {
    let members = scope_members(conn, scope_id)?;
    resolve_scope_members(conn, scope_id, &members)
}

/// 增量解析：只重算 `member_snapshots` 的边（先删该成员旧边再重算），未变化
/// 成员的边保留（Req 8.2「只重算变化成员」）；符号索引仍按全成员重建（跨成员
/// 查找需要）。完成后 scope 置 `ready`。
pub fn resolve_scope_members(
    conn: &Connection,
    scope_id: i64,
    member_snapshots: &[i64],
) -> Result<ResolveReport, ScopeResolverError> {
    let all_members = scope_members(conn, scope_id)?;
    if all_members.is_empty() {
        return Err(ScopeResolverError::new(
            E_SCOPE_INVALID,
            format!("scope {scope_id} 无成员，不可解析"),
        ));
    }
    let all_set: HashSet<i64> = all_members.iter().copied().collect();
    for &m in member_snapshots {
        if !all_set.contains(&m) {
            return Err(ScopeResolverError::new(
                E_SCOPE_INVALID,
                format!("成员 snapshot {m} 不属于 scope {scope_id}"),
            ));
        }
    }
    if member_snapshots.is_empty() {
        return Err(ScopeResolverError::new(
            E_SCOPE_INVALID,
            format!("重算成员列表为空，scope {scope_id} 无需解析"),
        ));
    }
    // 第 1 步：全成员符号索引（design L1102）
    let index = build_member_index(conn, &all_members)?;
    // 第 2 步：逐成员解析调用（只重算指定成员）
    let mut report = ResolveReport {
        scope_id,
        edges_written: 0,
        calls_seen: 0,
        external_calls: 0,
        members_resolved: Vec::new(),
    };
    let tx = conn
        .unchecked_transaction()
        .map_err(ScopeResolverError::db)?;
    // 删除要重算成员的旧边（增量语义；全量时 members == all_members）
    {
        let placeholders = member_snapshots
            .iter()
            .map(|_| "?")
            .collect::<Vec<_>>()
            .join(",");
        let sql = format!(
            "DELETE FROM resolved_edges WHERE scope_id = ?1 AND caller_snapshot_id IN ({placeholders})"
        );
        let mut stmt = tx.prepare(&sql).map_err(ScopeResolverError::db)?;
        let mut bind: Vec<i64> = vec![scope_id];
        bind.extend(member_snapshots.iter().copied());
        stmt.execute(rusqlite::params_from_iter(bind.iter()))
            .map_err(ScopeResolverError::db)?;
    }
    {
        let mut stmt = tx
            .prepare(
                "INSERT INTO resolved_edges (
                     scope_id, caller_snapshot_id, caller_path_id, caller_parse_id, caller_local_id,
                     callee_symbol_hash, callee_path_id, callee_parse_id, callee_local_id,
                     callee_external_text, call_line, confidence
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            )
            .map_err(ScopeResolverError::db)?;
        for &snap in member_snapshots {
            for pref in index.parse_refs_of(snap) {
                let calls = raw_calls_of(&tx, pref.parse_id)?;
                for call in calls {
                    report.calls_seen += 1;
                    let target = resolve_call(&index, snap, pref.parse_id, &call.callee_text);
                    match &target {
                        CallTarget::Resolved(sym, confidence) => {
                            stmt.execute(params![
                                scope_id,
                                snap,
                                pref.path_id,
                                pref.parse_id,
                                call.caller_local_id.unwrap_or(TOP_LEVEL_CALLER_LOCAL_ID),
                                sym.symbol_hash,
                                sym.path_id,
                                sym.parse_id,
                                sym.local_id,
                                Option::<String>::None,
                                call.call_line,
                                confidence,
                            ])
                            .map_err(ScopeResolverError::db)?;
                        }
                        CallTarget::External => {
                            report.external_calls += 1;
                            stmt.execute(params![
                                scope_id,
                                snap,
                                pref.path_id,
                                pref.parse_id,
                                call.caller_local_id.unwrap_or(TOP_LEVEL_CALLER_LOCAL_ID),
                                Option::<String>::None,
                                Option::<i64>::None,
                                Option::<i64>::None,
                                Option::<i64>::None,
                                call.callee_text,
                                call.call_line,
                                CONFIDENCE_NAME_ONLY,
                            ])
                            .map_err(ScopeResolverError::db)?;
                        }
                    }
                    report.edges_written += 1;
                }
            }
            report.members_resolved.push(snap);
        }
    }
    tx.execute(
        "UPDATE resolution_scopes SET status = 'ready' WHERE scope_id = ?1",
        params![scope_id],
    )
    .map_err(ScopeResolverError::db)?;
    tx.commit().map_err(ScopeResolverError::db)?;
    Ok(report)
}

/// confidence 枚举值（DDL CHECK）。
pub const CONFIDENCE_EXACT: &str = "exact";
/// 经 import 证据命中。
pub const CONFIDENCE_IMPORT_RESOLVED: &str = "import_resolved";
/// 无 import 证据的同名匹配 / external 兜底。
pub const CONFIDENCE_NAME_ONLY: &str = "name_only";

/// 索引中的一个符号（跨成员共享结构）。
#[derive(Debug, Clone, PartialEq, Eq)]
struct IndexSymbol {
    snapshot_id: i64,
    path_id: i64,
    parse_id: i64,
    local_id: i64,
    symbol_hash: String,
}

/// 索引中的一个文件（entry → parse）。
#[derive(Debug, Clone, PartialEq, Eq)]
struct ParseRef {
    snapshot_id: i64,
    path_id: i64,
    parse_id: i64,
}

/// blob_raw_calls 的一行。
#[derive(Debug, Clone)]
struct RawCall {
    caller_local_id: Option<i64>,
    callee_text: String,
    call_line: i64,
}

/// 解析结果：命中（带 confidence）或 external 兜底。
enum CallTarget<'a> {
    Resolved(&'a IndexSymbol, &'static str),
    External,
}

/// 全成员符号索引（design §6.5 第 1 步）。
struct MemberIndex {
    /// name → 全成员符号（跨成员查找）
    by_name: HashMap<String, Vec<IndexSymbol>>,
    /// parse_id → parse 内 name → 符号（同文件查找）
    parse_symbols: HashMap<i64, HashMap<String, Vec<IndexSymbol>>>,
    /// 规范化路径后缀 → 文件引用（import 命中）
    by_path_suffix: HashMap<String, Vec<ParseRef>>,
    /// parse_id → 规范化 import 文本列表
    parse_imports: HashMap<i64, Vec<String>>,
    /// snapshot_id → 该成员的 parse refs
    parse_refs_by_snapshot: HashMap<i64, Vec<ParseRef>>,
}

impl MemberIndex {
    fn parse_refs_of(&self, snapshot_id: i64) -> &[ParseRef] {
        self.parse_refs_by_snapshot
            .get(&snapshot_id)
            .map(|v| v.as_slice())
            .unwrap_or(&[])
    }
}

fn build_member_index(
    conn: &Connection,
    members: &[i64],
) -> Result<MemberIndex, ScopeResolverError> {
    let mut index = MemberIndex {
        by_name: HashMap::new(),
        parse_symbols: HashMap::new(),
        by_path_suffix: HashMap::new(),
        parse_imports: HashMap::new(),
        parse_refs_by_snapshot: HashMap::new(),
    };
    for &snap in members {
        // 该成员的 entry → parse（只取 status='ok' 的解析）
        let refs: Vec<(i64, i64, i64, String)> = {
            let mut stmt = conn
                .prepare(
                    "SELECT se.path_id, se.blob_id, bp.parse_id, p.rel_path
                     FROM snapshot_entries se
                     JOIN paths p ON p.path_id = se.path_id
                     JOIN blob_parses bp ON bp.blob_id = se.blob_id AND bp.status = 'ok'
                     WHERE se.snapshot_id = ?1",
                )
                .map_err(ScopeResolverError::db)?;
            let rows = stmt
                .query_map(params![snap], |row| {
                    Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
                })
                .map_err(ScopeResolverError::db)?;
            rows.collect::<Result<Vec<_>, _>>()
                .map_err(ScopeResolverError::db)?
        };
        for (path_id, _blob_id, parse_id, rel_path) in refs {
            let pref = ParseRef {
                snapshot_id: snap,
                path_id,
                parse_id,
            };
            for key in path_suffix_keys(&rel_path) {
                index
                    .by_path_suffix
                    .entry(key)
                    .or_default()
                    .push(pref.clone());
            }
            index
                .parse_refs_by_snapshot
                .entry(snap)
                .or_default()
                .push(pref);
        }
        // 该成员全部 parse 的符号与 import
        let parse_ids: Vec<i64> = index
            .parse_refs_by_snapshot
            .get(&snap)
            .map(|refs| refs.iter().map(|r| r.parse_id).collect())
            .unwrap_or_default();
        if parse_ids.is_empty() {
            continue;
        }
        let placeholders = parse_ids.iter().map(|_| "?").collect::<Vec<_>>().join(",");
        let symbols_sql = format!(
            "SELECT parse_id, local_id, symbol_hash, name FROM blob_symbols WHERE parse_id IN ({placeholders})"
        );
        {
            let mut stmt = conn.prepare(&symbols_sql).map_err(ScopeResolverError::db)?;
            let rows = stmt
                .query_map(params_from_iter(parse_ids.iter()), |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, i64>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, String>(3)?,
                    ))
                })
                .map_err(ScopeResolverError::db)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(ScopeResolverError::db)?;
            for (parse_id, local_id, symbol_hash, name) in rows {
                let sym = IndexSymbol {
                    snapshot_id: snap,
                    path_id: index
                        .parse_refs_by_snapshot
                        .get(&snap)
                        .and_then(|refs| refs.iter().find(|r| r.parse_id == parse_id))
                        .map(|r| r.path_id)
                        .unwrap_or_default(),
                    parse_id,
                    local_id,
                    symbol_hash,
                };
                index
                    .by_name
                    .entry(name.clone())
                    .or_default()
                    .push(sym.clone());
                index
                    .parse_symbols
                    .entry(parse_id)
                    .or_default()
                    .entry(name)
                    .or_default()
                    .push(sym);
            }
        }
        let imports_sql = format!(
            "SELECT parse_id, import_text FROM blob_imports WHERE parse_id IN ({placeholders})"
        );
        {
            let mut stmt = conn.prepare(&imports_sql).map_err(ScopeResolverError::db)?;
            let rows = stmt
                .query_map(params_from_iter(parse_ids.iter()), |row| {
                    Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
                })
                .map_err(ScopeResolverError::db)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(ScopeResolverError::db)?;
            for (parse_id, import_text) in rows {
                index
                    .parse_imports
                    .entry(parse_id)
                    .or_default()
                    .push(normalize_import(&import_text));
            }
        }
    }
    Ok(index)
}

fn raw_calls_of(conn: &Connection, parse_id: i64) -> Result<Vec<RawCall>, ScopeResolverError> {
    let mut stmt = conn
        .prepare(
            "SELECT caller_local_id, callee_text, call_line FROM blob_raw_calls
             WHERE parse_id = ?1 ORDER BY call_line, call_ordinal",
        )
        .map_err(ScopeResolverError::db)?;
    let rows = stmt
        .query_map(params![parse_id], |row| {
            Ok(RawCall {
                caller_local_id: row.get(0)?,
                callee_text: row.get(1)?,
                call_line: row.get(2)?,
            })
        })
        .map_err(ScopeResolverError::db)?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(ScopeResolverError::db)
}

/// 按设计查找顺序解析单个调用点（design L1101）：
/// 同文件 → import 指向的模块 → 同成员同名 → 其他成员同名 → external。
fn resolve_call<'a>(
    index: &'a MemberIndex,
    caller_snapshot: i64,
    caller_parse_id: i64,
    callee_text: &str,
) -> CallTarget<'a> {
    // 1. 同文件命中 → exact
    if let Some(syms) = index.parse_symbols.get(&caller_parse_id) {
        if let Some(syms) = syms.get(callee_text) {
            if let Some(sym) = syms.first() {
                return CallTarget::Resolved(sym, CONFIDENCE_EXACT);
            }
        }
    }
    // 2. import 命中（本成员或跨成员 repo）→ import_resolved
    // C 头文件伴生映射：import "hal/uart.h" 同时尝试 "hal/uart.c"
    //（声明在 .h、定义在 .c 的 C 惯例；tasks.md 15.3 fixture 依赖此语义）
    if let Some(imports) = index.parse_imports.get(&caller_parse_id) {
        for imp in imports {
            let mut candidates = vec![imp.clone()];
            if let Some(stem) = imp.strip_suffix(".h") {
                candidates.push(format!("{stem}.c"));
            }
            for cand in &candidates {
                if let Some(refs) = index.by_path_suffix.get(cand) {
                    for r in refs {
                        if let Some(syms) = index.parse_symbols.get(&r.parse_id) {
                            if let Some(syms) = syms.get(callee_text) {
                                if let Some(sym) = syms.first() {
                                    return CallTarget::Resolved(sym, CONFIDENCE_IMPORT_RESOLVED);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    // 3/4. 同名匹配：先同成员（无 import 证据 → name_only），再其他成员
    if let Some(syms) = index.by_name.get(callee_text) {
        if let Some(sym) = syms.iter().find(|s| s.snapshot_id == caller_snapshot) {
            return CallTarget::Resolved(sym, CONFIDENCE_NAME_ONLY);
        }
        if let Some(sym) = syms.iter().find(|s| s.snapshot_id != caller_snapshot) {
            return CallTarget::Resolved(sym, CONFIDENCE_NAME_ONLY);
        }
    }
    // 5. external 兜底
    CallTarget::External
}

/// import 文本规范化：`::`→`/`、去 `./` 前缀、统一小写。
fn normalize_import(text: &str) -> String {
    let t = text.trim().replace('\\', "/");
    let t = t.strip_prefix("./").unwrap_or(&t);
    let t = t.replace("::", "/");
    t.to_ascii_lowercase()
}

/// 路径的全部 `/` 分段后缀（如 `src/hal/uart.h` → `src/hal/uart.h`、
/// `hal/uart.h`、`uart.h`），供 import 后缀匹配。
fn path_suffix_keys(rel_path: &str) -> Vec<String> {
    let lower = rel_path.to_ascii_lowercase();
    let mut keys = Vec::new();
    let mut rest = lower.as_str();
    loop {
        keys.push(rest.to_string());
        match rest.find('/') {
            Some(i) => rest = &rest[i + 1..],
            None => break,
        }
    }
    keys
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::daemon::graph_store::schema::ensure_graph_schema;

    fn setup_conn() -> Connection {
        let conn = Connection::open_in_memory().expect("in-memory graph db");
        ensure_graph_schema(&conn).expect("graph schema");
        conn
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

    fn insert_entry(conn: &Connection, snap: i64, path_id: i64, blob_id: i64) {
        conn.execute(
            "INSERT INTO snapshot_entries (snapshot_id, path_id, blob_id, mode) VALUES (?1, ?2, ?3, 0)",
            params![snap, path_id, blob_id],
        )
        .expect("insert entry");
    }

    fn insert_parse(conn: &Connection, blob_id: i64, language: &str) -> i64 {
        conn.execute(
            "INSERT INTO blob_parses (blob_id, language, parser_fingerprint, status)
             VALUES (?1, ?2, 'fp-test', 'ok')",
            params![blob_id, language],
        )
        .expect("insert parse");
        conn.last_insert_rowid()
    }

    fn insert_symbol(conn: &Connection, parse_id: i64, local_id: i64, name: &str, hash: &str) {
        conn.execute(
            "INSERT INTO blob_symbols (
                 parse_id, local_id, symbol_hash, name, local_qualified_name,
                 lexical_parent_local_id, kind, visibility, start_line, end_line,
                 start_col, end_col, signature, depth
             ) VALUES (?1, ?2, ?3, ?4, ?4, NULL, 'function', 'public', 1, 2, 0, 0, '', 0)",
            params![parse_id, local_id, hash, name],
        )
        .expect("insert symbol");
    }

    fn insert_call(
        conn: &Connection,
        parse_id: i64,
        caller_local_id: Option<i64>,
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

    /// 造一个最小成员：snapshot + 一个文件 + 一个 parse；返回 (snapshot_id, parse_id)。
    fn insert_member(
        conn: &Connection,
        repo_id: i64,
        tree_sha: &str,
        rel_path: &str,
        blob_id: i64,
    ) -> (i64, i64) {
        let snap = insert_snapshot(conn, repo_id, tree_sha);
        let path_id = insert_path(conn, rel_path);
        insert_entry(conn, snap, path_id, blob_id);
        let parse_id = insert_parse(conn, blob_id, "rust");
        (snap, parse_id)
    }

    fn edges_of(conn: &Connection, scope_id: i64) -> Vec<(Option<String>, Option<String>, String)> {
        let mut stmt = conn
            .prepare(
                "SELECT callee_symbol_hash, callee_external_text, confidence
                 FROM resolved_edges WHERE scope_id = ?1 ORDER BY call_line",
            )
            .expect("prepare edges");
        let rows = stmt
            .query_map(params![scope_id], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?))
            })
            .expect("query edges");
        rows.map(|r| r.expect("edge row")).collect()
    }

    #[test]
    fn scope_key_is_deterministic_and_order_insensitive() {
        let a = compute_scope_key("project:7", &[3, 1, 2]);
        let b = compute_scope_key("project:7", &[2, 3, 1]);
        let c = compute_scope_key("project:8", &[1, 2, 3]);
        assert_eq!(a, b, "成员顺序无关");
        assert_ne!(a, c, "entity 不同则 key 不同");
        assert!(a.starts_with("project:7:"));
        let d = compute_scope_key("project:7", &[1, 2, 2, 3]);
        assert_eq!(a, d, "重复成员去重");
    }

    #[test]
    fn open_scope_reuses_same_key_and_stales_old_scope_on_member_change() {
        let conn = setup_conn();
        let first = open_scope(&conn, SCOPE_KIND_PROJECT, "project:7", &[1, 2]).expect("first");
        assert!(first.created);
        // 同 key 复用
        let reuse = open_scope(&conn, SCOPE_KIND_PROJECT, "project:7", &[2, 1]).expect("reuse");
        assert!(!reuse.created);
        assert_eq!(reuse.scope_id, first.scope_id);
        // 成员变化 → 新 scope，旧 scope 置 stale
        let second = open_scope(&conn, SCOPE_KIND_PROJECT, "project:7", &[1, 3]).expect("second");
        assert!(second.created);
        assert_ne!(second.scope_id, first.scope_id);
        let status: String = conn
            .query_row(
                "SELECT status FROM resolution_scopes WHERE scope_id = ?1",
                params![first.scope_id],
                |r| r.get(0),
            )
            .expect("old status");
        assert_eq!(status, "stale", "旧 scope 应置 stale");
        // 其他 entity 的 scope 不受影响
        let other = open_scope(&conn, SCOPE_KIND_PROJECT, "project:8", &[9]).expect("other");
        let status8: String = conn
            .query_row(
                "SELECT status FROM resolution_scopes WHERE scope_id = ?1",
                params![other.scope_id],
                |r| r.get(0),
            )
            .expect("other status");
        assert_eq!(status8, "building");
        // 空成员拒绝
        let err = open_scope(&conn, SCOPE_KIND_PROJECT, "project:9", &[]).expect_err("空成员");
        assert_eq!(err.code(), E_SCOPE_INVALID);
    }

    #[test]
    fn mark_scope_stale_marks_single_scope() {
        let conn = setup_conn();
        let s1 = open_scope(&conn, SCOPE_KIND_SNAPSHOT, "snapshot:1", &[1]).expect("s1");
        let s2 = open_scope(&conn, SCOPE_KIND_SNAPSHOT, "snapshot:2", &[2]).expect("s2");
        mark_scope_stale(&conn, s1.scope_id).expect("mark stale");
        let st1: String = conn
            .query_row(
                "SELECT status FROM resolution_scopes WHERE scope_id = ?1",
                params![s1.scope_id],
                |r| r.get(0),
            )
            .expect("st1");
        let st2: String = conn
            .query_row(
                "SELECT status FROM resolution_scopes WHERE scope_id = ?1",
                params![s2.scope_id],
                |r| r.get(0),
            )
            .expect("st2");
        assert_eq!(st1, "stale");
        assert_eq!(st2, "building", "其他 scope 不受影响");
        let err = mark_scope_stale(&conn, 999).expect_err("不存在");
        assert_eq!(err.code(), E_SCOPE_NOT_FOUND);
    }

    #[test]
    fn resolve_same_file_call_is_exact() {
        let conn = setup_conn();
        let (snap, parse) = insert_member(&conn, 1, "tree-a", "src/main.rs", 101);
        insert_symbol(&conn, parse, 1, "foo", "hash-foo");
        insert_symbol(&conn, parse, 2, "bar", "hash-bar");
        insert_call(&conn, parse, Some(2), "foo", 10, 1);
        let scope =
            open_scope(&conn, SCOPE_KIND_SNAPSHOT, "snapshot:snap", &[snap]).expect("scope");
        let report = resolve_scope(&conn, scope.scope_id).expect("resolve");
        assert_eq!(report.edges_written, 1);
        assert_eq!(report.calls_seen, 1);
        assert_eq!(report.external_calls, 0);
        let edges = edges_of(&conn, scope.scope_id);
        assert_eq!(edges.len(), 1);
        assert_eq!(edges[0].0.as_deref(), Some("hash-foo"));
        assert_eq!(edges[0].2, CONFIDENCE_EXACT);
        let status: String = conn
            .query_row(
                "SELECT status FROM resolution_scopes WHERE scope_id = ?1",
                params![scope.scope_id],
                |r| r.get(0),
            )
            .expect("status");
        assert_eq!(status, "ready");
    }

    #[test]
    fn resolve_import_hit_is_import_resolved_both_within_and_across_members() {
        let conn = setup_conn();
        // 成员 A：caller 文件 import "hal/uart.h"；成员 B 提供该路径与符号
        let (snap_a, parse_a) = insert_member(&conn, 1, "tree-a", "src/app.rs", 201);
        let (snap_b, parse_b) = insert_member(&conn, 2, "tree-b", "fw/hal/uart.h", 202);
        insert_symbol(&conn, parse_b, 1, "uart_send", "hash-uart");
        insert_import(&conn, parse_a, "hal/uart.h", "include");
        insert_call(&conn, parse_a, Some(1), "uart_send", 5, 1);
        // 本成员 import 命中：import 指向同成员的另一文件
        let (_snap_a2, parse_a2) = insert_member(&conn, 1, "tree-a", "src/util.rs", 203);
        insert_symbol(&conn, parse_a2, 1, "util_fn", "hash-util");
        insert_import(&conn, parse_a, "util.rs", "use");
        insert_call(&conn, parse_a, Some(1), "util_fn", 6, 2);
        let scope =
            open_scope(&conn, SCOPE_KIND_PROJECT, "project:ab", &[snap_a, snap_b]).expect("scope");
        let report = resolve_scope(&conn, scope.scope_id).expect("resolve");
        assert_eq!(report.calls_seen, 2);
        assert_eq!(report.external_calls, 0);
        let edges = edges_of(&conn, scope.scope_id);
        assert_eq!(edges.len(), 2);
        assert!(
            edges.iter().all(|e| e.2 == CONFIDENCE_IMPORT_RESOLVED),
            "import 命中（同/跨成员）均应 import_resolved: {edges:?}"
        );
        assert!(edges.iter().any(|e| e.0.as_deref() == Some("hash-uart")));
        assert!(edges.iter().any(|e| e.0.as_deref() == Some("hash-util")));
    }

    #[test]
    fn resolve_same_name_without_import_is_name_only() {
        let conn = setup_conn();
        // 同 repo 同名：成员 A 两个文件，caller 文件未 import 定义文件
        let (snap_a, parse_a) = insert_member(&conn, 1, "tree-a", "src/caller.rs", 301);
        let (_p, parse_def) = insert_member(&conn, 1, "tree-a", "src/def.rs", 302);
        insert_symbol(&conn, parse_def, 1, "helper", "hash-helper");
        insert_call(&conn, parse_a, Some(1), "helper", 3, 1);
        // 跨成员同名无 import：成员 B 同名符号
        let (snap_b, parse_b) = insert_member(&conn, 2, "tree-b", "other/def.rs", 303);
        insert_symbol(&conn, parse_b, 1, "helper", "hash-helper-b");
        insert_call(&conn, parse_a, Some(1), "helper", 4, 2);
        let scope =
            open_scope(&conn, SCOPE_KIND_PROJECT, "project:n", &[snap_a, snap_b]).expect("scope");
        resolve_scope(&conn, scope.scope_id).expect("resolve");
        let edges = edges_of(&conn, scope.scope_id);
        assert_eq!(edges.len(), 2);
        assert!(
            edges.iter().all(|e| e.2 == CONFIDENCE_NAME_ONLY),
            "无 import 证据的同名匹配应 name_only: {edges:?}"
        );
        assert!(
            edges.iter().all(|e| e.0.as_deref() == Some("hash-helper")),
            "同成员优先命中（两条调用都解析到同成员定义）"
        );
    }

    #[test]
    fn resolve_unmatched_call_becomes_external_name_only() {
        let conn = setup_conn();
        let (snap, parse) = insert_member(&conn, 1, "tree-a", "src/main.rs", 401);
        insert_symbol(&conn, parse, 1, "foo", "hash-foo");
        insert_call(&conn, parse, Some(1), "not_defined_anywhere", 9, 1);
        let scope = open_scope(&conn, SCOPE_KIND_SNAPSHOT, "snapshot:x", &[snap]).expect("scope");
        let report = resolve_scope(&conn, scope.scope_id).expect("resolve");
        assert_eq!(report.external_calls, 1);
        let edges = edges_of(&conn, scope.scope_id);
        assert_eq!(edges.len(), 1);
        assert_eq!(edges[0].1.as_deref(), Some("not_defined_anywhere"));
        assert_eq!(edges[0].2, CONFIDENCE_NAME_ONLY);
    }

    #[test]
    fn resolve_top_level_call_encodes_caller_local_id_zero() {
        let conn = setup_conn();
        let (snap, parse) = insert_member(&conn, 1, "tree-a", "src/main.rs", 501);
        insert_symbol(&conn, parse, 1, "foo", "hash-foo");
        insert_call(&conn, parse, None, "foo", 1, 1); // 顶层调用（caller_local_id NULL）
        let scope = open_scope(&conn, SCOPE_KIND_SNAPSHOT, "snapshot:t", &[snap]).expect("scope");
        resolve_scope(&conn, scope.scope_id).expect("resolve");
        let caller_local: i64 = conn
            .query_row(
                "SELECT caller_local_id FROM resolved_edges WHERE scope_id = ?1",
                params![scope.scope_id],
                |r| r.get(0),
            )
            .expect("caller local id");
        assert_eq!(caller_local, TOP_LEVEL_CALLER_LOCAL_ID, "顶层调用编码为 0");
    }

    #[test]
    fn resolve_scope_members_recomputes_only_requested_members() {
        let conn = setup_conn();
        // 成员 A/B 各一个文件，各一个调用
        let (snap_a, parse_a) = insert_member(&conn, 1, "tree-a", "src/a.rs", 601);
        let (snap_b, parse_b) = insert_member(&conn, 2, "tree-b", "src/b.rs", 602);
        insert_symbol(&conn, parse_a, 1, "fa", "hash-fa");
        insert_symbol(&conn, parse_b, 1, "fb", "hash-fb");
        insert_call(&conn, parse_a, Some(1), "fa", 1, 1);
        insert_call(&conn, parse_b, Some(1), "fb", 1, 1);
        let scope =
            open_scope(&conn, SCOPE_KIND_PROJECT, "project:inc", &[snap_a, snap_b]).expect("scope");
        resolve_scope(&conn, scope.scope_id).expect("全量 resolve");
        assert_eq!(edges_of(&conn, scope.scope_id).len(), 2);
        // 增量：只重算成员 A（先删 A 的边；B 的边保留）
        let report = resolve_scope_members(&conn, scope.scope_id, &[snap_a]).expect("增量 resolve");
        assert_eq!(report.members_resolved, vec![snap_a]);
        assert_eq!(report.edges_written, 1, "只写重算成员的边");
        let edges = edges_of(&conn, scope.scope_id);
        assert_eq!(edges.len(), 2, "B 的边保留");
        // 重算成员不属于 scope → 拒绝
        let err = resolve_scope_members(&conn, scope.scope_id, &[999]).expect_err("非法成员");
        assert_eq!(err.code(), E_SCOPE_INVALID);
    }

    #[test]
    fn resolve_unknown_scope_and_scope_members_roundtrip() {
        let conn = setup_conn();
        let err = resolve_scope(&conn, 999).expect_err("不存在 scope");
        assert_eq!(err.code(), E_SCOPE_NOT_FOUND);
        let err = scope_members(&conn, 999).expect_err("不存在 scope 读成员");
        assert_eq!(err.code(), E_SCOPE_NOT_FOUND);
    }
}
