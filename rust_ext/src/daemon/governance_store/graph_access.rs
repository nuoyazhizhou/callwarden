//! 图谱库访问降级层（tasks.md 9.1 / design §8.4「双库形态的关键不变量」）
//!
//! 设计基线：`.kiro/specs/architecture-adr-convergence/design.md` §8.4（不变量：
//! 「任何治理操作的正确性不依赖图谱库是否存在。图谱库缺失时，治理 RPC 仍然
//! 可用，图谱 RPC 返回明确的 `graph_unavailable` 错误」）、§13 风险表。
//! Requirements 覆盖：4.6（graph.db 只以整数值引用 repo 与 workspace，不声明
//! 外键）、4.7（不使用跨库事务）、4.8（图谱库缺失或打不开 → 图谱 RPC 返回
//! `graph_unavailable`，治理 RPC 保持可用）。
//!
//! 职责边界：
//!
//! - 本模块是**治理库侧**的图谱访问门面：图谱 RPC（符号/调用边/快照查询等，
//!   阶段 3 起落 `graph.db`）必须经 [`GraphAccess::require_graph`] 门后才允许
//!   打开图谱库；门关闭时返回 [`E_GRAPH_UNAVAILABLE`]；
//! - 治理 RPC（任务/租约/裁决等，`governance.db`）**不经**本模块——其正确性
//!   不依赖图谱库存在（Req 4.8 不变量的另一半，由测试固定）；
//! - **不创建/不迁移图谱 schema**：graph.db 的 DDL 归阶段 3（tasks.md 12.1，
//!   `graph_store/schema.rs`）；本模块只做存在性/可打开性探测（mode=ro，无
//!   副作用）；
//! - **禁止跨库事务**（Req 4.7）：治理连接与图谱连接从不共享事务；本模块不
//!   提供任何跨连接事务 API，并以 [`ensure_no_governance_foreign_keys`] 守卫
//!   图谱库侧 DDL 不外键引用治理表（Req 4.6：graph.db 只以整数值引用 repo 与
//!   workspace）。
//!
//! 探测语义：`mode=ro` 打开——文件不存在 → `Unavailable`（缺失）；文件存在但
//! 打不开（损坏/锁不可恢复）→ `Unavailable`（带原因）；可打开 → `Available`。
//! 探测不做任何写入（不创建空文件、不建 schema）。

use std::path::{Path, PathBuf};

use rusqlite::{Connection, OpenFlags};

/// 图谱库不可用（缺失或打不开；图谱 RPC 降级，Req 4.8）。
pub const E_GRAPH_UNAVAILABLE: &str = "E_GRAPH_UNAVAILABLE";
/// 图谱库 DDL 违反整数引用/无外键约束（Req 4.6）。
pub const E_GRAPH_FK_FORBIDDEN: &str = "E_GRAPH_FK_FORBIDDEN";

/// 图谱库访问状态（探测结果 + 门）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GraphAccess {
    /// 图谱库存在且可打开（图谱 RPC 可用）
    Available {
        /// graph.db 路径
        path: PathBuf,
    },
    /// 图谱库缺失或打不开（降级；治理 RPC 不受影响，Req 4.8）
    Unavailable {
        /// graph.db 期望路径
        path: PathBuf,
        /// 不可用原因（缺失 / 打开失败信息）
        reason: String,
    },
}

/// 图谱访问错误（fail-closed：图谱 RPC 必须处理的降级路径）。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{code}: {message}")]
pub struct GraphAccessError {
    /// 稳定错误码
    pub code: String,
    /// 人读信息
    pub message: String,
}

impl GraphAccess {
    /// 探测 graph.db 可用性（mode=ro，无副作用：不创建文件、不建 schema）。
    pub fn probe(path: &Path) -> GraphAccess {
        if !path.exists() {
            return GraphAccess::Unavailable {
                path: path.to_path_buf(),
                reason: format!("图谱库不存在: {}", path.display()),
            };
        }
        let ro = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        match Connection::open_with_flags(path, ro) {
            Ok(conn) => {
                // 可用性确认必须读库文件头（schema 查询）：SQLite 惰性打开，
                // 常量查询（SELECT 1）不会触碰损坏文件的错误页
                let ok = conn
                    .query_row("SELECT COUNT(*) FROM sqlite_master", [], |r| {
                        r.get::<_, i64>(0)
                    })
                    .is_ok();
                if ok {
                    GraphAccess::Available {
                        path: path.to_path_buf(),
                    }
                } else {
                    GraphAccess::Unavailable {
                        path: path.to_path_buf(),
                        reason: format!("图谱库无法响应查询: {}", path.display()),
                    }
                }
            }
            Err(err) => GraphAccess::Unavailable {
                path: path.to_path_buf(),
                reason: format!("图谱库打不开: {} ({err})", path.display()),
            },
        }
    }

    /// 图谱 RPC 门：Unavailable 时返回 `E_GRAPH_UNAVAILABLE`（Req 4.8）；
    /// Available 时放行（调用方拿到 graph.db 路径后自行打开连接执行查询）。
    pub fn require_graph(&self) -> Result<&Path, GraphAccessError> {
        match self {
            GraphAccess::Available { path } => Ok(path),
            GraphAccess::Unavailable { path, reason } => Err(GraphAccessError {
                code: E_GRAPH_UNAVAILABLE.to_string(),
                message: format!(
                    "图谱 RPC 降级（治理 RPC 不受影响）: {reason} [path={}]",
                    path.display()
                ),
            }),
        }
    }

    /// 是否降级（治理 RPC 分支判断用；治理 RPC 自身不经本模块）。
    pub fn is_unavailable(&self) -> bool {
        matches!(self, GraphAccess::Unavailable { .. })
    }
}

/// 治理库表名集合（图谱库禁止外键引用的目标，Req 4.6）。
///
/// 来源：7.2 分类常量中 classify 为 **G 层**的全部表（静态清单，聚合
/// `LAYER_G_*` 分组常量）+ 迁移身份特判 `authority_meta`。K/H 层表阶段 3 后
/// 与图谱同库（graph.db），同库外键合法，不在禁止目标内。图谱库 DDL 只允许
/// 以**整数值**引用 repo_id / workspace_id（快照时点值），不声明 `REFERENCES`
/// 到治理表。
fn governance_table_names() -> Vec<String> {
    let groups: [&[&str]; 8] = [
        crate::daemon::migration::table_classification::LAYER_G_IDENTITY,
        crate::daemon::migration::table_classification::LAYER_G_TASKS,
        crate::daemon::migration::table_classification::LAYER_G_ROLE_CONTRACT,
        crate::daemon::migration::table_classification::LAYER_G_VERDICT_GATE,
        crate::daemon::migration::table_classification::LAYER_G_P3_IDENTITY,
        crate::daemon::migration::table_classification::LAYER_G_LEASE_LEDGER,
        crate::daemon::migration::table_classification::LAYER_G_AUDIT_AUTH,
        crate::daemon::migration::table_classification::LAYER_G_RULES_CONFIG,
    ];
    let mut names: Vec<String> = groups
        .into_iter()
        .flatten()
        .map(|s| s.to_string())
        .collect();
    names.extend(
        super::super::migration::split_governance::GOVERNANCE_IDENTITY_EXTRA_TABLES
            .iter()
            .map(|s| s.to_string()),
    );
    names.sort();
    names.dedup();
    names
}

/// 守卫图谱库 DDL：任何建表语句不得 `REFERENCES` 治理/图谱 G/K/H 层表
/// （Req 4.6：graph.db 只以整数值引用 repo 与 workspace，不声明外键）。
///
/// 检查对象：`graph_conn` 的 `sqlite_master.sql`（已存在的表）。阶段 3 建表
/// 后调用；发现违规即 fail-closed。
pub fn ensure_no_governance_foreign_keys(graph_conn: &Connection) -> Result<(), GraphAccessError> {
    let targets = governance_table_names();
    let ddl: Vec<(String, String)> = {
        let mut stmt = graph_conn
            .prepare("SELECT name, sql FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%'")
            .map_err(|err| GraphAccessError {
                code: E_GRAPH_FK_FORBIDDEN.to_string(),
                message: format!("读 DDL 失败: {err}"),
            })?;
        let it = stmt
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
            .map_err(|err| GraphAccessError {
                code: E_GRAPH_FK_FORBIDDEN.to_string(),
                message: format!("{err}"),
            })?;
        it.collect::<Result<Vec<_>, _>>()
            .map_err(|err| GraphAccessError {
                code: E_GRAPH_FK_FORBIDDEN.to_string(),
                message: format!("{err}"),
            })?
    };
    for (table, sql) in &ddl {
        for target in &targets {
            if target == table {
                continue; // 自引用/同库表名出现不算（只查 REFERENCES 指向治理表）
            }
            if sql
                .to_lowercase()
                .contains(&format!("references {}", target.to_lowercase()))
                || sql
                    .to_lowercase()
                    .contains(&format!("references \"{}", target.to_lowercase()))
            {
                return Err(GraphAccessError {
                    code: E_GRAPH_FK_FORBIDDEN.to_string(),
                    message: format!(
                        "图谱表 {table} 外键引用治理表 {target}，违反 Req 4.6（graph.db 只以整数值引用）"
                    ),
                });
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn test_missing_graph_reports_unavailable() {
        let tmp = TempDir::new().unwrap();
        let access = GraphAccess::probe(&tmp.path().join("graph.db"));
        assert!(access.is_unavailable());
        let err = access.require_graph().unwrap_err();
        assert_eq!(err.code, E_GRAPH_UNAVAILABLE);
    }

    #[test]
    fn test_empty_graph_file_available() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("graph.db");
        // 0 字节文件是合法空 SQLite 库；探测 ro 打开成功且不写任何 schema
        std::fs::write(&path, b"").unwrap();
        let access = GraphAccess::probe(&path);
        assert!(
            matches!(access, GraphAccess::Available { .. }),
            "access={access:?}"
        );
        assert!(access.require_graph().is_ok());
    }

    #[test]
    fn test_corrupt_graph_reports_unavailable() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("graph.db");
        std::fs::write(&path, b"not a sqlite database at all .........").unwrap();
        let access = GraphAccess::probe(&path);
        assert!(access.is_unavailable());
        let err = access.require_graph().unwrap_err();
        assert_eq!(err.code, E_GRAPH_UNAVAILABLE);
    }

    #[test]
    fn test_governance_side_unaffected_when_graph_unavailable() {
        // 不变量（Req 4.8）：图谱库缺失时治理 RPC 侧（governance.db 读写）保持可用
        let tmp = TempDir::new().unwrap();
        let gov_path = tmp.path().join("governance.db");
        let access = GraphAccess::probe(&tmp.path().join("graph.db"));
        assert!(access.is_unavailable());

        let conn = Connection::open(&gov_path).unwrap();
        conn.execute_batch("CREATE TABLE t (id INTEGER PRIMARY KEY);")
            .unwrap();
        conn.execute("INSERT INTO t VALUES (1)", []).unwrap();
        let n: i64 = conn
            .query_row("SELECT COUNT(*) FROM t", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 1, "治理库独立于图谱库可用");
    }

    #[test]
    fn test_no_cross_db_transaction_governance_commit_stands() {
        // Req 4.7：治理连接与图谱连接独立提交；图谱连接失效不回滚治理写入
        let tmp = TempDir::new().unwrap();
        let gov_path = tmp.path().join("governance.db");
        let conn = Connection::open(&gov_path).unwrap();
        conn.execute_batch("CREATE TABLE t (id INTEGER PRIMARY KEY);")
            .unwrap();
        conn.execute_batch("BEGIN IMMEDIATE; INSERT INTO t VALUES (7); COMMIT;")
            .unwrap();

        // 图谱连接指向坏文件：与治理连接无任何事务关联
        // （SQLite 惰性打开：打开成功但任何读库头的查询失败）
        let bad = tmp.path().join("graph.db");
        std::fs::write(&bad, b"junk").unwrap();
        let graph_ro = Connection::open_with_flags(
            &bad,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        );
        let graph_broken = graph_ro
            .and_then(|c| {
                c.query_row("SELECT COUNT(*) FROM sqlite_master", [], |r| {
                    r.get::<_, i64>(0)
                })
            })
            .is_err();
        assert!(graph_broken, "坏图谱文件应无法读 schema");
        let n: i64 = conn
            .query_row("SELECT COUNT(*) FROM t WHERE id = 7", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 1, "治理事务提交不受图谱连接影响");
    }

    #[test]
    fn test_ensure_no_governance_foreign_keys() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("graph.db");
        let conn = Connection::open(&path).unwrap();
        // 违规：图谱表外键引用治理表（Req 4.6 禁止）
        conn.execute_batch(
            "CREATE TABLE blobs (blob_id INTEGER PRIMARY KEY, ws_id INTEGER REFERENCES workspaces(id));",
        )
        .unwrap();
        let err = ensure_no_governance_foreign_keys(&conn).unwrap_err();
        assert_eq!(err.code, E_GRAPH_FK_FORBIDDEN);
        assert!(err.message.contains("workspaces"));

        // 合规：整数值引用（无 REFERENCES）
        let path2 = tmp.path().join("graph2.db");
        let conn2 = Connection::open(&path2).unwrap();
        conn2
            .execute_batch(
                "CREATE TABLE blob_symbols (
                 blob_id INTEGER NOT NULL,
                 workspace_id INTEGER NOT NULL,
                 repo_id INTEGER NOT NULL,
                 symbol_hash TEXT NOT NULL
             );",
            )
            .unwrap();
        ensure_no_governance_foreign_keys(&conn2).unwrap();
    }
}
