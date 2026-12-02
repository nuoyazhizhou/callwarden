//! `split_governance`：治理表迁移执行（tasks.md 8.1 / design §8）
//!
//! 设计基线：`.kiro/specs/architecture-adr-convergence/design.md` §8（迁移执行）。
//! Requirements 覆盖：4.1、4.2、12.8、15.12、16.6。
//!
//! 前提契约（由调用方保证，CLI 入口 8.4 做门禁）：
//!
//! - **daemon 停机时运行**（Req 12.8/15.12：不与 daemon 并发，杜绝写冲突）；
//! - **旧库只读**（Req 4.1）：本模块以 `ATTACH ... mode=ro` 打开旧库，物理上无法
//!   改写任何治理行；文件字节哈希在迁移前后必须一致（由 8.2/任务 10 校验）；
//! - **O 层不迁移**（Req 16.6）：K/H/O 层表一律跳过并记录在报告中。
//!
//! 复制语义：
//!
//! - 新建 `governance.db`（目标已存在则拒绝，`E_SPLIT_TARGET_EXISTS`）；
//! - design §4.1 未分类表 → fail-closed 中止（Req 4.4），并删除部分生成的目标文件；
//! - 一般 G 层表：从旧库 `sqlite_master` 取原 DDL 建表 + 整行复制（列形态保证一致，
//!   8.2 摘要平价的前提）；
//! - `workspaces`：按旧七列显式复制（同 id 同值，§8.2 / Req 16.3），再
//!   `append_workspaces_columns` + active 部分唯一索引（7.1 迁移路径）；
//! - `schema_version`：旧库有该表时**以旧库 DDL 重建并原样复制**（摘要平价优先），
//!   唯一性收窄说明（Req 16.8）改由迁移证据承载 `UNIQUENESS_NARROWING_NOTE`；
//!   旧库没有该表时保留 7.1 形态并记录收窄说明；
//! - `authority_meta`：先原样复制旧行，再调 [`AuthorityService::init_authority_meta`]
//!   （幂等补齐；保留旧 `db_uuid` / `restore_epoch`，不重置恢复纪元）；
//! - 五张新增表（7.1）在新库保持空表，由后续 RPC 填充。
//!
//! 任一步失败：回滚、关闭连接并删除部分生成的 `governance.db` / `-wal` / `-shm`。

use std::path::{Path, PathBuf};

use rusqlite::Connection;

use super::table_classification::{classify, Layer};
use crate::daemon::authority_service::AuthorityService;
use crate::daemon::governance_store::schema::{
    append_workspaces_columns, create_governance_schema, record_uniqueness_narrowing,
    GOVERNANCE_ADDED_TABLES, WORKSPACES_LEGACY_COLUMNS,
};

/// 治理身份特判表：design §5.1「治理库中的身份表」（STRUCTURE AuthorityMeta，
/// §6.6）与 tasks.md 8.1「调用 `init_authority_meta`」把 `authority_meta` 定为
/// 治理身份表；design §4.1 的主库清单编制于该表落库前（阶段 1 才写入主库），
/// 故 7.2 清单未收录。迁移按 G 层处理（复制 + init 幂等补齐），该缺口在
/// task.report 披露，交 Planner 修订 7.2 分类常量。
pub const GOVERNANCE_IDENTITY_EXTRA_TABLES: [&str; 1] = ["authority_meta"];

// ============================================
// 错误
// ============================================

/// 未分类表阻断（Req 4.4）。
pub const E_MIGRATION_UNCLASSIFIED_TABLE: &str = "E_MIGRATION_UNCLASSIFIED_TABLE";
/// 目标文件已存在（拒绝覆盖）。
pub const E_SPLIT_TARGET_EXISTS: &str = "E_SPLIT_TARGET_EXISTS";
/// 其他迁移失败。
pub const E_SPLIT_FAILED: &str = "E_SPLIT_FAILED";

/// 迁移执行错误（fail-closed：调用方据此中止并保留现场）。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{code}: {message}")]
pub struct SplitError {
    /// 稳定错误码
    pub code: String,
    /// 人读信息（含逐表差异/表名）
    pub message: String,
}

impl SplitError {
    pub(crate) fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.to_string(),
            message: message.into(),
        }
    }
}

// ============================================
// 结果
// ============================================

/// 单表复制统计。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableCopyStats {
    /// 表名
    pub table: String,
    /// 复制行数（新表为 0）
    pub row_count: u64,
}

/// `split_governance` 执行结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SplitOutcome {
    /// 新治理库路径
    pub governance_path: PathBuf,
    /// 已复制/新建的 G 层表统计（含 workspaces）
    pub copied_tables: Vec<TableCopyStats>,
    /// 跳过的非 G 层表：(表名, 层级)——K/H/O 层不迁移（Req 16.6）
    pub skipped_tables: Vec<(String, String)>,
    /// 五张新增表（7.1，新库空表）
    pub new_empty_tables: Vec<String>,
    /// 旧库存在 schema_version 并按旧形态平价复制
    pub legacy_schema_version_copied: bool,
    /// 唯一性收窄说明（Req 16.8）是否写入 schema_version
    /// （旧库有 schema_version 时为 false：说明由迁移证据承载）
    pub uniqueness_note_recorded: bool,
    /// init_authority_meta 返回的 db_uuid
    pub db_uuid: String,
}

// ============================================
// 执行
// ============================================

/// 执行治理表迁移：旧库 → `governance.db`（只复制 G 层）。
///
/// # 前提（调用方门禁）
/// - daemon 已停机（Req 12.8/15.12，CLI 入口 8.4 校验）；
/// - `legacy_path` 存在且可读；
/// - `governance_path` 不存在（拒绝覆盖）。
pub fn split_governance(
    legacy_path: &Path,
    governance_path: &Path,
    authority: &AuthorityService,
) -> Result<SplitOutcome, SplitError> {
    if governance_path.exists() {
        return Err(SplitError::new(
            E_SPLIT_TARGET_EXISTS,
            format!("目标已存在，拒绝覆盖：{}", governance_path.display()),
        ));
    }

    // 连接在内部块结束即关闭：Windows 上打开的句柄会阻止 cleanup_partial 删除文件
    let result = {
        let conn = Connection::open(governance_path)
            .map_err(|err| SplitError::new(E_SPLIT_FAILED, format!("无法创建目标库: {err}")))?;
        run_split(&conn, legacy_path, governance_path, authority)
    };
    if result.is_err() {
        // fail-closed：回滚已随连接关闭处理；删除部分生成的文件
        cleanup_partial(governance_path);
    }
    result
}

fn run_split(
    conn: &Connection,
    legacy_path: &Path,
    governance_path: &Path,
    authority: &AuthorityService,
) -> Result<SplitOutcome, SplitError> {
    create_governance_schema(conn)
        .map_err(|err| SplitError::new(E_SPLIT_FAILED, format!("建治理 schema 失败: {err}")))?;
    // 迁移路径：active 行部分唯一索引延后到合并计划应用之后（见 workspaces 分支
    // 注释）。7.1 全新建库路径会直接建索引，这里先移除，避免旧行
    // canonical_root 为空 + status 默认 active 触发唯一冲突；
    // 8.4 在应用合并计划后经 create_workspaces_active_unique_index 重建。
    conn.execute_batch("DROP INDEX IF EXISTS main.idx_workspaces_active_root_scope;")
        .map_err(|err| SplitError::new(E_SPLIT_FAILED, format!("{err}")))?;

    // 旧库只读 attach（Req 4.1：物理上无法改写）
    let legacy_uri = format!(
        "file:{}?mode=ro",
        legacy_path
            .to_string_lossy()
            .replace('\\', "/")
            .replace('\'', "''")
    );
    conn.execute_batch(&format!("ATTACH DATABASE '{legacy_uri}' AS legacy;"))
        .map_err(|err| SplitError::new(E_SPLIT_FAILED, format!("只读 attach 旧库失败: {err}")))?;

    // ---- 分类与阻断（Req 4.4）----
    let legacy_tables: Vec<String> = {
        let mut stmt = conn
            .prepare(
                "SELECT name FROM legacy.sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%' ORDER BY name",
            )
            .map_err(|err| SplitError::new(E_SPLIT_FAILED, format!("读旧库表清单失败: {err}")))?;
        let rows = stmt
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(|err| SplitError::new(E_SPLIT_FAILED, format!("{err}")))?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|err| SplitError::new(E_SPLIT_FAILED, format!("{err}")))?
    };
    let mut unclassified = Vec::new();
    let mut skipped: Vec<(String, String)> = Vec::new();
    let mut g_tables: Vec<String> = Vec::new();
    for table in &legacy_tables {
        let layer = match classify(table) {
            Some(layer) => Some(layer),
            // 治理身份特判（见 GOVERNANCE_IDENTITY_EXTRA_TABLES 文档）
            None if GOVERNANCE_IDENTITY_EXTRA_TABLES.contains(&table.as_str()) => {
                Some(Layer::G)
            }
            None => None,
        };
        match layer {
            Some(Layer::G) => g_tables.push(table.clone()),
            Some(layer) => skipped.push((table.clone(), layer.to_string())),
            None => unclassified.push(table.clone()),
        }
    }
    if !unclassified.is_empty() {
        return Err(SplitError::new(
            E_MIGRATION_UNCLASSIFIED_TABLE,
            format!(
                "design §4.1 未分类表 {} 张，迁移阻断：{}",
                unclassified.len(),
                unclassified.join(", ")
            ),
        ));
    }

    // ---- 事务内复制（FK 关闭，完整性由 8.2 foreign_key_check 校验）----
    conn.execute_batch("PRAGMA foreign_keys = OFF;")
        .map_err(|err| SplitError::new(E_SPLIT_FAILED, format!("{err}")))?;
    conn.execute_batch("BEGIN IMMEDIATE;")
        .map_err(|err| SplitError::new(E_SPLIT_FAILED, format!("开启事务失败: {err}")))?;

    let mut copied: Vec<TableCopyStats> = Vec::new();
    let mut legacy_schema_version_copied = false;

    // workspaces 先复制（workspace_aliases 等表引用其 id，读取顺序友好）
    if legacy_tables.iter().any(|t| t == "workspaces") {
        let rows = copy_workspaces(conn)?;
        copied.push(TableCopyStats {
            table: "workspaces".to_string(),
            row_count: rows,
        });
        append_workspaces_columns(conn)
            .map_err(|err| SplitError::new(E_SPLIT_FAILED, format!("追加 workspaces 列失败: {err}")))?;
        // 注意：active 行部分唯一索引不在此处创建——spec 阶段 2 顺序为
        // 「复制 → 执行 §8.3 workspace 合并 → 校验」，canonical_root/kind/status
        // 由合并计划应用（8.4 CLI 编排，经 7.4 确认门）填写后方可建索引
        // （Req 10.9；否则全行 canonical_root 为空且 status 默认 active 必然冲突）。
    }

    for table in &g_tables {
        match table.as_str() {
            "workspaces" => continue, // 已特判
            "schema_version" => {
                // 摘要平价优先：按旧库 DDL 重建并原样复制（16.8 说明由证据承载）
                recreate_from_legacy(conn, table)?;
                let rows = copy_rows(conn, table)?;
                copied.push(TableCopyStats {
                    table: table.clone(),
                    row_count: rows,
                });
                legacy_schema_version_copied = true;
            }
            "authority_meta" => {
                // 先原样复制（保留 db_uuid/restore_epoch），commit 后 init 幂等补齐
                recreate_from_legacy(conn, table)?;
                let rows = copy_rows(conn, table)?;
                copied.push(TableCopyStats {
                    table: table.clone(),
                    row_count: rows,
                });
            }
            t if GOVERNANCE_ADDED_TABLES.contains(&t) => {
                // 五张新增表：新库空表（由后续 RPC 填充），无旧行可复制
                copied.push(TableCopyStats {
                    table: table.clone(),
                    row_count: 0,
                });
            }
            _ => {
                recreate_from_legacy(conn, table)?;
                let rows = copy_rows(conn, table)?;
                copied.push(TableCopyStats {
                    table: table.clone(),
                    row_count: rows,
                });
            }
        }
    }

    // 旧库没有 schema_version：保留 7.1 形态与 governance-1 行，并记录收窄说明
    let mut uniqueness_note_recorded = false;
    if !legacy_schema_version_copied {
        record_uniqueness_narrowing(conn)
            .map_err(|err| SplitError::new(E_SPLIT_FAILED, format!("记录收窄说明失败: {err}")))?;
        uniqueness_note_recorded = true;
    }

    conn.execute_batch("COMMIT;")
        .map_err(|err| SplitError::new(E_SPLIT_FAILED, format!("提交事务失败: {err}")))?;

    // init_authority_meta（独立连接，须在事务提交后；幂等，保留已复制的旧键值）
    let db_uuid = authority.init_authority_meta().map_err(|err| {
        SplitError::new(
            E_SPLIT_FAILED,
            format!("init_authority_meta 失败: {err}"),
        )
    })?;

    // 统计新库行数（与复制统计对齐）
    for stats in &mut copied {
        if stats.table != "workspaces" || stats.row_count == 0 {
            let count: i64 = conn
                .query_row(
                    &format!("SELECT COUNT(*) FROM {}", quote_ident(&stats.table)),
                    [],
                    |r| r.get(0),
                )
                .map_err(|err| {
                    SplitError::new(E_SPLIT_FAILED, format!("统计 {} 行数失败: {err}", stats.table))
                })?;
            stats.row_count = count as u64;
        }
    }
    // workspaces 行数同样以新库为准
    if let Some(ws) = copied.iter_mut().find(|s| s.table == "workspaces") {
        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM workspaces", [], |r| r.get(0))
            .map_err(|err| SplitError::new(E_SPLIT_FAILED, format!("统计 workspaces 行数失败: {err}")))?;
        ws.row_count = count as u64;
    }

    let new_empty: Vec<String> = GOVERNANCE_ADDED_TABLES
        .iter()
        .filter(|t| !legacy_tables.iter().any(|l| l == *t))
        .map(|t| t.to_string())
        .collect();

    conn.execute_batch("DETACH DATABASE legacy;")
        .map_err(|err| SplitError::new(E_SPLIT_FAILED, format!("{err}")))?;

    Ok(SplitOutcome {
        governance_path: governance_path.to_path_buf(),
        copied_tables: copied,
        skipped_tables: skipped,
        new_empty_tables: new_empty,
        legacy_schema_version_copied,
        uniqueness_note_recorded,
        db_uuid,
    })
}

/// 复制 `workspaces`：同 id + 旧七列不变（§8.2 / Req 16.3）。返回行数。
fn copy_workspaces(conn: &Connection) -> Result<u64, SplitError> {
    // 旧库实际存在的列 ∩ {id + 旧七列}（id 是主键，§8.2 要求同 id）
    let legacy_cols: Vec<String> = pragma_columns(conn, "legacy", "workspaces")?;
    let mut copy_cols: Vec<&str> = vec!["id"];
    copy_cols.extend(
        WORKSPACES_LEGACY_COLUMNS
            .iter()
            .copied()
            .filter(|c| legacy_cols.iter().any(|l| l.eq_ignore_ascii_case(c))),
    );
    if !copy_cols.contains(&"id") {
        return Err(SplitError::new(
            E_SPLIT_FAILED,
            "旧库 workspaces 缺少 id 主键列，拒绝迁移",
        ));
    }
    if copy_cols.len() < WORKSPACES_LEGACY_COLUMNS.len() + 1 {
        // 缺列属于形态漂移，fail-closed（§8.2 要求七列不变）
        let missing: Vec<&str> = WORKSPACES_LEGACY_COLUMNS
            .iter()
            .copied()
            .filter(|c| !copy_cols.contains(c))
            .collect();
        return Err(SplitError::new(
            E_SPLIT_FAILED,
            format!("旧库 workspaces 缺少旧列：{}", missing.join(", ")),
        ));
    }
    let cols_sql = copy_cols
        .iter()
        .map(|c| quote_ident(c))
        .collect::<Vec<_>>()
        .join(", ");
    let rows = conn
        .execute(
            &format!(
                "INSERT INTO main.workspaces ({cols_sql}) SELECT {cols_sql} FROM legacy.workspaces"
            ),
            [],
        )
        .map_err(|err| SplitError::new(E_SPLIT_FAILED, format!("复制 workspaces 失败: {err}")))?;
    Ok(rows as u64)
}

/// 用旧库原 DDL 在新库重建表（保证列形态一致 → 摘要平价）。
fn recreate_from_legacy(conn: &Connection, table: &str) -> Result<(), SplitError> {
    let ddl: Option<String> = conn
        .query_row(
            "SELECT sql FROM legacy.sqlite_master WHERE type = 'table' AND name = ?1",
            [table],
            |r| r.get(0),
        )
        .map_err(|err| SplitError::new(E_SPLIT_FAILED, format!("读 {table} DDL 失败: {err}")))?;
    let ddl = ddl.ok_or_else(|| {
        SplitError::new(E_SPLIT_FAILED, format!("旧库表 {table} 缺少 CREATE 语句"))
    })?;
    conn.execute_batch(&format!("DROP TABLE IF EXISTS main.{};", quote_ident(table)))
        .map_err(|err| SplitError::new(E_SPLIT_FAILED, format!("{err}")))?;
    conn.execute_batch(&ddl)
        .map_err(|err| SplitError::new(E_SPLIT_FAILED, format!("按旧 DDL 重建 {table} 失败: {err}")))?;
    Ok(())
}

/// 整行复制（列形态一致时 `SELECT *` 等价）。
fn copy_rows(conn: &Connection, table: &str) -> Result<u64, SplitError> {
    let rows = conn
        .execute(
            &format!(
                "INSERT INTO main.{} SELECT * FROM legacy.{}",
                quote_ident(table),
                quote_ident(table)
            ),
            [],
        )
        .map_err(|err| SplitError::new(E_SPLIT_FAILED, format!("复制 {table} 失败: {err}")))?;
    Ok(rows as u64)
}

/// 读某 schema 下表的列名。
fn pragma_columns(conn: &Connection, schema: &str, table: &str) -> Result<Vec<String>, SplitError> {
    let mut stmt = conn
        .prepare(&format!(
            "PRAGMA {}.table_info({})",
            schema,
            quote_ident(table)
        ))
        .map_err(|err| SplitError::new(E_SPLIT_FAILED, format!("{err}")))?;
    let rows = stmt
        .query_map([], |row| row.get::<_, String>(1))
        .map_err(|err| SplitError::new(E_SPLIT_FAILED, format!("{err}")))?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|err| SplitError::new(E_SPLIT_FAILED, format!("{err}")))
}

/// `list_tables`（7.2）以同样规则过滤：type='table' 且非 `sqlite_%`；
/// 本模块对 attached schema 直接查询，不再重复封装。
fn quote_ident(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

/// 删除部分生成的目标文件（governance.db / -wal / -shm）。
fn cleanup_partial(governance_path: &Path) {
    let _ = std::fs::remove_file(governance_path);
    let _ = std::fs::remove_file(governance_path.with_extension("db-wal"));
    let _ = std::fs::remove_file(governance_path.with_extension("db-shm"));
    let _ = std::fs::remove_file(format!("{}-wal", governance_path.display()));
    let _ = std::fs::remove_file(format!("{}-shm", governance_path.display()));
}

// ============================================
// 测试
// ============================================

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::params;
    use tempfile::TempDir;

    /// 构建旧库（G/K/H/O 全层 + workspaces + authority_meta + schema_version）。
    fn make_legacy(dir: &TempDir, with_schema_version: bool) -> PathBuf {
        let path = dir.path().join("legacy.db");
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch(
            "CREATE TABLE workspaces (
                 id INTEGER PRIMARY KEY,
                 name TEXT NOT NULL,
                 root_path TEXT NOT NULL,
                 created_at REAL NOT NULL,
                 is_active INTEGER NOT NULL DEFAULT 1,
                 description TEXT,
                 active_task_id TEXT,
                 runtime_policy TEXT NOT NULL DEFAULT 'standard'
             );
             CREATE TABLE tasks (
                 id TEXT PRIMARY KEY,
                 title TEXT NOT NULL,
                 status TEXT NOT NULL DEFAULT 'open'
             );
             CREATE TABLE task_steps (
                 step_id TEXT PRIMARY KEY,
                 task_id TEXT NOT NULL REFERENCES tasks(id),
                 seq INTEGER NOT NULL,
                 status TEXT NOT NULL DEFAULT 'pending'
             );
             CREATE TABLE symbols (symbol_id INTEGER PRIMARY KEY, name TEXT NOT NULL);
             CREATE TABLE defect_patterns (pattern_id INTEGER PRIMARY KEY, pattern TEXT);
             CREATE TABLE token_savings_ledger (id INTEGER PRIMARY KEY, tokens INTEGER);",
        )
        .unwrap();
        conn.execute(
            "INSERT INTO workspaces (id, name, root_path, created_at, is_active, description, active_task_id, runtime_policy)
             VALUES (1, 'main', 'C:/repo/main', 1.0, 1, 'root', NULL, 'standard'),
                    (2, 'ext', 'C:/repo/rust_ext', 2.0, 0, NULL, 'T-1', 'standard'),
                    (36, 'daemon', 'C:/repo', 3.0, 1, NULL, NULL, 'daemon')",
            [],
        )
        .unwrap();
        conn.execute("INSERT INTO tasks VALUES ('T-1', 'first', 'closed')", []).unwrap();
        conn.execute("INSERT INTO task_steps VALUES ('S-1', 'T-1', 0, 'done')", []).unwrap();
        conn.execute("INSERT INTO symbols VALUES (1, 'foo')", []).unwrap();
        conn.execute("INSERT INTO defect_patterns VALUES (1, 'null-deref')", []).unwrap();
        conn.execute("INSERT INTO token_savings_ledger VALUES (1, 100)", []).unwrap();
        conn.execute_batch(
            "CREATE TABLE authority_meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
             INSERT INTO authority_meta VALUES ('db_uuid', 'legacy-uuid-0001'), ('restore_epoch', '3');",
        )
        .unwrap();
        if with_schema_version {
            conn.execute_batch(
                "CREATE TABLE schema_version (version INTEGER PRIMARY KEY, applied_at REAL NOT NULL, description TEXT DEFAULT '');
                 INSERT INTO schema_version VALUES (7, 123.0, 'legacy v7');",
            )
            .unwrap();
        }
        conn.close().unwrap();
        path
    }

    /// 旧库文件 SHA-256（Req 4.1 只读性校验）。
    fn file_sha256(path: &Path) -> String {
        use sha2::{Digest, Sha256};
        let bytes = std::fs::read(path).unwrap();
        hex::encode(Sha256::digest(&bytes))
    }

    #[test]
    fn test_split_governance_happy_path() {
        let dir = TempDir::new().unwrap();
        let legacy = make_legacy(&dir, true);
        let legacy_hash = file_sha256(&legacy);
        let gov = dir.path().join("governance.db");
        let authority = AuthorityService::new(&gov);

        let outcome = split_governance(&legacy, &gov, &authority).expect("迁移应成功");

        // 统计：G 层复制，K/H/O 跳过
        let names: Vec<&str> = outcome
            .copied_tables
            .iter()
            .map(|t| t.table.as_str())
            .collect();
        for t in ["workspaces", "tasks", "task_steps", "authority_meta", "schema_version"] {
            assert!(names.contains(&t), "缺少 {t}");
        }
        let skipped: Vec<&str> = outcome
            .skipped_tables
            .iter()
            .map(|(t, _)| t.as_str())
            .collect();
        assert!(skipped.contains(&"symbols"), "K 层应跳过");
        assert!(skipped.contains(&"defect_patterns"), "H 层应跳过");
        assert!(skipped.contains(&"token_savings_ledger"), "O 层应跳过（Req 16.6）");

        // 新库内容核验
        let gov_conn = Connection::open(&gov).unwrap();
        // workspaces：同 id、旧七列不变（Req 16.3）
        let (name, root, policy): (String, String, String) = gov_conn
            .query_row("SELECT name, root_path, runtime_policy FROM workspaces WHERE id = 36", [], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })
            .unwrap();
        assert_eq!((name.as_str(), root.as_str(), policy.as_str()), ("daemon", "C:/repo", "daemon"));
        let ws_count: i64 = gov_conn
            .query_row("SELECT COUNT(*) FROM workspaces", [], |r| r.get(0))
            .unwrap();
        assert_eq!(ws_count, 3);
        // 追加列存在（12 列）
        let ws_cols: Vec<String> = {
            let mut stmt = gov_conn.prepare("PRAGMA table_info(workspaces)").unwrap();
            let rows = stmt.query_map([], |r| r.get::<_, String>(1)).unwrap();
            rows.collect::<Result<Vec<_>, _>>().unwrap()
        };
        for c in ["repo_id", "canonical_root", "kind", "status", "workspace_instance_id"] {
            assert!(ws_cols.iter().any(|x| x == c), "workspaces 缺追加列 {c}");
        }
        // K/H/O 不在新库（Req 16.6）
        for t in ["symbols", "defect_patterns", "token_savings_ledger"] {
            let exists: i64 = gov_conn
                .query_row(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name=?1",
                    params![t],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(exists, 0, "{t} 不应迁移进治理库");
        }
        // authority_meta：保留旧 db_uuid/restore_epoch（init 幂等不覆盖）
        let uuid: String = gov_conn
            .query_row("SELECT value FROM authority_meta WHERE key='db_uuid'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(uuid, "legacy-uuid-0001");
        assert_eq!(outcome.db_uuid, "legacy-uuid-0001");
        let epoch: String = gov_conn
            .query_row("SELECT value FROM authority_meta WHERE key='restore_epoch'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(epoch, "3");
        // schema_version：按旧形态平价复制
        assert!(outcome.legacy_schema_version_copied);
        assert!(!outcome.uniqueness_note_recorded);
        let sv: (i64, String) = gov_conn
            .query_row("SELECT version, description FROM schema_version", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .unwrap();
        assert_eq!(sv, (7, "legacy v7".to_string()));

        // 摘要平价（8.2 前置保证）：G 层表逐表相等（旧库以只读方式打开核对）
        let legacy_conn = Connection::open_with_flags(
            &legacy,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .unwrap();
        for t in ["tasks", "task_steps", "authority_meta", "schema_version"] {
            let a = crate::daemon::migration::digest::governance_table_digest(&legacy_conn, t).unwrap();
            let b = crate::daemon::migration::digest::governance_table_digest(&gov_conn, t).unwrap();
            assert_eq!(a.sha256, b.sha256, "表 {t} 摘要应相等");
            assert_eq!(a.row_count, b.row_count);
        }

        // 旧库字节未变（Req 4.1 只读）
        assert_eq!(file_sha256(&legacy), legacy_hash, "旧库文件不得被改写");
    }

    #[test]
    fn test_split_rejects_unclassified_and_cleans_up() {
        let dir = TempDir::new().unwrap();
        let legacy = make_legacy(&dir, false);
        // 塞一张未分类表
        {
            let conn = Connection::open(&legacy).unwrap();
            conn.execute_batch("CREATE TABLE mystery_table (id INTEGER); INSERT INTO mystery_table VALUES (1);").unwrap();
            conn.close().unwrap();
        }
        let gov = dir.path().join("governance.db");
        let authority = AuthorityService::new(&gov);
        let err = split_governance(&legacy, &gov, &authority).unwrap_err();
        assert_eq!(err.code, E_MIGRATION_UNCLASSIFIED_TABLE);
        assert!(err.message.contains("mystery_table"));
        // 部分生成的目标文件被清理
        assert!(!gov.exists(), "失败后不得留下部分生成的 governance.db");
    }

    #[test]
    fn test_split_refuses_existing_target() {
        let dir = TempDir::new().unwrap();
        let legacy = make_legacy(&dir, true);
        let gov = dir.path().join("governance.db");
        std::fs::write(&gov, b"not-a-db").unwrap();
        let authority = AuthorityService::new(&gov);
        let err = split_governance(&legacy, &gov, &authority).unwrap_err();
        assert_eq!(err.code, E_SPLIT_TARGET_EXISTS);
    }

    #[test]
    fn test_split_without_legacy_schema_version_and_authority_meta() {
        let dir = TempDir::new().unwrap();
        let legacy = make_legacy(&dir, false);
        {
            let conn = Connection::open(&legacy).unwrap();
            conn.execute_batch("DROP TABLE authority_meta;").unwrap();
            conn.close().unwrap();
        }
        let gov = dir.path().join("governance.db");
        let authority = AuthorityService::new(&gov);
        let outcome = split_governance(&legacy, &gov, &authority).expect("应成功");
        // 旧库无 schema_version：保留 7.1 形态并记录收窄说明（Req 16.8）
        assert!(!outcome.legacy_schema_version_copied);
        assert!(outcome.uniqueness_note_recorded);
        // init_authority_meta 写入全新 db_uuid（CSPRNG，非旧值）
        assert_ne!(outcome.db_uuid, "legacy-uuid-0001");
        assert!(!outcome.db_uuid.is_empty());
        let gov_conn = Connection::open(&gov).unwrap();
        let note: String = gov_conn
            .query_row("SELECT note FROM schema_version LIMIT 1", [], |r| r.get(0))
            .unwrap();
        assert!(note.contains("唯一性收窄"));
    }

    #[test]
    fn test_split_preserves_ids_and_fk_rows() {
        let dir = TempDir::new().unwrap();
        let legacy = make_legacy(&dir, true);
        let gov = dir.path().join("governance.db");
        let authority = AuthorityService::new(&gov);
        split_governance(&legacy, &gov, &authority).unwrap();
        let gov_conn = Connection::open(&gov).unwrap();
        // 外键行完整（CP-15 前置）：task_steps 的 task_id 引用保持
        let (step, task): (String, String) = gov_conn
            .query_row("SELECT step_id, task_id FROM task_steps", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .unwrap();
        assert_eq!((step.as_str(), task.as_str()), ("S-1", "T-1"));
        // foreign_key_check 无行
        let fk_count: i64 = {
            let mut stmt = gov_conn.prepare("PRAGMA foreign_key_check").unwrap();
            let rows = stmt.query_map([], |r| r.get::<_, String>(0)).unwrap();
            rows.count() as i64
        };
        assert_eq!(fk_count, 0);
    }
}
