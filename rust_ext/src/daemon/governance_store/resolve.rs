//! 别名与 tombstone 解析及来源标记（tasks.md 9.2 / design §5.1、§8.3）
//!
//! 设计基线：`.kiro/specs/architecture-adr-convergence/design.md` §5.1
//! （workspace 模型：view / alias / tombstone）、§6.4（合并计划应用语义）。
//! Requirements 覆盖：4.12（治理行引用的 `symbol_hash` 在图谱中不存在时仍
//! 返回治理行不报错）、17.8（绑定到 `test_residue` tombstone 的治理行返回时
//! 标记来源）。
//!
//! 解析语义（[`resolve_workspace`]）：
//!
//! 1. 请求 id 的行 `kind != 'tombstone'`（active/archived view）→
//!    [`ResolveStatus::Live`]（请求即存活）；
//! 2. tombstone 行带 `alias_of` → 沿链解析到存活 view →
//!    [`ResolveStatus::AliasResolved`]（最多 32 层；环 →
//!    `E_RESOLVE_ALIAS_CYCLE` fail-closed）；
//! 3. tombstone 无 `alias_of`（终局）→ [`ResolveStatus::Tombstoned`]，reason
//!    取自 `workspace_aliases`（workspaces 无 reason 列；8.4 应用时终局
//!    tombstone 的 reason 唯一落点即该表，每行恰一条指向自身的条目）；
//! 4. 请求 id 或链上目标不存在 → [`ResolveStatus::Missing`]（治理行不受影响，
//!    Req 4.12 同语义：引用缺失不是错误）。
//!
//! 来源标记（Req 17.8）：解析终点 reason == `test_residue` 时
//! [`ResolvedWorkspace::source_marker`] 为 `Some("test_residue")`——查询治理
//! 行（绑定到 test_residue tombstone）返回时按此标记来源；其余 reason 不标记。
//!
//! symbol 引用检查（[`check_symbol_refs`]，Req 4.12）：图谱中不存在的
//! `symbol_hash` 以 `present=false` 标记返回，**不报错**——治理行
//! （`task_symbol_changes` / `task_quality_findings`）照常返回；图谱库不可用
//! （`E_GRAPH_UNAVAILABLE` 路径）时同样全部标记缺失并照常返回。

use std::collections::HashSet;

use rusqlite::Connection;

use super::graph_access::{GraphAccess, GraphAccessError};

/// 别名链环（fail-closed，Req 17.4 合并应用不应产生环）。
pub const E_RESOLVE_ALIAS_CYCLE: &str = "E_RESOLVE_ALIAS_CYCLE";
/// 解析期数据库错误（读 schema/查询失败，fail-closed）。
pub const E_RESOLVE_DB_ERROR: &str = "E_RESOLVE_DB_ERROR";
/// `test_residue` 来源标记常量（Req 17.8）。
pub const SOURCE_MARKER_TEST_RESIDUE: &str = "test_residue";

/// 别名链最大深度（防御性上限；8.4 应用的别名链至多一层，32 为宽松上界）。
const MAX_ALIAS_DEPTH: usize = 32;

/// workspace 解析状态。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolveStatus {
    /// 请求 id 即存活 view（active/archived）
    Live,
    /// 经别名/tombstone `alias_of` 链解析到存活 view
    AliasResolved,
    /// 终局 tombstone（无存活目标），reason 来自 `workspace_aliases`
    Tombstoned {
        /// tombstone 原因（test_residue / path_missing / relative_path /
        /// nested_scope / dangling_reference 等）
        reason: String,
    },
    /// 请求 id 或别名链目标在 `workspaces` 表不存在（非错误；治理行照常返回）
    Missing,
}

/// workspace 解析结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedWorkspace {
    /// 治理行引用的原始 id（永不改变）
    pub requested_id: i64,
    /// 解析终点 id（Live = 请求 id；AliasResolved = 存活 view id；
    /// Tombstoned/Missing = 终点行 id / 链断点 id）
    pub resolved_id: i64,
    /// 解析状态
    pub status: ResolveStatus,
    /// 来源标记（Req 17.8）：仅当终点 reason == `test_residue` 时为
    /// `Some("test_residue")`，其余为 None
    pub source_marker: Option<String>,
}

/// 解析错误（fail-closed：仅环等数据损坏形态）。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{code}: {message}")]
pub struct ResolveError {
    /// 稳定错误码
    pub code: String,
    /// 人读信息
    pub message: String,
}

impl ResolveError {
    pub(crate) fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.to_string(),
            message: message.into(),
        }
    }
}

/// 将治理行引用的 workspace id 解析到存活 view / tombstone 终点。
///
/// 治理查询按 [`ResolvedWorkspace::resolved_id`] 归并到 view；`status` 与
/// `source_marker` 随行返回（Req 17.8），引用缺失不是错误（Req 4.12 同语义）。
pub fn resolve_workspace(
    conn: &Connection,
    requested_id: i64,
) -> Result<ResolvedWorkspace, ResolveError> {
    let mut current = requested_id;
    let mut visited: HashSet<i64> = HashSet::new();
    visited.insert(current);
    let mut depth = 0usize;

    loop {
        let row: Option<(String, Option<i64>)> = {
            let mut stmt = conn
                .prepare("SELECT kind, alias_of FROM workspaces WHERE id = ?1")
                .map_err(|err| ResolveError::new(E_RESOLVE_DB_ERROR, format!("查询失败: {err}")))?;
            let found = stmt
                .query_row(rusqlite::params![current], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, Option<i64>>(1)?))
                })
                .ok();
            found
        };
        let Some((kind, alias_of)) = row else {
            // 请求 id 或链上目标不存在：非错误（Req 4.12 同语义）
            return Ok(ResolvedWorkspace {
                requested_id,
                resolved_id: current,
                status: ResolveStatus::Missing,
                source_marker: None,
            });
        };
        if kind != "tombstone" {
            // 存活 view（active/archived）
            let status = if current == requested_id {
                ResolveStatus::Live
            } else {
                ResolveStatus::AliasResolved
            };
            return Ok(ResolvedWorkspace {
                requested_id,
                resolved_id: current,
                status,
                source_marker: None,
            });
        }
        match alias_of {
            Some(next) => {
                depth += 1;
                if depth > MAX_ALIAS_DEPTH || !visited.insert(next) {
                    return Err(ResolveError::new(
                        E_RESOLVE_ALIAS_CYCLE,
                        format!(
                            "别名链环或超深（depth={depth}）：#{requested_id} → #{current} → #{next}"
                        ),
                    ));
                }
                current = next;
            }
            None => {
                // 终局 tombstone：reason 在 workspace_aliases（指向自身的条目）
                let reason: String = {
                    let mut stmt = conn
                        .prepare(
                            "SELECT reason FROM workspace_aliases WHERE workspace_id = ?1 LIMIT 1",
                        )
                        .map_err(|err| {
                            ResolveError::new(E_RESOLVE_DB_ERROR, format!("查询失败: {err}"))
                        })?;
                    stmt.query_row(rusqlite::params![current], |r| r.get::<_, String>(0))
                        .unwrap_or_default()
                };
                let marker = if reason == SOURCE_MARKER_TEST_RESIDUE {
                    Some(SOURCE_MARKER_TEST_RESIDUE.to_string())
                } else {
                    None
                };
                return Ok(ResolvedWorkspace {
                    requested_id,
                    resolved_id: current,
                    status: ResolveStatus::Tombstoned { reason },
                    source_marker: marker,
                });
            }
        }
    }
}

/// 单个 symbol_hash 在图谱中的存在性检查结果（Req 4.12）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SymbolRefCheck {
    /// 治理行引用的 symbol_hash
    pub symbol_hash: String,
    /// 图谱中是否存在（false = 缺失，治理行仍返回不报错）
    pub present: bool,
}

/// 检查治理行引用的 symbol_hash 在图谱中的存在性（Req 4.12）。
///
/// - 图谱门不可用（`E_GRAPH_UNAVAILABLE` 路径）→ 全部标记缺失，**不报错**；
/// - 图谱可用但 symbol 表不存在（阶段 3 前 schema 未建）→ 全部标记缺失；
/// - 表存在 → 按 `symbol_hash` 列计数判存。
///
/// 返回顺序与输入一致；调用方把 `present=false` 作为行级标记随治理行返回。
pub fn check_symbol_refs(
    graph_gate: &GraphAccess,
    symbol_table: &str,
    hashes: &[String],
) -> Result<Vec<SymbolRefCheck>, GraphAccessError> {
    let graph_path = match graph_gate.require_graph() {
        Ok(path) => path,
        // 图谱不可用：全部缺失，治理行照常返回（Req 4.12 + 4.8 协同）
        Err(_) => {
            return Ok(hashes
                .iter()
                .map(|h| SymbolRefCheck {
                    symbol_hash: h.clone(),
                    present: false,
                })
                .collect());
        }
    };
    let ro = rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let conn = match rusqlite::Connection::open_with_flags(graph_path, ro) {
        Ok(conn) => conn,
        Err(_) => {
            // 打开失败（探测后状态变化）：同样标记缺失，不报错
            return Ok(hashes
                .iter()
                .map(|h| SymbolRefCheck {
                    symbol_hash: h.clone(),
                    present: false,
                })
                .collect());
        }
    };
    // symbol 表不存在（schema 未建）→ 全部缺失
    let table_exists: bool = conn
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name = ?1",
            rusqlite::params![symbol_table],
            |r| r.get::<_, i64>(0),
        )
        .map(|n| n > 0)
        .unwrap_or(false);
    if !table_exists {
        return Ok(hashes
            .iter()
            .map(|h| SymbolRefCheck {
                symbol_hash: h.clone(),
                present: false,
            })
            .collect());
    }
    let mut stmt = conn
        .prepare(&format!(
            "SELECT COUNT(*) FROM {} WHERE symbol_hash = ?1",
            symbol_table
        ))
        .map_err(|err| GraphAccessError {
            code: super::graph_access::E_GRAPH_UNAVAILABLE.to_string(),
            message: format!("symbol 存在性查询失败: {err}"),
        })?;
    hashes
        .iter()
        .map(|h| {
            let count: i64 = stmt
                .query_row(rusqlite::params![h], |r| r.get(0))
                .unwrap_or(0);
            Ok(SymbolRefCheck {
                symbol_hash: h.clone(),
                present: count > 0,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use tempfile::TempDir;

    /// 治理库 fixture：存活 view / 别名链 / 终局 tombstone / 环 / 缺行
    fn make_governance() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE workspaces (
                 id INTEGER PRIMARY KEY,
                 name TEXT NOT NULL,
                 root_path TEXT NOT NULL,
                 created_at REAL NOT NULL,
                 is_active INTEGER NOT NULL DEFAULT 1,
                 description TEXT,
                 active_task_id TEXT,
                 runtime_policy TEXT NOT NULL DEFAULT 'standard',
                 repo_id INTEGER,
                 canonical_root TEXT NOT NULL DEFAULT '',
                 scope_prefix TEXT NOT NULL DEFAULT '',
                 display_root TEXT NOT NULL DEFAULT '',
                 kind TEXT NOT NULL DEFAULT 'checkout',
                 status TEXT NOT NULL DEFAULT 'active',
                 alias_of INTEGER
             );
             CREATE TABLE workspace_aliases (
                 alias_id INTEGER PRIMARY KEY,
                 workspace_id INTEGER NOT NULL REFERENCES workspaces(id),
                 legacy_source TEXT NOT NULL CHECK (legacy_source IN ('main_db_workspaces','daemon_registry')),
                 legacy_key TEXT NOT NULL,
                 raw_root TEXT NOT NULL,
                 reason TEXT NOT NULL CHECK (reason IN
                     ('path_alias','nested_scope','worktree_of','test_residue','dangling_reference','relative_path','path_missing')),
                 migrated_at REAL NOT NULL
             );",
        )
        .unwrap();
        // ws 1 存活 view；ws 2 别名 tombstone → 1；ws 3 → 2（链）；ws 6 archived view
        conn.execute_batch(
            "INSERT INTO workspaces (id, name, root_path, created_at, kind, status)
             VALUES (1, 'main', 'C:/repo/main', 1.0, 'checkout', 'active'),
                    (2, 'alias', 'C:/repo/main', 2.0, 'tombstone', 'tombstone'),
                    (3, 'nested', 'C:/repo/main', 3.0, 'tombstone', 'tombstone'),
                    (6, 'archived', 'C:/repo/old', 6.0, 'checkout', 'archived');
             UPDATE workspaces SET alias_of = 1 WHERE id = 2;
             UPDATE workspaces SET alias_of = 2 WHERE id = 3;
             INSERT INTO workspace_aliases (workspace_id, legacy_source, legacy_key, raw_root, reason, migrated_at)
             VALUES (1, 'main_db_workspaces', '1', 'C:/repo/main', 'path_alias', 0.0),
                    (2, 'main_db_workspaces', '2', 'C:/repo/main', 'path_alias', 0.0),
                    (3, 'main_db_workspaces', '3', 'C:/repo/main', 'nested_scope', 0.0);",
        )
        .unwrap();
        // ws 4 终局 tombstone test_residue；ws 5 终局 tombstone path_missing
        conn.execute_batch(
            "INSERT INTO workspaces (id, name, root_path, created_at, kind, status)
             VALUES (4, 'res', 'C:/temp/x_ws', 4.0, 'tombstone', 'tombstone'),
                    (5, 'gone', 'D:/missing', 5.0, 'tombstone', 'tombstone');
             INSERT INTO workspace_aliases (workspace_id, legacy_source, legacy_key, raw_root, reason, migrated_at)
             VALUES (4, 'main_db_workspaces', '4', 'C:/temp/x_ws', 'test_residue', 0.0),
                    (5, 'main_db_workspaces', '5', 'D:/missing', 'path_missing', 0.0);",
        )
        .unwrap();
        // ws 10 ↔ ws 11 环
        conn.execute_batch(
            "INSERT INTO workspaces (id, name, root_path, created_at, kind, status, alias_of)
             VALUES (10, 'a', 'C:/x/a', 10.0, 'tombstone', 'tombstone', 11),
                    (11, 'b', 'C:/x/b', 11.0, 'tombstone', 'tombstone', 10);",
        )
        .unwrap();
        conn
    }

    #[test]
    fn test_resolve_live_alias_chain_tombstone_missing() {
        let conn = make_governance();

        // Live：存活 view
        let r = resolve_workspace(&conn, 1).unwrap();
        assert_eq!(r.status, ResolveStatus::Live);
        assert_eq!(r.resolved_id, 1);
        assert_eq!(r.source_marker, None);

        // archived view 也是 Live（非 tombstone）
        let r = resolve_workspace(&conn, 6).unwrap();
        assert_eq!(r.status, ResolveStatus::Live);

        // AliasResolved：别名 → 存活
        let r = resolve_workspace(&conn, 2).unwrap();
        assert_eq!(r.status, ResolveStatus::AliasResolved);
        assert_eq!(r.resolved_id, 1);
        assert_eq!(r.source_marker, None, "path_alias 不标记来源");

        // 链解析：ws3 → ws2 → ws1
        let r = resolve_workspace(&conn, 3).unwrap();
        assert_eq!(r.status, ResolveStatus::AliasResolved);
        assert_eq!(r.resolved_id, 1);

        // 终局 tombstone test_residue → 标记来源（Req 17.8）
        let r = resolve_workspace(&conn, 4).unwrap();
        assert_eq!(
            r.status,
            ResolveStatus::Tombstoned {
                reason: "test_residue".to_string()
            }
        );
        assert_eq!(r.source_marker, Some("test_residue".to_string()));

        // 终局 tombstone path_missing → 不标记
        let r = resolve_workspace(&conn, 5).unwrap();
        assert_eq!(
            r.status,
            ResolveStatus::Tombstoned {
                reason: "path_missing".to_string()
            }
        );
        assert_eq!(r.source_marker, None);

        // 缺行：非错误
        let r = resolve_workspace(&conn, 99).unwrap();
        assert_eq!(r.status, ResolveStatus::Missing);
        assert_eq!(r.resolved_id, 99);
        assert_eq!(r.source_marker, None);
    }

    #[test]
    fn test_resolve_alias_cycle_fail_closed() {
        let conn = make_governance();
        let err = resolve_workspace(&conn, 10).unwrap_err();
        assert_eq!(err.code, E_RESOLVE_ALIAS_CYCLE);
    }

    #[test]
    fn test_check_symbol_refs_missing_from_graph_no_error() {
        // 图谱门不可用：全部标记缺失且不报错（Req 4.12 + 4.8 协同）
        let tmp = TempDir::new().unwrap();
        let gate = GraphAccess::probe(&tmp.path().join("graph.db"));
        assert!(gate.is_unavailable());

        let checks = check_symbol_refs(&gate, "blob_symbols", &["h1".into(), "h2".into()]).unwrap();
        assert_eq!(
            checks,
            vec![
                SymbolRefCheck {
                    symbol_hash: "h1".into(),
                    present: false
                },
                SymbolRefCheck {
                    symbol_hash: "h2".into(),
                    present: false
                },
            ]
        );
    }

    #[test]
    fn test_check_symbol_refs_with_graph_fixture() {
        let tmp = TempDir::new().unwrap();
        let graph_path: PathBuf = tmp.path().join("graph.db");
        {
            let conn = Connection::open(&graph_path).unwrap();
            conn.execute_batch(
                "CREATE TABLE blob_symbols (
                     blob_id INTEGER NOT NULL,
                     symbol_hash TEXT NOT NULL
                 );
                 INSERT INTO blob_symbols VALUES (1, 'h1');",
            )
            .unwrap();
        }
        let gate = GraphAccess::probe(&graph_path);
        let checks = check_symbol_refs(&gate, "blob_symbols", &["h1".into(), "h2".into()]).unwrap();
        assert!(checks[0].present);
        assert!(
            !checks[1].present,
            "图谱缺失的 symbol_hash 标记 present=false（治理行仍返回）"
        );

        // schema 未建（表不存在）→ 全部缺失不报错
        std::fs::write(tmp.path().join("empty.db"), b"").unwrap();
        let gate2 = GraphAccess::probe(&tmp.path().join("empty.db"));
        let checks = check_symbol_refs(&gate2, "blob_symbols", &["h1".into()]).unwrap();
        assert!(!checks[0].present);
    }
}
