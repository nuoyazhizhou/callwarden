//! `verify_governance_migration`：迁移校验（tasks.md 8.2 / design §8.2）
//!
//! 设计基线：`.kiro/specs/architecture-adr-convergence/design.md` §8.2。
//! Requirements 覆盖：16.2、16.3、16.4、16.5、16.7（含 §8.2 尾注的 workspaces
//! 例外与唯一性收窄记录）。
//!
//! 校验点（全部只读，Req 16.2）：
//!
//! 1. **G 层表摘要逐位相等**（除 `workspaces`）：`governance_table_digest` 逐表
//!    对照——迁移不得改写任何治理行；
//! 2. **`PRAGMA integrity_check` = ok**；
//! 3. **`PRAGMA foreign_key_check` 无新增违规**（2026-12-04 生产口径修订）：以旧库
//!    既有违规为基线，治理库只允许「继承」旧库孤儿，不得引入新增违规；继承数量
//!    随报告返回（`inherited_fk_violations`）供证据记录。干净测试库仍须为空；
//! 4. **新增表白名单**（Req 16.5）：新库相对旧库只允许新增
//!    repos / workspace_aliases / projects / project_members / authority_meta；
//! 5. **`workspaces` 例外校验**（Req 16.3 / §8.2 尾注）：旧表每一行在新表以相同
//!    `id` 存在，旧七列原样保留、值不变；`display_root` 初始值取自 `root_path`
//!    （合并计划应用后不得为空）；
//! 6. **K/H/O 层表不得出现在新库**（Req 16.7 / 16.6）。
//!
//! 校验失败（Req 16.4）：[`verify_governance_migration_checked`] 关闭连接并删除
//! 部分生成的 `governance.db` / `-wal` / `-shm`，返回结构化失败清单。
//!
//! 顺序契约：spec 阶段 2 为「复制（8.1）→ 执行 §8.3 workspace 合并 → 校验（8.2）」，
//! 本函数应在合并计划应用（canonical_root/kind/status/display_root 已填写、
//! workspace_aliases 已写入）之后调用。

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use rusqlite::{Connection, OpenFlags};

use super::split_governance::GOVERNANCE_IDENTITY_EXTRA_TABLES;
use super::table_classification::{classify, Layer};
use crate::daemon::governance_store::schema::{GOVERNANCE_ADDED_TABLES, WORKSPACES_LEGACY_COLUMNS};

// ============================================
// 报告
// ============================================

/// 校验失败种类（结构化，供 CLI/证据上报）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VerifyFailure {
    /// G 层表摘要不等（design §8.2 第 1 步）
    DigestMismatch {
        /// 表名
        table: String,
        /// 旧库摘要
        old_sha256: String,
        /// 新库摘要
        new_sha256: String,
    },
    /// `PRAGMA integrity_check` 非 ok
    IntegrityCheck {
        /// integrity_check 输出明细
        detail: String,
    },
    /// `PRAGMA foreign_key_check` 存在**新增**违规（相对旧库基线）
    ForeignKeyViolations {
        /// 新增违规分组 (table, 新增条数, referenced_table, fkid)
        rows: Vec<(String, u64, String, i64)>,
    },
    /// 新增表超出五张白名单（Req 16.5）
    IllegalNewTables {
        /// 非法新增表名
        tables: Vec<String>,
    },
    /// 新库出现 K/H/O 层表（Req 16.7）
    ForbiddenLayerTables {
        /// (表名, 层级)
        tables: Vec<(String, String)>,
    },
    /// 旧 workspaces 行在新库缺失
    MissingWorkspaceRow {
        /// 旧行 id
        id: i64,
    },
    /// 旧 workspaces 行的旧列值漂移（Req 16.3）
    WorkspaceColumnDrift {
        /// 行 id
        id: i64,
        /// 漂移的旧列名
        column: String,
        /// 旧值
        old_value: String,
        /// 新值
        new_value: String,
    },
    /// `display_root` 为空（§8.2 尾注：初始值取自 root_path，应用后不得为空）
    EmptyDisplayRoot {
        /// 行 id
        id: i64,
    },
}

/// 校验报告。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifyReport {
    /// 全部校验点通过
    pub passed: bool,
    /// 失败清单（passed=true 时为空）
    pub failures: Vec<VerifyFailure>,
    /// 摘要对照的 G 层表（除 workspaces）
    pub checked_tables: Vec<String>,
    /// workspaces 对照的旧行数
    pub workspace_rows_checked: u64,
    /// 从旧库继承的外键孤儿条数（不计入失败，仅供证据记录）
    pub inherited_fk_violations: u64,
}

impl VerifyReport {
    /// 稳定的人读摘要（供迁移证据与 CLI）。
    pub fn summary(&self) -> String {
        if self.passed {
            format!(
                "迁移校验通过：G 层摘要 {} 表逐位相等，workspaces {} 行对照一致，integrity/新增白名单通过，外键无新增违规（继承旧库孤儿 {} 条）",
                self.checked_tables.len(),
                self.workspace_rows_checked,
                self.inherited_fk_violations
            )
        } else {
            format!("迁移校验失败 {} 项：{}", self.failures.len(), {
                let mut out = String::new();
                for f in &self.failures {
                    match f {
                        VerifyFailure::DigestMismatch { table, .. } => {
                            out.push_str(&format!("[digest:{table}] "))
                        }
                        VerifyFailure::IntegrityCheck { .. } => out.push_str("[integrity] "),
                        VerifyFailure::ForeignKeyViolations { rows } => {
                            let added: u64 = rows.iter().map(|r| r.1).sum();
                            out.push_str(&format!("[fk新增:{added}条/{}组] ", rows.len()))
                        }
                        VerifyFailure::IllegalNewTables { tables } => {
                            out.push_str(&format!("[新增表:{:?}] ", tables))
                        }
                        VerifyFailure::ForbiddenLayerTables { tables } => {
                            out.push_str(&format!("[非法层级表:{:?}] ", tables))
                        }
                        VerifyFailure::MissingWorkspaceRow { id } => {
                            out.push_str(&format!("[ws缺失#{id}] "))
                        }
                        VerifyFailure::WorkspaceColumnDrift { id, column, .. } => {
                            out.push_str(&format!("[ws漂移#{id}.{column}] "))
                        }
                        VerifyFailure::EmptyDisplayRoot { id } => {
                            out.push_str(&format!("[display_root空#{id}] "))
                        }
                    }
                }
                out
            })
        }
    }
}

// ============================================
// 校验执行
// ============================================

/// 只读校验入口（Req 16.2）：两个连接都必须是只读连接。
///
/// 调用时机：复制（8.1）+ workspace 合并应用（8.4，经 7.4 确认门）之后。
pub fn verify_governance_migration(legacy: &Connection, gov: &Connection) -> VerifyReport {
    let mut failures = Vec::new();
    let mut checked_tables = Vec::new();
    let mut workspace_rows_checked = 0u64;
    let mut inherited_fk_violations = 0u64;

    // ---- G 层表清单（含治理身份特判，除 workspaces）----
    let legacy_tables = read_user_tables(legacy, "main");
    let mut g_tables: Vec<String> = Vec::new();
    for table in &legacy_tables {
        let is_g = matches!(classify(table), Some(Layer::G))
            || GOVERNANCE_IDENTITY_EXTRA_TABLES.contains(&table.as_str());
        if is_g && table != "workspaces" {
            g_tables.push(table.clone());
        }
    }
    g_tables.sort();

    // ---- 1. 摘要逐位相等（authority_meta 例外：init 幂等补齐键，见下方超集校验）----
    for table in &g_tables {
        if table == "authority_meta" {
            continue;
        }
        let old = super::digest::governance_table_digest(legacy, table);
        let new = super::digest::governance_table_digest(gov, table);
        match (old, new) {
            (Ok(a), Ok(b)) => {
                if a.sha256 != b.sha256 || a.row_count != b.row_count {
                    failures.push(VerifyFailure::DigestMismatch {
                        table: table.clone(),
                        old_sha256: a.sha256,
                        new_sha256: b.sha256,
                    });
                }
                checked_tables.push(table.clone());
            }
            // 新库缺表/读摘要失败按摘要不等处理
            (Ok(a), Err(err)) => failures.push(VerifyFailure::DigestMismatch {
                table: table.clone(),
                old_sha256: a.sha256,
                new_sha256: format!("<new 表不可读: {err}>"),
            }),
            (Err(err), _) => failures.push(VerifyFailure::DigestMismatch {
                table: table.clone(),
                old_sha256: format!("<old 表不可读: {err}>"),
                new_sha256: String::new(),
            }),
        }
    }

    // ---- 2. integrity_check ----
    let integrity: String = gov
        .query_row("PRAGMA integrity_check", [], |r| r.get(0))
        .unwrap_or_else(|err| format!("<integrity_check 失败: {err}>"));
    if integrity != "ok" {
        failures.push(VerifyFailure::IntegrityCheck { detail: integrity });
    }

    // ---- 3. foreign_key_check：只禁止「新增」违规（2026-12-04 生产口径修订）----
    //
    // 生产旧库自身长期存在治理账本孤儿（见 docs/design/db-fk-orphan-governance），
    // 而这些表属 G 层会被原样复制，治理库必然继承同一批孤儿。§8.2 的「必须为空」
    // 在干净测试库成立，但对带历史债的生产库会永久阻断拆分。
    // 修订口径：以旧库既有违规为基线，治理库不得引入**新增**违规；继承部分逐组
    // 计数返回（inherited_fk_violations），供证据记录，不清理、不掩盖。
    match (
        fk_violation_counts(legacy, "main"),
        fk_violation_counts(gov, "main"),
    ) {
        (Ok(base), Ok(current)) => {
            let mut new_rows: Vec<(String, u64, String, i64)> = Vec::new();
            for (key, n) in &current {
                let allowed = base.get(key).copied().unwrap_or(0);
                if *n > allowed {
                    new_rows.push((key.0.clone(), n - allowed, key.1.clone(), key.2));
                } else {
                    inherited_fk_violations += *n;
                }
            }
            if !new_rows.is_empty() {
                failures.push(VerifyFailure::ForeignKeyViolations { rows: new_rows });
            }
        }
        (Err(err), _) | (_, Err(err)) => failures.push(VerifyFailure::IntegrityCheck {
            detail: format!("foreign_key_check 无法执行: {err}"),
        }),
    }

    // ---- 4. 新增表白名单（Req 16.5）----
    // 白名单约束的对象是「design §4.1 未收录且不在五张新增表/治理身份特判内」的表；
    // 五张新增表（7.1）与 §4.1 已收录的 G 层表（如 schema_version，7.1 形态）属合法新增。
    let gov_tables = read_user_tables(gov, "main");
    let legacy_set: BTreeSet<String> = legacy_tables.iter().cloned().collect();
    let illegal: Vec<String> = gov_tables
        .iter()
        .filter(|t| {
            !legacy_set.contains(*t)
                && classify(t).is_none()
                && !GOVERNANCE_ADDED_TABLES.contains(&t.as_str())
                && !GOVERNANCE_IDENTITY_EXTRA_TABLES.contains(&t.as_str())
        })
        .cloned()
        .collect();
    if !illegal.is_empty() {
        failures.push(VerifyFailure::IllegalNewTables { tables: illegal });
    }

    // authority_meta 超集校验：旧行 (key,value) 原样存在（init 幂等补齐不覆盖），
    // db_uuid / restore_epoch 不被重置（§6.6）
    if legacy_tables.iter().any(|t| t == "authority_meta") {
        let mut stmt = match legacy.prepare("SELECT key, value FROM authority_meta ORDER BY key") {
            Ok(stmt) => stmt,
            Err(err) => {
                failures.push(VerifyFailure::IntegrityCheck {
                    detail: format!("旧库 authority_meta 不可读: {err}"),
                });
                return finish(
                    failures,
                    checked_tables,
                    workspace_rows_checked,
                    inherited_fk_violations,
                );
            }
        };
        let old_rows: Vec<(String, String)> = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .and_then(|rows| rows.collect::<Result<Vec<_>, _>>())
            .unwrap_or_default();
        drop(stmt);
        for (key, value) in old_rows {
            let new_value: Option<String> = gov
                .query_row(
                    "SELECT value FROM authority_meta WHERE key = ?1",
                    [&key],
                    |r| r.get(0),
                )
                .ok();
            match new_value {
                None => failures.push(VerifyFailure::WorkspaceColumnDrift {
                    id: 0,
                    column: format!("authority_meta.{key}"),
                    old_value: value,
                    new_value: "<缺失>".to_string(),
                }),
                Some(v) if v != value => failures.push(VerifyFailure::WorkspaceColumnDrift {
                    id: 0,
                    column: format!("authority_meta.{key}"),
                    old_value: value,
                    new_value: v,
                }),
                _ => {}
            }
        }
        if !checked_tables.contains(&"authority_meta".to_string()) {
            checked_tables.push("authority_meta".to_string());
        }
    }

    // ---- 6. K/H/O 层表不得出现在新库（Req 16.7）----
    let forbidden: Vec<(String, String)> = gov_tables
        .iter()
        .filter_map(|t| classify(t).map(|l| (t.clone(), l.to_string())))
        .filter(|(_, l)| l != "G")
        .collect();
    if !forbidden.is_empty() {
        failures.push(VerifyFailure::ForbiddenLayerTables { tables: forbidden });
    }

    // ---- 5. workspaces 例外校验（Req 16.3 / §8.2 尾注）----
    if legacy_tables.iter().any(|t| t == "workspaces") {
        let cols_sql = WORKSPACES_LEGACY_COLUMNS
            .iter()
            .map(|c| c.to_string())
            .collect::<Vec<_>>()
            .join(", ");
        // 逐行对照：同 id、旧七列值不变
        let mut stmt = match legacy.prepare(&format!(
            "SELECT id, {cols_sql} FROM workspaces ORDER BY id"
        )) {
            Ok(stmt) => stmt,
            Err(err) => {
                failures.push(VerifyFailure::IntegrityCheck {
                    detail: format!("旧库 workspaces 不可读: {err}"),
                });
                return finish(
                    failures,
                    checked_tables,
                    workspace_rows_checked,
                    inherited_fk_violations,
                );
            }
        };
        let legacy_rows: Vec<(i64, Vec<String>)> = stmt
            .query_map([], |r| {
                let id: i64 = r.get(0)?;
                let mut vals = Vec::with_capacity(WORKSPACES_LEGACY_COLUMNS.len());
                for i in 1..=WORKSPACES_LEGACY_COLUMNS.len() {
                    vals.push(render_value(&r.get_ref(i)?));
                }
                Ok((id, vals))
            })
            .and_then(|rows| rows.collect::<Result<Vec<_>, _>>())
            .unwrap_or_default();
        drop(stmt);
        workspace_rows_checked = legacy_rows.len() as u64;

        for (id, old_vals) in &legacy_rows {
            let new_row: Option<Vec<String>> = gov
                .query_row(
                    &format!("SELECT {cols_sql} FROM workspaces WHERE id = ?1"),
                    [id],
                    |r| {
                        let mut vals = Vec::with_capacity(WORKSPACES_LEGACY_COLUMNS.len());
                        for i in 0..WORKSPACES_LEGACY_COLUMNS.len() {
                            vals.push(render_value(&r.get_ref(i)?));
                        }
                        Ok(vals)
                    },
                )
                .ok();
            match new_row {
                None => failures.push(VerifyFailure::MissingWorkspaceRow { id: *id }),
                Some(new_vals) => {
                    for (col, (o, n)) in WORKSPACES_LEGACY_COLUMNS
                        .iter()
                        .zip(old_vals.iter().zip(new_vals.iter()))
                    {
                        if o != n {
                            failures.push(VerifyFailure::WorkspaceColumnDrift {
                                id: *id,
                                column: col.to_string(),
                                old_value: o.clone(),
                                new_value: n.clone(),
                            });
                        }
                    }
                    // display_root 初始值取自 root_path（应用后不得为空）
                    let display: Option<String> = gov
                        .query_row(
                            "SELECT display_root FROM workspaces WHERE id = ?1",
                            [id],
                            |r| r.get(0),
                        )
                        .ok();
                    if display.as_deref().map(str::is_empty).unwrap_or(true) {
                        failures.push(VerifyFailure::EmptyDisplayRoot { id: *id });
                    }
                }
            }
        }
    }

    finish(
        failures,
        checked_tables,
        workspace_rows_checked,
        inherited_fk_violations,
    )
}

/// 统计外键违规分组：`(子表, 父表, fkid) -> 违规条数`。
///
/// 用分组计数而非 rowid 集合比较，因为复制会重新分配 rowid（普通表），
/// 而「同一子表对同一父表的违规条数」在纯复制场景下保持不变——
/// 这正是「拆分不得引入新增违规」的可判定口径。
fn fk_violation_counts(
    conn: &Connection,
    schema: &str,
) -> Result<BTreeMap<(String, String, i64), u64>, rusqlite::Error> {
    // 语法：`PRAGMA <schema>.foreign_key_check`（schema 必须是标识符，不能作字符串参数）
    let mut stmt = conn.prepare(&format!("PRAGMA {schema}.foreign_key_check"))?;
    let mut counts: BTreeMap<(String, String, i64), u64> = BTreeMap::new();
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        let table: String = row.get(0)?;
        let parent: String = row.get(2)?;
        let fkid: i64 = row.get(3)?;
        *counts.entry((table, parent, fkid)).or_insert(0) += 1;
    }
    Ok(counts)
}

fn finish(
    failures: Vec<VerifyFailure>,
    checked_tables: Vec<String>,
    workspace_rows_checked: u64,
    inherited_fk_violations: u64,
) -> VerifyReport {
    let passed = failures.is_empty();
    VerifyReport {
        passed,
        failures,
        checked_tables,
        workspace_rows_checked,
        inherited_fk_violations,
    }
}

/// 只读打开两个库并校验；失败时关闭连接并删除部分生成的目标文件（Req 16.4）。
pub fn verify_governance_migration_checked(
    legacy_path: &Path,
    governance_path: &Path,
) -> Result<VerifyReport, super::split_governance::SplitError> {
    let ro = OpenFlags::SQLITE_OPEN_READ_ONLY
        | OpenFlags::SQLITE_OPEN_URI
        | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let report = {
        let legacy = Connection::open_with_flags(legacy_path, ro).map_err(|err| {
            super::split_governance::SplitError::new(
                super::split_governance::E_SPLIT_FAILED,
                format!("只读打开旧库失败: {err}"),
            )
        })?;
        let gov = Connection::open_with_flags(governance_path, ro).map_err(|err| {
            super::split_governance::SplitError::new(
                super::split_governance::E_SPLIT_FAILED,
                format!("只读打开治理库失败: {err}"),
            )
        })?;
        verify_governance_migration(&legacy, &gov)
    };
    if report.passed {
        Ok(report)
    } else {
        // Req 16.4：校验失败回滚并删除部分生成的文件
        let _ = std::fs::remove_file(governance_path);
        let _ = std::fs::remove_file(governance_path.with_extension("db-wal"));
        let _ = std::fs::remove_file(governance_path.with_extension("db-shm"));
        Err(super::split_governance::SplitError::new(
            super::split_governance::E_SPLIT_FAILED,
            report.summary(),
        ))
    }
}

// ============================================
// 辅助
// ============================================

fn read_user_tables(conn: &Connection, schema: &str) -> Vec<String> {
    let mut stmt = match conn.prepare(&format!(
        "SELECT name FROM {schema}.sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%' ORDER BY name"
    )) {
        Ok(stmt) => stmt,
        Err(_) => return Vec::new(),
    };
    stmt.query_map([], |r| r.get::<_, String>(0))
        .map(|rows| rows.flatten().collect())
        .unwrap_or_default()
}

/// 渲染 Value 为可比字符串（NULL → "∅"，避免整数/文本混排歧义时丢失类型标记）。
fn render_value(value: &rusqlite::types::ValueRef<'_>) -> String {
    use rusqlite::types::ValueRef as V;
    match value {
        V::Null => "∅".to_string(),
        V::Integer(i) => format!("i:{i}"),
        V::Real(f) => format!("r:{f}"),
        V::Text(t) => format!("t:{}", String::from_utf8_lossy(t)),
        V::Blob(b) => format!("b:{}", b.len()),
    }
}

// ============================================
// 测试
// ============================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::daemon::authority_service::AuthorityService;
    use crate::daemon::migration::split_governance::split_governance;
    use tempfile::TempDir;

    /// 与 split_governance 测试同构的旧库。
    fn make_legacy(dir: &TempDir) -> std::path::PathBuf {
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
             CREATE TABLE token_savings_ledger (id INTEGER PRIMARY KEY, tokens INTEGER);
             CREATE TABLE authority_meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
             INSERT INTO authority_meta VALUES ('db_uuid', 'legacy-uuid-0001');",
        )
        .unwrap();
        conn.execute(
            "INSERT INTO workspaces (id, name, root_path, created_at) VALUES (1, 'main', 'C:/repo/main', 1.0)",
            [],
        )
        .unwrap();
        conn.execute("INSERT INTO tasks VALUES ('T-1', 'first', 'closed')", [])
            .unwrap();
        conn.execute(
            "INSERT INTO task_steps VALUES ('S-1', 'T-1', 0, 'done')",
            [],
        )
        .unwrap();
        conn.execute("INSERT INTO symbols VALUES (1, 'foo')", [])
            .unwrap();
        conn.close().unwrap();
        path
    }

    /// 模拟合并计划应用后的 workspaces 行态（canonical/display/kind/status）。
    fn apply_minimal_merge(gov_path: &Path) {
        let conn = Connection::open(gov_path).unwrap();
        conn.execute_batch(
            "UPDATE workspaces SET canonical_root = root_path, display_root = root_path,
                 kind = 'checkout', status = 'active';
             DROP INDEX IF EXISTS idx_workspaces_active_root_scope;
             CREATE UNIQUE INDEX idx_workspaces_active_root_scope
                 ON workspaces (canonical_root, scope_prefix) WHERE status = 'active';",
        )
        .unwrap();
        conn.close().unwrap();
    }

    /// 只读打开。
    fn open_ro(path: &Path) -> Connection {
        Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI,
        )
        .unwrap()
    }

    #[test]
    fn test_verify_passes_after_split_and_merge() {
        let dir = TempDir::new().unwrap();
        let legacy = make_legacy(&dir);
        let gov = dir.path().join("governance.db");
        let authority = AuthorityService::new(&gov);
        split_governance(&legacy, &gov, &authority).unwrap();
        apply_minimal_merge(&gov);

        let report = {
            let l = open_ro(&legacy);
            let g = open_ro(&gov);
            verify_governance_migration(&l, &g)
        };
        assert!(report.passed, "应为空失败集：{:?}", report.failures);
        assert!(report.checked_tables.contains(&"tasks".to_string()));
        assert!(report
            .checked_tables
            .contains(&"authority_meta".to_string()));
        assert!(!report.checked_tables.contains(&"workspaces".to_string()));
        assert_eq!(report.workspace_rows_checked, 1);
        assert!(report.summary().starts_with("迁移校验通过"));
    }

    #[test]
    fn test_verify_fails_on_digest_mismatch() {
        let dir = TempDir::new().unwrap();
        let legacy = make_legacy(&dir);
        let gov = dir.path().join("governance.db");
        let authority = AuthorityService::new(&gov);
        split_governance(&legacy, &gov, &authority).unwrap();
        apply_minimal_merge(&gov);
        // 篡改新库治理行（迁移不得改写任何治理行）
        {
            let conn = Connection::open(&gov).unwrap();
            conn.execute("UPDATE tasks SET title = 'tampered' WHERE id = 'T-1'", [])
                .unwrap();
            conn.close().unwrap();
        }
        let report = {
            let l = open_ro(&legacy);
            let g = open_ro(&gov);
            verify_governance_migration(&l, &g)
        };
        assert!(!report.passed);
        assert!(report.failures.iter().any(|f| matches!(
            f,
            VerifyFailure::DigestMismatch { table, .. } if table == "tasks"
        )));
    }

    #[test]
    fn test_verify_fails_on_illegal_new_table_and_forbidden_layers() {
        let dir = TempDir::new().unwrap();
        let legacy = make_legacy(&dir);
        let gov = dir.path().join("governance.db");
        let authority = AuthorityService::new(&gov);
        split_governance(&legacy, &gov, &authority).unwrap();
        apply_minimal_merge(&gov);
        // 塞非法新增表 + 一张 O 层表（Req 16.5 / 16.7）
        {
            let conn = Connection::open(&gov).unwrap();
            conn.execute_batch(
                "CREATE TABLE sneaky_extra (id INTEGER);
                 CREATE TABLE token_savings_ledger_copy (id INTEGER);",
            )
            .unwrap();
            conn.close().unwrap();
        }
        let report = {
            let l = open_ro(&legacy);
            let g = open_ro(&gov);
            verify_governance_migration(&l, &g)
        };
        assert!(!report.passed);
        assert!(report
            .failures
            .iter()
            .any(|f| matches!(f, VerifyFailure::IllegalNewTables { tables } if tables.contains(&"sneaky_extra".to_string()))));
    }

    /// 生产口径（2026-12-04）：旧库既有的外键孤儿被治理库继承时**不阻断**，
    /// 但必须计入 inherited_fk_violations 供证据记录。
    #[test]
    fn test_verify_passes_on_inherited_foreign_key_orphans() {
        let dir = TempDir::new().unwrap();
        let legacy = make_legacy(&dir);
        // 旧库自带孤儿：task_steps 指向不存在的 task
        {
            let conn = Connection::open(&legacy).unwrap();
            conn.execute_batch("PRAGMA foreign_keys = OFF; INSERT INTO task_steps (step_id, task_id, seq) VALUES ('S-ORPHAN', 'T-MISSING', 1);")
                .unwrap();
        }
        let gov = dir.path().join("governance.db");
        let authority = AuthorityService::new(&gov);
        split_governance(&legacy, &gov, &authority).unwrap();
        apply_minimal_merge(&gov);

        let report = {
            let l = open_ro(&legacy);
            let g = open_ro(&gov);
            verify_governance_migration(&l, &g)
        };
        assert!(report.passed, "继承孤儿不得阻断：{:?}", report.failures);
        assert_eq!(
            report.inherited_fk_violations, 1,
            "应记录 1 条继承孤儿"
        );
        assert!(report.summary().contains("继承旧库孤儿 1 条"));
    }

    #[test]
    fn test_verify_fails_on_foreign_key_violation() {
        let dir = TempDir::new().unwrap();
        let legacy = make_legacy(&dir);
        let gov = dir.path().join("governance.db");
        let authority = AuthorityService::new(&gov);
        split_governance(&legacy, &gov, &authority).unwrap();
        apply_minimal_merge(&gov);
        // 悬空外键（tombstone 行补齐后应为空的反例）
        {
            let conn = Connection::open(&gov).unwrap();
            conn.execute_batch("PRAGMA foreign_keys = OFF; INSERT INTO task_steps (step_id, task_id, seq) VALUES ('S-9', 'T-MISSING', 9);")
                .unwrap();
            conn.close().unwrap();
        }
        let report = {
            let l = open_ro(&legacy);
            let g = open_ro(&gov);
            verify_governance_migration(&l, &g)
        };
        assert!(!report.passed);
        assert!(report.failures.iter().any(
            |f| matches!(f, VerifyFailure::ForeignKeyViolations { rows } if !rows.is_empty())
        ));
    }

    #[test]
    fn test_verify_fails_on_workspace_drift_and_missing_display_root() {
        let dir = TempDir::new().unwrap();
        let legacy = make_legacy(&dir);
        let gov = dir.path().join("governance.db");
        let authority = AuthorityService::new(&gov);
        split_governance(&legacy, &gov, &authority).unwrap();
        // 漂移旧列 + 不设置 display_root（模拟应用不完整）
        {
            let conn = Connection::open(&gov).unwrap();
            conn.execute(
                "UPDATE workspaces SET root_path = 'C:/drifted' WHERE id = 1",
                [],
            )
            .unwrap();
            conn.close().unwrap();
        }
        let report = {
            let l = open_ro(&legacy);
            let g = open_ro(&gov);
            verify_governance_migration(&l, &g)
        };
        assert!(!report.passed);
        assert!(report.failures.iter().any(|f| matches!(
            f,
            VerifyFailure::WorkspaceColumnDrift { id: 1, column, .. } if column == "root_path"
        )));
        assert!(report
            .failures
            .iter()
            .any(|f| matches!(f, VerifyFailure::EmptyDisplayRoot { id: 1 })));
        // 缺失行
        {
            let conn = Connection::open(&gov).unwrap();
            conn.execute("DELETE FROM workspaces WHERE id = 1", [])
                .unwrap();
            conn.close().unwrap();
        }
        let report2 = {
            let l = open_ro(&legacy);
            let g = open_ro(&gov);
            verify_governance_migration(&l, &g)
        };
        assert!(report2
            .failures
            .iter()
            .any(|f| matches!(f, VerifyFailure::MissingWorkspaceRow { id: 1 })));
    }

    #[test]
    fn test_verify_checked_deletes_partial_files_on_failure() {
        let dir = TempDir::new().unwrap();
        let legacy = make_legacy(&dir);
        let gov = dir.path().join("governance.db");
        let authority = AuthorityService::new(&gov);
        split_governance(&legacy, &gov, &authority).unwrap();
        // 篡改 → 校验失败 → 部分生成文件被删除（Req 16.4）
        {
            let conn = Connection::open(&gov).unwrap();
            conn.execute("UPDATE tasks SET title = 'bad'", []).unwrap();
            conn.close().unwrap();
        }
        let err = verify_governance_migration_checked(&legacy, &gov).unwrap_err();
        assert!(err.message.contains("迁移校验失败"));
        assert!(!gov.exists(), "失败后应删除部分生成的 governance.db");
    }

    #[test]
    fn test_verify_is_readonly_on_both_dbs() {
        fn sha256_of(path: &Path) -> String {
            use sha2::{Digest, Sha256};
            hex::encode(Sha256::digest(std::fs::read(path).unwrap()))
        }
        let dir = TempDir::new().unwrap();
        let legacy = make_legacy(&dir);
        let gov = dir.path().join("governance.db");
        let authority = AuthorityService::new(&gov);
        split_governance(&legacy, &gov, &authority).unwrap();
        apply_minimal_merge(&gov);
        let legacy_hash = sha256_of(&legacy);
        {
            let l = open_ro(&legacy);
            let g = open_ro(&gov);
            verify_governance_migration(&l, &g);
        }
        let legacy_hash2 = sha256_of(&legacy);
        assert_eq!(legacy_hash, legacy_hash2, "校验不得改写旧库（Req 16.2）");
    }
}
