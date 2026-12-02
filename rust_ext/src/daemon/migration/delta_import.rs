//! 治理增量导回（tasks.md 10.2 / design §8.6.1）
//!
//! 设计基线：`.kiro/specs/architecture-adr-convergence/design.md` §8.6.1
//! 的 `import_governance_delta` 伪代码；Requirements 18.5-18.9、18.11。
//!
//! ```pascal
//! PROCEDURE import_governance_delta(old: WriteConn, delta: Delta, cur: ReadOnlyConn) -> Report
//!   PRECONDITION: old 的文件哈希与阶段 0 备份一致（窗口内旧库未被写入，因此不存在主键冲突）
//!   SEQUENCE
//!     BEGIN IMMEDIATE ON old
//!     FOR each t IN topological_order_by_foreign_keys(delta.tables) DO
//!       apply deleted, then updated, then inserted rows of delta[t] TO old.t   // 保留原主键值
//!     END FOR
//!     同步 old 中受影响表的 sqlite_sequence 到 cur 中的值
//!     FOR each t IN delta.tables WHERE t ≠ 'workspaces' DO
//!       IF governance_table_digest(old, t) ≠ governance_table_digest(cur, t) THEN
//!         ROLLBACK; RETURN report.fail(t)
//!       END IF
//!     END FOR
//!     report.check(workspaces：窗口内新增的非 tombstone 行按旧列投影写入后，与 cur 的同列投影一致)
//!     report.check(PRAGMA foreign_key_check ON old 返回空)
//!     COMMIT
//!     RETURN report
//!   END SEQUENCE
//! ```
//!
//! ## 语义要点
//!
//! - **前置（Req 18.5）**：旧库文件 SHA-256 必须等于阶段 0 备份哈希（窗口内旧库
//!   未被写入的证明），否则 fail-closed；随后复制旧库为导入前备份（目标已存在
//!   则拒绝）。
//! - **单事务（Req 18.6）**：整个导回在一个 `BEGIN IMMEDIATE` 事务内完成；按
//!   外键拓扑顺序（旧库 `foreign_key_list`，被引用表先处理，环即
//!   `E_DELTA_IMPORT_FK_CYCLE`）逐表应用删除 → 更新 → 插入；行值来自增量，
//!   原主键值随 INSERT 显式保留。WHERE 一律 `IS ?`（NULL 安全）。FK 强制
//!   显式关闭（SQLite 默认 OFF；最终一致性由 `foreign_key_check` 把关）。
//! - **sqlite_sequence 同步**：cur 中有记录的受影响表，把旧库
//!   `sqlite_sequence` 同步到 cur 的值（UPDATE，缺失且旧表声明 AUTOINCREMENT
//!   时补插；cur 无记录的表跳过）。
//! - **校验（Req 18.7）**：除 `workspaces` 外每表
//!   `governance_table_digest(old, t) == governance_table_digest(cur, t)`；
//!   `workspaces` 按「id + 七旧列」（[`WORKSPACES_LEGACY_COLUMNS`]）投影多重集
//!   比较，cur 侧排除 `kind='tombstone'` 行（旧模型无 tombstone 概念，迁移产生
//!   的 tombstone 在 B2 中已存在、不进增量；窗口内新增 tombstone 行不写入旧库）；
//!   `PRAGMA foreign_key_check` 必须为空。
//! - **失败语义（Req 18.8）**：任一校验失败 → 整体 ROLLBACK、
//!   `report.passed = false` 并携带逐表差异（不报告部分成功）；配置切换由调用方
//!   负责，本模块从不写配置。应用层 SQL 错误 → 回滚并返回
//!   `Err(DeltaImportError)`。
//! - **排除表（Req 18.9）**：`repos` / `workspace_aliases` / `projects` /
//!   `project_members` / `authority_meta` 不导回（增量混入即拒绝）；报告列出
//!   它们在当前 `governance.db` 的行数（内容随 governance.db 文件存档）。
//! - **证据（Req 18.11）**：报告逐表记录增删改行数与导回后/当前摘要。
//!
//! `workspaces` 行值投影：增量行是治理库全形态（七旧列 + §5.1 追加列），写入
//! 旧库时只投影 `id` + 七旧列；旧库 `workspaces` 列集合必须恰为 `id + 七旧列`，
//! 否则 `E_DELTA_IMPORT_SCHEMA_MISMATCH`。

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use rusqlite::types::Value;
use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};

use super::baseline_backup::sha256_of_file;
use super::cli::E_DAEMON_RUNNING;
use super::delta_export::TableDelta;
use super::delta_export::{DeltaExportReport, DeltaUpdate, DeltaValue};
use super::digest::governance_table_digest;
use super::digest::TableDigest;
use crate::daemon::governance_store::schema::WORKSPACES_LEGACY_COLUMNS;

// ============================================
// 错误
// ============================================

/// 必需文件缺失（旧库 / 阶段 0 备份 / 治理库）。
pub const E_DELTA_IMPORT_DB_MISSING: &str = "E_DELTA_IMPORT_DB_MISSING";
/// 旧库文件哈希与阶段 0 备份不一致（Req 18.5）。
pub const E_DELTA_IMPORT_STAGE0_HASH_MISMATCH: &str = "E_DELTA_IMPORT_STAGE0_HASH_MISMATCH";
/// 导入前备份目标已存在（拒绝覆盖）。
pub const E_DELTA_IMPORT_BACKUP_TARGET_EXISTS: &str = "E_DELTA_IMPORT_BACKUP_TARGET_EXISTS";
/// 旧库 schema 与增量列集合不一致（schema 漂移，fail-closed）。
pub const E_DELTA_IMPORT_SCHEMA_MISMATCH: &str = "E_DELTA_IMPORT_SCHEMA_MISMATCH";
/// 增量中包含排除表（防御：导回绝不触碰身份表）。
pub const E_DELTA_IMPORT_EXCLUDED_TABLE: &str = "E_DELTA_IMPORT_EXCLUDED_TABLE";
/// 旧库缺增量目标表。
pub const E_DELTA_IMPORT_TABLE_MISSING: &str = "E_DELTA_IMPORT_TABLE_MISSING";
/// 外键依赖环。
pub const E_DELTA_IMPORT_FK_CYCLE: &str = "E_DELTA_IMPORT_FK_CYCLE";
/// 多重集模式出现 updated（不可能，防御）。
pub const E_DELTA_IMPORT_UNEXPECTED_UPDATE: &str = "E_DELTA_IMPORT_UNEXPECTED_UPDATE";
/// BLOB hex 解码失败。
pub const E_DELTA_IMPORT_BAD_BLOB: &str = "E_DELTA_IMPORT_BAD_BLOB";
/// 应用阶段 SQL 失败（已回滚）。
pub const E_DELTA_IMPORT_APPLY_FAILED: &str = "E_DELTA_IMPORT_APPLY_FAILED";
/// 多重集表为 WITHOUT ROWID（无 rowid 无法逐份限删，fail-closed）。
pub const E_DELTA_IMPORT_WITHOUT_ROWID: &str = "E_DELTA_IMPORT_WITHOUT_ROWID";

/// 增量导回错误（应用/前置阶段失败；校验失败不产生本错误，而是
/// `DeltaImportReport.passed = false`，以便携带逐表差异）。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{code}: {message}")]
pub struct DeltaImportError {
    /// 稳定错误码
    pub code: String,
    /// 人读信息
    pub message: String,
}

impl DeltaImportError {
    fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.to_string(),
            message: message.into(),
        }
    }
}

// ============================================
// 报告
// ============================================

/// 单表导回结果（Req 18.11：逐表行数与摘要）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DeltaImportTableReport {
    /// 表名
    pub table: String,
    /// 应用的插入行数
    pub inserted: usize,
    /// 应用的更新行数
    pub updated: usize,
    /// 应用的删除行数
    pub deleted: usize,
    /// 导回后旧库摘要（事务内读取；workspaces 为 None：按投影比较）
    pub old_digest: Option<TableDigest>,
    /// 当前治理库摘要（实时重算）
    pub cur_digest: Option<TableDigest>,
    /// 摘要是否一致（workspaces 为 None）
    pub digest_match: Option<bool>,
}

/// `workspaces` 投影校验结果（Req 18.7 的 workspaces 专项）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspacesCheck {
    /// 投影多重集是否一致（None = 增量不含 workspaces，未执行）
    pub matched: Option<bool>,
    /// cur 侧投影行数（排除 tombstone 后）
    pub cur_projected_rows: u64,
    /// 旧库投影行数
    pub old_projected_rows: u64,
    /// 窗口内新增 tombstone 行跳过数（应用阶段累计）
    pub tombstone_skipped: usize,
}

/// 增量导回报告。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DeltaImportReport {
    /// 旧库哈希是否等于阶段 0 备份（Req 18.5）
    pub stage0_hash_match: bool,
    /// 导入前备份路径（Req 18.5）
    pub pre_import_backup_path: PathBuf,
    /// 导入前备份 SHA-256（等于导入前旧库哈希）
    pub pre_import_backup_sha256: String,
    /// 事务是否已提交（false = 已回滚）
    pub applied: bool,
    /// 逐表结果（Req 18.11）
    pub tables: Vec<DeltaImportTableReport>,
    /// workspaces 投影校验
    pub workspaces_check: WorkspacesCheck,
    /// `PRAGMA foreign_key_check` 是否为空（Req 18.7）
    pub foreign_key_check_empty: bool,
    /// 违反外键的行数（为空时为 0）
    pub foreign_key_check_violations: usize,
    /// 排除表在当前治理库的行数（Req 18.9，内容随 governance.db 存档）
    pub excluded_table_counts: Vec<(String, u64)>,
    /// sqlite_sequence 同步记录（表名 → 同步后的 seq）
    pub sqlite_sequence_synced: Vec<(String, i64)>,
    /// 整体判定（Req 18.9：任一失败即整体失败，不报告部分成功）
    pub passed: bool,
    /// 失败原因（passed = false 时非空）
    pub failure_reason: Option<String>,
}

impl DeltaImportReport {
    /// 人读汇总（回滚证据用）
    pub fn summary(&self) -> String {
        if self.passed {
            format!(
                "导回通过：{} 表应用（插 {} / 改 {} / 删 {}），workspaces 投影一致，foreign_key_check 空，排除表行数 {:?}",
                self.tables.len(),
                self.tables.iter().map(|t| t.inserted).sum::<usize>(),
                self.tables.iter().map(|t| t.updated).sum::<usize>(),
                self.tables.iter().map(|t| t.deleted).sum::<usize>(),
                self.excluded_table_counts
            )
        } else {
            format!(
                "导回失败（已回滚）：{}",
                self.failure_reason.as_deref().unwrap_or("未知原因")
            )
        }
    }
}

// ============================================
// 入口
// ============================================

/// 导回治理增量（Req 18.5-18.9、18.11）。
///
/// # 前提
/// - daemon 已停机（`daemon_probe` 失败即拒绝）；
/// - `legacy_path` 为旧单库，`stage0_backup_path` 为阶段 0 备份；
/// - `pre_import_backup_path` 不存在（导入前备份目标，拒绝覆盖）；
/// - `delta` 来自 [`super::delta_export::export_governance_delta`]，其基线
///   （B2）与旧库内容一致（由阶段 0 哈希检查保证）。
///
/// 校验失败返回 `Ok(report)`（`passed = false`，已回滚）；前置/应用失败返回
/// `Err`（应用失败已回滚）。
pub fn import_governance_delta(
    legacy_path: &Path,
    stage0_backup_path: &Path,
    pre_import_backup_path: &Path,
    cur_path: &Path,
    delta: &DeltaExportReport,
    daemon_probe: &dyn Fn() -> Result<(), String>,
) -> Result<DeltaImportReport, DeltaImportError> {
    // 1. daemon 停机门禁（回滚流程前提，Req 18.3 同族）
    daemon_probe().map_err(|m| DeltaImportError::new(E_DAEMON_RUNNING, m))?;

    // 2. 文件存在性
    for (label, path) in [
        ("旧库", legacy_path),
        ("阶段 0 备份", stage0_backup_path),
        ("治理库", cur_path),
    ] {
        if !path.exists() {
            return Err(DeltaImportError::new(
                E_DELTA_IMPORT_DB_MISSING,
                format!("{label}不存在: {}", path.display()),
            ));
        }
    }

    // 3. 阶段 0 哈希核验（Req 18.5：窗口内旧库未被写入的证明）
    let legacy_hash = sha256_of_file(legacy_path)
        .map_err(|err| DeltaImportError::new(E_DELTA_IMPORT_DB_MISSING, format!("{err}")))?;
    let stage0_hash = sha256_of_file(stage0_backup_path)
        .map_err(|err| DeltaImportError::new(E_DELTA_IMPORT_DB_MISSING, format!("{err}")))?;
    if legacy_hash != stage0_hash {
        return Err(DeltaImportError::new(
            E_DELTA_IMPORT_STAGE0_HASH_MISMATCH,
            format!(
                "旧库哈希 {legacy_hash} 与阶段 0 备份 {stage0_hash} 不一致，窗口内旧库可能已被写入，禁止导回"
            ),
        ));
    }

    // 4. 导入前备份（Req 18.5；拒绝覆盖）
    if pre_import_backup_path.exists() {
        return Err(DeltaImportError::new(
            E_DELTA_IMPORT_BACKUP_TARGET_EXISTS,
            format!(
                "导入前备份已存在，拒绝覆盖: {}",
                pre_import_backup_path.display()
            ),
        ));
    }
    std::fs::copy(legacy_path, pre_import_backup_path).map_err(|err| {
        DeltaImportError::new(
            E_DELTA_IMPORT_DB_MISSING,
            format!("复制导入前备份失败: {err}"),
        )
    })?;
    let pre_import_backup_sha256 = sha256_of_file(pre_import_backup_path)
        .map_err(|err| DeltaImportError::new(E_DELTA_IMPORT_APPLY_FAILED, format!("{err}")))?;

    // 5. 打开连接：旧库 rw（导入），治理库 ro（digest/排除表行数）
    let old = Connection::open(legacy_path)
        .map_err(|err| DeltaImportError::new(E_DELTA_IMPORT_DB_MISSING, format!("{err}")))?;
    let ro = OpenFlags::SQLITE_OPEN_READ_ONLY
        | OpenFlags::SQLITE_OPEN_URI
        | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let cur = Connection::open_with_flags(cur_path, ro).map_err(|err| {
        DeltaImportError::new(
            E_DELTA_IMPORT_DB_MISSING,
            format!("只读打开治理库失败: {err}"),
        )
    })?;

    // 6. 防御：增量不得包含排除表
    for table in &delta.tables {
        if super::delta_export::DELTA_EXCLUDED_TABLES.contains(&table.table.as_str()) {
            return Err(DeltaImportError::new(
                E_DELTA_IMPORT_EXCLUDED_TABLE,
                format!("增量包含排除表 {}，导回绝不触碰身份表", table.table),
            ));
        }
    }

    // 7. schema 核验（旧库形态）
    for table in &delta.tables {
        verify_legacy_schema(&old, table)?;
    }

    // 8. 排除表行数（Req 18.9；只读 cur）
    let excluded_table_counts = excluded_counts(&cur)?;

    // 9. 外键拓扑顺序（被引用表先处理）
    let order = topological_order(&old, &delta.tables)?;

    // 10. 单事务应用 + 校验（Req 18.6-18.8）
    run_import(
        &old,
        &cur,
        delta,
        &order,
        &DeltaImportContext {
            pre_import_backup_path: pre_import_backup_path.to_path_buf(),
            pre_import_backup_sha256,
            excluded_table_counts,
        },
    )
}

/// 导入上下文（已核验的前置信息）。
struct DeltaImportContext {
    pre_import_backup_path: PathBuf,
    pre_import_backup_sha256: String,
    excluded_table_counts: Vec<(String, u64)>,
}

/// 事务主体：应用 + 校验 + 提交/回滚。
fn run_import(
    old: &Connection,
    cur: &Connection,
    delta: &DeltaExportReport,
    order: &[String],
    ctx: &DeltaImportContext,
) -> Result<DeltaImportReport, DeltaImportError> {
    // FK 强制关闭（SQLite 默认即 OFF，显式声明以确定性；事务外设置才生效）
    old.execute_batch("PRAGMA foreign_keys = OFF;")
        .map_err(|err| DeltaImportError::new(E_DELTA_IMPORT_APPLY_FAILED, format!("{err}")))?;
    old.execute_batch("BEGIN IMMEDIATE;")
        .map_err(|err| DeltaImportError::new(E_DELTA_IMPORT_APPLY_FAILED, format!("{err}")))?;

    match apply_and_verify(old, cur, delta, order, ctx) {
        Ok(report) if report.passed => {
            old.execute_batch("COMMIT;").map_err(|err| {
                DeltaImportError::new(E_DELTA_IMPORT_APPLY_FAILED, format!("COMMIT 失败: {err}"))
            })?;
            Ok(report)
        }
        Ok(mut report) => {
            // 校验失败：整体回滚（Req 18.8），携带逐表差异，不报告部分成功
            let _ = old.execute_batch("ROLLBACK;");
            report.applied = false;
            Ok(report)
        }
        Err(err) => {
            let _ = old.execute_batch("ROLLBACK;");
            Err(err)
        }
    }
}

/// 应用全部表并执行校验（事务内调用）。
fn apply_and_verify(
    old: &Connection,
    cur: &Connection,
    delta: &DeltaExportReport,
    order: &[String],
    ctx: &DeltaImportContext,
) -> Result<DeltaImportReport, DeltaImportError> {
    let by_name: HashMap<&str, &TableDelta> =
        delta.tables.iter().map(|t| (t.table.as_str(), t)).collect();

    let mut tombstone_skipped_total = 0usize;
    let mut table_reports: Vec<DeltaImportTableReport> = Vec::new();

    // 10.1 按拓扑顺序逐表应用：删除 → 更新 → 插入（Req 18.6）
    for name in order {
        let table = by_name.get(name.as_str()).ok_or_else(|| {
            DeltaImportError::new(E_DELTA_IMPORT_APPLY_FAILED, format!("表 {name} 不在增量中"))
        })?;
        let (inserted, updated, deleted, skipped) = apply_table(old, table)?;
        tombstone_skipped_total += skipped;
        table_reports.push(DeltaImportTableReport {
            table: table.table.clone(),
            inserted,
            updated,
            deleted,
            old_digest: None,
            cur_digest: None,
            digest_match: None,
        });
    }

    // 10.2 sqlite_sequence 同步（design §8.6.1：受影响表同步到 cur 的值）
    let sqlite_sequence_synced = sync_sqlite_sequence(old, cur, order)?;

    // 10.3 摘要校验（除 workspaces 外逐表；Req 18.7）
    let mut mismatched: Vec<String> = Vec::new();
    for report in &mut table_reports {
        if report.table == "workspaces" {
            continue;
        }
        let old_digest = governance_table_digest(old, &report.table).map_err(|err| {
            DeltaImportError::new(
                E_DELTA_IMPORT_APPLY_FAILED,
                format!("表 {}: {err}", report.table),
            )
        })?;
        let cur_digest = governance_table_digest(cur, &report.table).map_err(|err| {
            DeltaImportError::new(
                E_DELTA_IMPORT_APPLY_FAILED,
                format!("表 {}: {err}", report.table),
            )
        })?;
        let matched = old_digest.sha256 == cur_digest.sha256;
        if !matched {
            mismatched.push(format!(
                "表 {} 摘要不一致: old={} vs cur={}",
                report.table, old_digest.sha256, cur_digest.sha256
            ));
        }
        report.old_digest = Some(old_digest);
        report.cur_digest = Some(cur_digest);
        report.digest_match = Some(matched);
    }

    // 10.4 workspaces 投影校验（id + 七旧列多重集；cur 侧排除 tombstone）
    let workspaces_check =
        check_workspaces_projection(old, cur, &by_name, tombstone_skipped_total)?;
    if let Some(false) = workspaces_check.matched {
        mismatched.push(format!(
            "workspaces 七旧列投影不一致: old {} 行 vs cur {} 行（跳过 tombstone {}）",
            workspaces_check.old_projected_rows,
            workspaces_check.cur_projected_rows,
            workspaces_check.tombstone_skipped
        ));
    }

    // 10.5 foreign_key_check（Req 18.7）
    let fk_violations = count_foreign_key_violations(old)?;

    // 10.6 整体判定（Req 18.9：任一失败即整体失败）
    let passed = mismatched.is_empty() && fk_violations == 0;
    let failure_reason = if passed {
        None
    } else {
        Some(format!(
            "{}；foreign_key_check 违规 {} 行",
            mismatched.join("；"),
            fk_violations
        ))
    };

    Ok(DeltaImportReport {
        applied: passed,
        tables: table_reports,
        workspaces_check,
        foreign_key_check_empty: fk_violations == 0,
        foreign_key_check_violations: fk_violations,
        sqlite_sequence_synced,
        passed,
        failure_reason,
        stage0_hash_match: true,
        pre_import_backup_path: ctx.pre_import_backup_path.clone(),
        pre_import_backup_sha256: ctx.pre_import_backup_sha256.clone(),
        excluded_table_counts: ctx.excluded_table_counts.clone(),
    })
}

// ============================================
// 应用
// ============================================

/// 应用单表：删除 → 更新 → 插入（保留原主键值）。
/// 返回 (inserted, updated, deleted, tombstone_skipped)。
fn apply_table(
    old: &Connection,
    table: &TableDelta,
) -> Result<(usize, usize, usize, usize), DeltaImportError> {
    let is_workspaces = table.table == "workspaces";
    let multiset = table.key_columns.len() == table.columns.len();

    // 多重集模式的逐份删除依赖 rowid 限删；WITHOUT ROWID 表 fail-closed
    if multiset {
        let without_rowid: i64 = old
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1 \
                 AND upper(sql) LIKE '%WITHOUT ROWID%'",
                [table.table.as_str()],
                |row| row.get(0),
            )
            .map_err(|err| {
                DeltaImportError::new(
                    E_DELTA_IMPORT_APPLY_FAILED,
                    format!("表 {}: 读 DDL 失败: {err}", table.table),
                )
            })?;
        if without_rowid > 0 {
            return Err(DeltaImportError::new(
                E_DELTA_IMPORT_WITHOUT_ROWID,
                format!(
                    "多重集表 {} 为 WITHOUT ROWID，无法逐份限删，增量导回不支持",
                    table.table
                ),
            ));
        }
    }

    let mut deleted_count = 0usize;
    for key in &table.deleted {
        // 主键模式：键唯一，WHERE 直接删；多重集模式：键=整行，可能有重复行，
        // DELETE WHERE 会删掉全部匹配——必须按 rowid 限删一份
        let sql = if multiset {
            delete_one_multiset_sql(&table.table, &table.key_columns)
        } else {
            delete_sql(&table.table, &table.key_columns)
        };
        let params: Vec<Value> = key.iter().map(delta_to_sql).collect::<Result<_, _>>()?;
        old.execute(&sql, rusqlite::params_from_iter(params.iter()))
            .map_err(|err| {
                DeltaImportError::new(
                    E_DELTA_IMPORT_APPLY_FAILED,
                    format!("表 {} 删除: {err}", table.table),
                )
            })?;
        deleted_count += 1;
    }

    let mut updated_count = 0usize;
    if !table.updated.is_empty() {
        if multiset {
            return Err(DeltaImportError::new(
                E_DELTA_IMPORT_UNEXPECTED_UPDATE,
                format!("多重集表 {} 不应有 updated 行", table.table),
            ));
        }
        for update in &table.updated {
            let (sql, values) = if is_workspaces {
                update_sql_workspaces(table, update)?
            } else {
                update_sql_full(table, update)?
            };
            old.execute(&sql, rusqlite::params_from_iter(values.iter()))
                .map_err(|err| {
                    DeltaImportError::new(
                        E_DELTA_IMPORT_APPLY_FAILED,
                        format!("表 {} 更新: {err}", table.table),
                    )
                })?;
            updated_count += 1;
        }
    }

    let mut inserted_count = 0usize;
    let mut tombstone_skipped = 0usize;
    for row in &table.inserted {
        // workspaces：窗口内新增 tombstone 行不写入旧库（旧模型无 tombstone 概念）
        if is_workspaces {
            if let Some(kind_idx) = table.columns.iter().position(|c| c == "kind") {
                if row.get(kind_idx) == Some(&DeltaValue::Text("tombstone".to_string())) {
                    tombstone_skipped += 1;
                    continue;
                }
            }
        }
        let (sql, values) = if is_workspaces {
            insert_sql_projected(table, row)?
        } else {
            insert_sql_full(table, row)?
        };
        old.execute(&sql, rusqlite::params_from_iter(values.iter()))
            .map_err(|err| {
                DeltaImportError::new(
                    E_DELTA_IMPORT_APPLY_FAILED,
                    format!("表 {} 插入: {err}", table.table),
                )
            })?;
        inserted_count += 1;
    }

    Ok((
        inserted_count,
        updated_count,
        deleted_count,
        tombstone_skipped,
    ))
}

/// `DeltaValue` → SQLite 绑定值。
fn delta_to_sql(value: &DeltaValue) -> Result<Value, DeltaImportError> {
    match value {
        DeltaValue::Null => Ok(Value::Null),
        DeltaValue::Int(i) => Ok(Value::Integer(*i)),
        DeltaValue::RealBits(bits) => Ok(Value::Real(f64::from_bits(*bits))),
        DeltaValue::Text(s) => Ok(Value::Text(s.clone())),
        DeltaValue::Blob(h) => hex::decode(h).map(Value::Blob).map_err(|err| {
            DeltaImportError::new(E_DELTA_IMPORT_BAD_BLOB, format!("BLOB hex 解码失败: {err}"))
        }),
    }
}

/// 主键/多重集删除 SQL：WHERE 一律 `IS ?`（NULL 安全）。
fn delete_sql(table: &str, key_columns: &[String]) -> String {
    let where_clause = key_columns
        .iter()
        .map(|c| format!("{} IS ?", quote_ident(c)))
        .collect::<Vec<_>>()
        .join(" AND ");
    format!("DELETE FROM {} WHERE {}", quote_ident(table), where_clause)
}

/// 多重集单份删除 SQL：按 rowid 限删一份匹配行（`IS ?` NULL 安全）。
fn delete_one_multiset_sql(table: &str, key_columns: &[String]) -> String {
    let where_clause = key_columns
        .iter()
        .map(|c| format!("{} IS ?", quote_ident(c)))
        .collect::<Vec<_>>()
        .join(" AND ");
    format!(
        "DELETE FROM {t} WHERE rowid IN (SELECT rowid FROM {t} WHERE {w} LIMIT 1)",
        t = quote_ident(table),
        w = where_clause
    )
}

/// 全列更新 SQL（非 workspaces）：SET 全部列，WHERE 键 `IS ?`。
fn update_sql_full(
    table: &TableDelta,
    update: &DeltaUpdate,
) -> Result<(String, Vec<Value>), DeltaImportError> {
    let sets = table
        .columns
        .iter()
        .map(|c| format!("{} = ?", quote_ident(c)))
        .collect::<Vec<_>>()
        .join(", ");
    let wheres = table
        .key_columns
        .iter()
        .map(|c| format!("{} IS ?", quote_ident(c)))
        .collect::<Vec<_>>()
        .join(" AND ");
    let mut values: Vec<Value> = update
        .row
        .iter()
        .map(delta_to_sql)
        .collect::<Result<_, _>>()?;
    values.extend(
        update
            .key
            .iter()
            .map(delta_to_sql)
            .collect::<Result<Vec<_>, _>>()?,
    );
    Ok((
        format!(
            "UPDATE {} SET {} WHERE {}",
            quote_ident(&table.table),
            sets,
            wheres
        ),
        values,
    ))
}

/// workspaces 投影更新 SQL：SET 七旧列（不含 id），WHERE id `IS ?`。
fn update_sql_workspaces(
    table: &TableDelta,
    update: &DeltaUpdate,
) -> Result<(String, Vec<Value>), DeltaImportError> {
    let sets = WORKSPACES_LEGACY_COLUMNS
        .iter()
        .map(|c| format!("{} = ?", quote_ident(c)))
        .collect::<Vec<_>>()
        .join(", ");
    // project_row 返回 id + 七旧列；SET 用七旧列，WHERE 用 id（放最后）
    let mut values = project_row(table, &update.row)?;
    let id_value = values.remove(0);
    values.push(id_value);
    Ok((
        format!(
            "UPDATE {} SET {} WHERE {} IS ?",
            quote_ident("workspaces"),
            sets,
            quote_ident("id")
        ),
        values,
    ))
}

/// 全列插入 SQL（非 workspaces）：显式写入全部列（含原主键值）。
fn insert_sql_full(
    table: &TableDelta,
    row: &[DeltaValue],
) -> Result<(String, Vec<Value>), DeltaImportError> {
    let cols = table
        .columns
        .iter()
        .map(|c| quote_ident(c))
        .collect::<Vec<_>>()
        .join(", ");
    let placeholders = (0..table.columns.len())
        .map(|i| format!("?{}", i + 1))
        .collect::<Vec<_>>()
        .join(", ");
    let values = row
        .iter()
        .map(delta_to_sql)
        .collect::<Result<Vec<_>, _>>()?;
    Ok((
        format!(
            "INSERT INTO {} ({}) VALUES ({})",
            quote_ident(&table.table),
            cols,
            placeholders
        ),
        values,
    ))
}

/// workspaces 投影插入 SQL：只写 id + 七旧列。
fn insert_sql_projected(
    table: &TableDelta,
    row: &[DeltaValue],
) -> Result<(String, Vec<Value>), DeltaImportError> {
    let projected = project_row(table, row)?;
    let mut target_columns = vec!["id".to_string()];
    target_columns.extend(WORKSPACES_LEGACY_COLUMNS.iter().map(|s| s.to_string()));
    let cols = target_columns
        .iter()
        .map(|c| quote_ident(c))
        .collect::<Vec<_>>()
        .join(", ");
    let placeholders = (0..target_columns.len())
        .map(|i| format!("?{}", i + 1))
        .collect::<Vec<_>>()
        .join(", ");
    Ok((
        format!(
            "INSERT INTO {} ({}) VALUES ({})",
            quote_ident("workspaces"),
            cols,
            placeholders
        ),
        projected,
    ))
}

/// 把治理库全形态 workspaces 行投影为 `id + 七旧列`。
fn project_row(table: &TableDelta, row: &[DeltaValue]) -> Result<Vec<Value>, DeltaImportError> {
    let mut projected = Vec::with_capacity(1 + WORKSPACES_LEGACY_COLUMNS.len());
    for col in std::iter::once("id").chain(WORKSPACES_LEGACY_COLUMNS.iter().copied()) {
        let idx = table.columns.iter().position(|c| c == col).ok_or_else(|| {
            DeltaImportError::new(
                E_DELTA_IMPORT_SCHEMA_MISMATCH,
                format!("增量 workspaces 行缺列 {col}，无法投影到旧库形态"),
            )
        })?;
        projected.push(delta_to_sql(&row[idx])?);
    }
    Ok(projected)
}

// ============================================
// sqlite_sequence 同步
// ============================================

/// 同步受影响表的 `sqlite_sequence` 到 cur 的值。
///
/// cur 无记录的表跳过（披露于报告）；任一侧无 `sqlite_sequence` 表
/// （无 AUTOINCREMENT）时无事可做。
fn sync_sqlite_sequence(
    old: &Connection,
    cur: &Connection,
    tables: &[String],
) -> Result<Vec<(String, i64)>, DeltaImportError> {
    let old_has = table_exists(old, "sqlite_sequence")?;
    let cur_has = table_exists(cur, "sqlite_sequence")?;
    let mut synced = Vec::new();
    if !old_has || !cur_has {
        return Ok(synced);
    }
    for table in tables {
        let cur_seq: Option<i64> = cur
            .query_row(
                "SELECT seq FROM sqlite_sequence WHERE name = ?1",
                [table],
                |row| row.get(0),
            )
            .map(Some)
            .or_else(|err| match err {
                rusqlite::Error::QueryReturnedNoRows => Ok(None),
                other => Err(DeltaImportError::new(
                    E_DELTA_IMPORT_APPLY_FAILED,
                    format!("读 cur sqlite_sequence({table}) 失败: {other}"),
                )),
            })?;
        let Some(seq) = cur_seq else {
            continue;
        };
        let changed = old
            .execute(
                "UPDATE sqlite_sequence SET seq = ?1 WHERE name = ?2",
                rusqlite::params![seq, table],
            )
            .map_err(|err| {
                DeltaImportError::new(
                    E_DELTA_IMPORT_APPLY_FAILED,
                    format!("同步 sqlite_sequence({table}) 失败: {err}"),
                )
            })?;
        if changed == 0 {
            // 旧库该表尚无 sequence 记录：仅当旧表声明 AUTOINCREMENT 时补插
            let autoincrement: i64 = old
                .query_row(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1 \
                     AND sql LIKE '%AUTOINCREMENT%'",
                    [table],
                    |row| row.get(0),
                )
                .map_err(|err| {
                    DeltaImportError::new(
                        E_DELTA_IMPORT_APPLY_FAILED,
                        format!("读旧库 {table} DDL 失败: {err}"),
                    )
                })?;
            if autoincrement > 0 {
                old.execute(
                    "INSERT INTO sqlite_sequence (name, seq) VALUES (?1, ?2)",
                    rusqlite::params![table, seq],
                )
                .map_err(|err| {
                    DeltaImportError::new(
                        E_DELTA_IMPORT_APPLY_FAILED,
                        format!("补插 sqlite_sequence({table}) 失败: {err}"),
                    )
                })?;
            }
        }
        synced.push((table.clone(), seq));
    }
    Ok(synced)
}

/// 表是否存在。
fn table_exists(conn: &Connection, table: &str) -> Result<bool, DeltaImportError> {
    let count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
            [table],
            |row| row.get(0),
        )
        .map_err(|err| DeltaImportError::new(E_DELTA_IMPORT_APPLY_FAILED, format!("{err}")))?;
    Ok(count > 0)
}

// ============================================
// 校验
// ============================================

/// workspaces 投影校验：`id + 七旧列` 多重集比较（cur 侧排除 tombstone）。
fn check_workspaces_projection(
    old: &Connection,
    cur: &Connection,
    by_name: &HashMap<&str, &TableDelta>,
    tombstone_skipped: usize,
) -> Result<WorkspacesCheck, DeltaImportError> {
    if !by_name.contains_key("workspaces") {
        return Ok(WorkspacesCheck {
            matched: None,
            cur_projected_rows: 0,
            old_projected_rows: 0,
            tombstone_skipped: 0,
        });
    }

    let mut projection = vec!["id".to_string()];
    projection.extend(WORKSPACES_LEGACY_COLUMNS.iter().map(|s| s.to_string()));

    let select =
        |conn: &Connection, filter_tombstone: bool| -> Result<Vec<Vec<u8>>, DeltaImportError> {
            let mut sql = format!(
                "SELECT {} FROM {}",
                projection
                    .iter()
                    .map(|c| quote_ident(c))
                    .collect::<Vec<_>>()
                    .join(", "),
                quote_ident("workspaces")
            );
            if filter_tombstone {
                // cur 侧排除 tombstone（旧模型无此概念）；kind 列不存在则不过滤
                let has_kind: i64 = conn
                    .query_row(
                        "SELECT COUNT(*) FROM pragma_table_info('workspaces') WHERE name = 'kind'",
                        [],
                        |row| row.get(0),
                    )
                    .map_err(|err| {
                        DeltaImportError::new(E_DELTA_IMPORT_APPLY_FAILED, format!("{err}"))
                    })?;
                if has_kind > 0 {
                    sql.push_str(" WHERE kind IS NOT 'tombstone'");
                }
            }
            let mut stmt = conn.prepare(&sql).map_err(|err| {
                DeltaImportError::new(E_DELTA_IMPORT_APPLY_FAILED, format!("{err}"))
            })?;
            let mut rows = stmt.query([]).map_err(|err| {
                DeltaImportError::new(E_DELTA_IMPORT_APPLY_FAILED, format!("{err}"))
            })?;
            let mut encoded: Vec<Vec<u8>> = Vec::new();
            while let Some(row) = rows.next().map_err(|err| {
                DeltaImportError::new(E_DELTA_IMPORT_APPLY_FAILED, format!("{err}"))
            })? {
                let mut buffer = Vec::new();
                for index in 0..projection.len() {
                    let value = row.get_ref(index).map_err(|err| {
                        DeltaImportError::new(E_DELTA_IMPORT_APPLY_FAILED, format!("{err}"))
                    })?;
                    encode_sql_value(&value, &mut buffer);
                }
                encoded.push(buffer);
            }
            encoded.sort();
            Ok(encoded)
        };

    let old_rows = select(old, false)?;
    let cur_rows = select(cur, true)?;
    let matched = old_rows == cur_rows;
    Ok(WorkspacesCheck {
        matched: Some(matched),
        cur_projected_rows: cur_rows.len() as u64,
        old_projected_rows: old_rows.len() as u64,
        tombstone_skipped,
    })
}

/// SQL 值规范编码（与 digest.rs 同语义，用于投影多重集比较）。
fn encode_sql_value(value: &rusqlite::types::ValueRef<'_>, out: &mut Vec<u8>) {
    use rusqlite::types::ValueRef;
    match value {
        ValueRef::Null => out.push(0x00),
        ValueRef::Integer(n) => {
            out.push(0x01);
            out.extend_from_slice(&n.to_be_bytes());
        }
        ValueRef::Real(f) => {
            out.push(0x02);
            out.extend_from_slice(&f.to_bits().to_be_bytes());
        }
        ValueRef::Text(b) => {
            out.push(0x03);
            out.extend_from_slice(&(b.len() as u64).to_be_bytes());
            out.extend_from_slice(b);
        }
        ValueRef::Blob(b) => {
            out.push(0x04);
            out.extend_from_slice(&(b.len() as u64).to_be_bytes());
            out.extend_from_slice(b);
        }
    }
}

/// `PRAGMA foreign_key_check` 违规行数。
fn count_foreign_key_violations(old: &Connection) -> Result<usize, DeltaImportError> {
    let mut stmt = old
        .prepare("PRAGMA foreign_key_check")
        .map_err(|err| DeltaImportError::new(E_DELTA_IMPORT_APPLY_FAILED, format!("{err}")))?;
    let mut rows = stmt
        .query([])
        .map_err(|err| DeltaImportError::new(E_DELTA_IMPORT_APPLY_FAILED, format!("{err}")))?;
    let mut count = 0usize;
    while rows
        .next()
        .map_err(|err| DeltaImportError::new(E_DELTA_IMPORT_APPLY_FAILED, format!("{err}")))?
        .is_some()
    {
        count += 1;
    }
    Ok(count)
}

/// 排除表在当前治理库的行数（Req 18.9）。
fn excluded_counts(cur: &Connection) -> Result<Vec<(String, u64)>, DeltaImportError> {
    let mut counts = Vec::new();
    for table in super::delta_export::DELTA_EXCLUDED_TABLES {
        let count = if table_exists(cur, table)? {
            let sql = format!("SELECT COUNT(*) FROM {}", quote_ident(table));
            cur.query_row(&sql, [], |row| row.get::<_, i64>(0))
                .map(|c| c as u64)
                .map_err(|err| {
                    DeltaImportError::new(
                        E_DELTA_IMPORT_APPLY_FAILED,
                        format!("统计排除表 {table} 行数失败: {err}"),
                    )
                })?
        } else {
            0
        };
        counts.push((table.to_string(), count));
    }
    Ok(counts)
}

// ============================================
// schema 与拓扑
// ============================================

/// 旧库 schema 核验：非 workspaces 表列集合必须与增量一致；
/// workspaces 列集合必须恰为 `id + 七旧列`，且增量可投影。
fn verify_legacy_schema(old: &Connection, table: &TableDelta) -> Result<(), DeltaImportError> {
    let legacy_columns = declared_columns(old, &table.table)?;
    if table.table == "workspaces" {
        let mut expected = vec!["id".to_string()];
        expected.extend(WORKSPACES_LEGACY_COLUMNS.iter().map(|s| s.to_string()));
        expected.sort();
        if legacy_columns != expected {
            return Err(DeltaImportError::new(
                E_DELTA_IMPORT_SCHEMA_MISMATCH,
                format!(
                    "旧库 workspaces 列集合 [{:?}] 与预期 id+七旧列 [{:?}] 不一致",
                    legacy_columns, expected
                ),
            ));
        }
        for col in std::iter::once("id").chain(WORKSPACES_LEGACY_COLUMNS.iter().copied()) {
            if !table.columns.iter().any(|c| c == col) {
                return Err(DeltaImportError::new(
                    E_DELTA_IMPORT_SCHEMA_MISMATCH,
                    format!("增量 workspaces 缺列 {col}，无法投影到旧库"),
                ));
            }
        }
        return Ok(());
    }
    if legacy_columns != table.columns {
        return Err(DeltaImportError::new(
            E_DELTA_IMPORT_SCHEMA_MISMATCH,
            format!(
                "表 {} 旧库列集合 [{:?}] 与增量 [{:?}] 不一致",
                table.table, legacy_columns, table.columns
            ),
        ));
    }
    Ok(())
}

/// 取旧库表的声明列（排序），缺失即 fail-closed。
fn declared_columns(conn: &Connection, table: &str) -> Result<Vec<String>, DeltaImportError> {
    if !table_exists(conn, table)? {
        return Err(DeltaImportError::new(
            E_DELTA_IMPORT_TABLE_MISSING,
            format!("旧库缺表 {table}"),
        ));
    }
    let mut stmt = conn
        .prepare("SELECT name FROM pragma_table_info(?1)")
        .map_err(|err| DeltaImportError::new(E_DELTA_IMPORT_TABLE_MISSING, format!("{err}")))?;
    let columns: Vec<String> = stmt
        .query_map([table], |row| row.get::<_, String>(0))
        .map_err(|err| DeltaImportError::new(E_DELTA_IMPORT_TABLE_MISSING, format!("{err}")))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|err| DeltaImportError::new(E_DELTA_IMPORT_TABLE_MISSING, format!("{err}")))?;
    let mut columns = columns;
    columns.sort();
    Ok(columns)
}

/// 外键拓扑顺序：被引用表先处理（旧库 `foreign_key_list`，环即 fail-closed）。
fn topological_order(
    old: &Connection,
    tables: &[TableDelta],
) -> Result<Vec<String>, DeltaImportError> {
    let names: std::collections::HashSet<&str> = tables.iter().map(|t| t.table.as_str()).collect();
    let mut deps: HashMap<String, Vec<String>> = HashMap::new();
    for table in tables {
        let mut stmt = old
            .prepare(&format!(
                "PRAGMA foreign_key_list({})",
                quote_ident(&table.table)
            ))
            .map_err(|err| {
                DeltaImportError::new(
                    E_DELTA_IMPORT_APPLY_FAILED,
                    format!("表 {}: {err}", table.table),
                )
            })?;
        let refs: Vec<String> = stmt
            .query_map([], |row| row.get::<_, String>(2))
            .map_err(|err| {
                DeltaImportError::new(
                    E_DELTA_IMPORT_APPLY_FAILED,
                    format!("表 {}: {err}", table.table),
                )
            })?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|err| {
                DeltaImportError::new(
                    E_DELTA_IMPORT_APPLY_FAILED,
                    format!("表 {}: {err}", table.table),
                )
            })?;
        deps.insert(
            table.table.clone(),
            refs.into_iter()
                .filter(|r| names.contains(r.as_str()) && r != &table.table)
                .collect(),
        );
    }

    // Kahn：每轮按清单顺序取无未处理依赖的表（确定性输出）
    let mut order = Vec::with_capacity(tables.len());
    let mut remaining: Vec<String> = tables.iter().map(|t| t.table.clone()).collect();
    while !remaining.is_empty() {
        let mut progressed = false;
        let mut next_round = Vec::new();
        for name in &remaining {
            let unmet = deps
                .get(name)
                .map(|ds| ds.iter().any(|d| remaining.contains(d)))
                .unwrap_or(false);
            if unmet {
                next_round.push(name.clone());
            } else {
                order.push(name.clone());
                progressed = true;
            }
        }
        if !progressed {
            return Err(DeltaImportError::new(
                E_DELTA_IMPORT_FK_CYCLE,
                format!("外键依赖环: {next_round:?}"),
            ));
        }
        remaining = next_round;
    }
    Ok(order)
}

/// 标识符加双引号（内部 `"` 转义为 `""`）。
fn quote_ident(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

// ============================================
// 单元测试
// ============================================

#[cfg(test)]
mod tests {
    use super::super::delta_export::export_governance_delta_with_tables;
    use super::*;

    const OK_PROBE: fn() -> Result<(), String> = || Ok(());

    /// 建临时库文件
    fn temp_db(dir: &tempfile::TempDir, name: &str) -> std::path::PathBuf {
        dir.path().join(name)
    }

    /// 标准环境：B2 基线 + 治理库（窗口内改过）+ 旧库（B2 副本）+ 阶段 0 备份，
    /// 并从 base/cur 导出增量。
    struct StandardEnv {
        dir: tempfile::TempDir,
        base_path: PathBuf,
        cur_path: PathBuf,
        legacy_path: PathBuf,
        stage0_path: PathBuf,
        pre_import_path: PathBuf,
        delta: DeltaExportReport,
    }

    impl StandardEnv {
        fn new(ddl: &str, inserts_base: &[&str], inserts_cur: &[&str], tables: &[&str]) -> Self {
            let dir = tempfile::tempdir().expect("临时目录");
            let base_path = temp_db(&dir, "b2.db");
            let cur_path = temp_db(&dir, "governance.db");
            let legacy_path = temp_db(&dir, "legacy.db");
            let stage0_path = temp_db(&dir, "stage0.db");
            let pre_import_path = temp_db(&dir, "pre-import.db");
            {
                let base = Connection::open(&base_path).expect("base");
                base.execute_batch(ddl).expect("base 建表");
                for sql in inserts_base {
                    base.execute_batch(sql).expect("base 写入");
                }
                let cur = Connection::open(&cur_path).expect("cur");
                cur.execute_batch(ddl).expect("cur 建表");
                for sql in inserts_cur {
                    cur.execute_batch(sql).expect("cur 写入");
                }
            }
            // 旧库与阶段 0 备份 = B2 的字节级副本（哈希必然一致）
            std::fs::copy(&base_path, &legacy_path).expect("复制旧库");
            std::fs::copy(&base_path, &stage0_path).expect("复制阶段 0 备份");
            let table_names: Vec<String> = tables.iter().map(|s| s.to_string()).collect();
            let delta =
                export_governance_delta_with_tables(&base_path, &cur_path, &OK_PROBE, &table_names)
                    .expect("导出增量");
            Self {
                dir,
                base_path,
                cur_path,
                legacy_path,
                stage0_path,
                pre_import_path,
                delta,
            }
        }

        fn run(&self) -> Result<DeltaImportReport, DeltaImportError> {
            import_governance_delta(
                &self.legacy_path,
                &self.stage0_path,
                &self.pre_import_path,
                &self.cur_path,
                &self.delta,
                &OK_PROBE,
            )
        }
    }

    /// 主键表：插入、更新、删除全部导回，摘要一致
    #[test]
    fn import_applies_pk_delta_and_verifies() {
        let env = StandardEnv::new(
            "CREATE TABLE tasks (id INTEGER PRIMARY KEY, title TEXT);
             CREATE TABLE task_steps (id INTEGER PRIMARY KEY, note TEXT);",
            &["INSERT INTO tasks VALUES (1, 'a'), (2, 'b');
                 INSERT INTO task_steps VALUES (10, 'x');"],
            &["INSERT INTO tasks VALUES (1, 'a2'), (2, 'b'), (3, 'new');
                 INSERT INTO task_steps VALUES (10, 'x'), (11, 'y');"],
            &["tasks", "task_steps"],
        );
        let report = env.run().expect("导回");
        assert!(report.passed, "报告: {}", report.summary());
        assert!(report.applied);
        assert!(report.stage0_hash_match);
        assert!(report.foreign_key_check_empty);
        for t in &report.tables {
            assert_eq!(t.digest_match, Some(true), "表 {} 摘要必须一致", t.table);
        }
        let tasks = report.tables.iter().find(|t| t.table == "tasks").unwrap();
        assert_eq!((tasks.inserted, tasks.updated, tasks.deleted), (1, 1, 0));
        let old = Connection::open(&env.legacy_path).expect("重开旧库");
        let count: i64 = old
            .query_row("SELECT COUNT(*) FROM tasks", [], |r| r.get(0))
            .expect("计数");
        assert_eq!(count, 3);
        let title: String = old
            .query_row("SELECT title FROM tasks WHERE id = 1", [], |r| r.get(0))
            .expect("取值");
        assert_eq!(title, "a2", "窗口内更新必须导回");
    }

    /// 阶段 0 哈希不一致即拒绝导回（Req 18.5）
    #[test]
    fn stage0_hash_mismatch_blocks_import() {
        let env = StandardEnv::new(
            "CREATE TABLE tasks (id INTEGER PRIMARY KEY, title TEXT);",
            &["INSERT INTO tasks VALUES (1, 'a');"],
            &["INSERT INTO tasks VALUES (1, 'a'), (2, 'b');"],
            &["tasks"],
        );
        // 窗口内旧库被写入（模拟）
        Connection::open(&env.legacy_path)
            .expect("旧库")
            .execute_batch("INSERT INTO tasks VALUES (99, 'rogue');")
            .expect("写旧库");

        let err = env.run().expect_err("必须拒绝");
        assert_eq!(err.code, E_DELTA_IMPORT_STAGE0_HASH_MISMATCH);
    }

    /// 导入前备份已创建且哈希等于导入前旧库（Req 18.5）；重复运行拒绝覆盖
    #[test]
    fn pre_import_backup_created() {
        let env = StandardEnv::new(
            "CREATE TABLE tasks (id INTEGER PRIMARY KEY, title TEXT);",
            &["INSERT INTO tasks VALUES (1, 'a');"],
            &["INSERT INTO tasks VALUES (1, 'a'), (2, 'b');"],
            &["tasks"],
        );

        let report = env.run().expect("导回");
        assert!(report.passed);
        assert!(env.pre_import_path.exists(), "导入前备份必须存在");
        let backup_hash = sha256_of_file(&env.pre_import_path).expect("备份哈希");
        assert_eq!(
            backup_hash, report.pre_import_backup_sha256,
            "报告记录的备份哈希必须与实际一致"
        );
        assert_eq!(
            backup_hash,
            sha256_of_file(&env.base_path).expect("B2 哈希"),
            "备份 = 导入前旧库（B2 副本）"
        );

        // 备份目标已存在 → 拒绝（旧库/阶段 0 取 B2 副本，保持未修改状态）
        let dir2 = tempfile::tempdir().expect("临时目录 2");
        let legacy2 = dir2.path().join("legacy.db");
        let stage02 = dir2.path().join("stage0.db");
        std::fs::copy(&env.base_path, &legacy2).expect("复制旧库 2");
        std::fs::copy(&env.base_path, &stage02).expect("复制阶段 0 备份 2");
        let pre2 = dir2.path().join("pre-import.db");
        std::fs::write(&pre2, b"occupied").expect("预置占用文件");
        let err = import_governance_delta(
            &legacy2,
            &stage02,
            &pre2,
            &env.cur_path,
            &env.delta,
            &OK_PROBE,
        )
        .expect_err("备份目标已存在必须拒绝");
        assert_eq!(err.code, E_DELTA_IMPORT_BACKUP_TARGET_EXISTS);
    }

    /// 无主键多重集表：删除与插入按份数导回
    #[test]
    fn import_applies_multiset_delta() {
        let env = StandardEnv::new(
            "CREATE TABLE task_events (kind TEXT, payload TEXT);",
            &["INSERT INTO task_events VALUES ('x', '1'), ('x', '1'), ('y', '2');"],
            &["INSERT INTO task_events VALUES ('x', '1'), ('y', '2'), ('z', '3');"],
            &["task_events"],
        );
        let report = env.run().expect("导回");
        assert!(report.passed, "报告: {}", report.summary());
        let te = report
            .tables
            .iter()
            .find(|t| t.table == "task_events")
            .unwrap();
        assert_eq!((te.inserted, te.updated, te.deleted), (1, 0, 1));
    }

    /// workspaces：七旧列投影写入；窗口内新增 tombstone 行不写旧库
    #[test]
    fn workspaces_import_projects_seven_columns_and_skips_tombstone() {
        let dir = tempfile::tempdir().expect("临时目录");
        let base_path = temp_db(&dir, "b2.db");
        let cur_path = temp_db(&dir, "governance.db");
        let legacy_path = temp_db(&dir, "legacy.db");
        let stage0_path = temp_db(&dir, "stage0.db");
        let pre_import_path = temp_db(&dir, "pre-import.db");
        let full_ddl = "CREATE TABLE workspaces (
            id INTEGER PRIMARY KEY, name TEXT, root_path TEXT, created_at INTEGER,
            is_active INTEGER, description TEXT, active_task_id INTEGER, runtime_policy TEXT,
            repo_id INTEGER, canonical_root TEXT DEFAULT '', display_root TEXT DEFAULT '',
            git_dir TEXT, scope_prefix TEXT DEFAULT '', head_ref TEXT,
            base_snapshot_id INTEGER, workspace_instance_id TEXT,
            kind TEXT NOT NULL DEFAULT 'checkout', status TEXT NOT NULL DEFAULT 'active',
            alias_of INTEGER, last_active_at REAL NOT NULL DEFAULT 0);";
        {
            let base = Connection::open(&base_path).expect("base");
            base.execute_batch(full_ddl).expect("base 建表");
            base.execute_batch(
                "INSERT INTO workspaces (id, name, root_path, created_at, is_active)
                 VALUES (1, 'w1', 'C:/w1', 10, 1);",
            )
            .expect("base 写入");
            let cur = Connection::open(&cur_path).expect("cur");
            cur.execute_batch(full_ddl).expect("cur 建表");
            cur.execute_batch(
                "INSERT INTO workspaces (id, name, root_path, created_at, is_active)
                 VALUES (1, 'w1-renamed', 'C:/w1', 10, 1),
                        (2, 'w2', 'C:/w2', 11, 1),
                        (3, 'tomb', 'C:/tomb', 12, 0);
                 UPDATE workspaces SET kind = 'tombstone', status = 'tombstone' WHERE id = 3;",
            )
            .expect("cur 写入");
        }
        // 旧库：id + 七旧列（旧形态）；阶段 0 备份 = 旧库副本
        {
            let legacy = Connection::open(&legacy_path).expect("legacy");
            legacy.execute_batch(
                "CREATE TABLE workspaces (
                    id INTEGER PRIMARY KEY, name TEXT, root_path TEXT, created_at INTEGER,
                    is_active INTEGER, description TEXT, active_task_id INTEGER, runtime_policy TEXT);
                 INSERT INTO workspaces VALUES (1, 'w1', 'C:/w1', 10, 1, NULL, NULL, NULL);",
            )
            .expect("legacy 建表");
        }
        std::fs::copy(&legacy_path, &stage0_path).expect("复制阶段 0 备份");
        let delta = export_governance_delta_with_tables(
            &base_path,
            &cur_path,
            &OK_PROBE,
            &["workspaces".to_string()],
        )
        .expect("导出增量");

        let report = import_governance_delta(
            &legacy_path,
            &stage0_path,
            &pre_import_path,
            &cur_path,
            &delta,
            &OK_PROBE,
        )
        .expect("导回");
        assert!(report.passed, "报告: {}", report.summary());
        assert_eq!(
            report.workspaces_check.matched,
            Some(true),
            "七旧列投影必须一致"
        );
        assert_eq!(report.workspaces_check.tombstone_skipped, 1);
        let old = Connection::open(&legacy_path).expect("重开旧库");
        let name: String = old
            .query_row("SELECT name FROM workspaces WHERE id = 1", [], |r| r.get(0))
            .expect("取 name");
        assert_eq!(name, "w1-renamed", "窗口内更新（七旧列）必须导回");
        let count: i64 = old
            .query_row("SELECT COUNT(*) FROM workspaces", [], |r| r.get(0))
            .expect("计数");
        assert_eq!(count, 2, "tombstone 行 id=3 不得写入旧库");
        let ws_delta = delta.table("workspaces").expect("workspaces 增量");
        assert_eq!(ws_delta.inserted.len(), 2);
    }

    /// sqlite_sequence 同步：cur 的 seq 值写入旧库
    #[test]
    fn sqlite_sequence_is_synced() {
        let env = StandardEnv::new(
            "CREATE TABLE tasks (id INTEGER PRIMARY KEY AUTOINCREMENT, title TEXT);",
            &["INSERT INTO tasks (title) VALUES ('a'), ('b');"],
            &["INSERT INTO tasks (title) VALUES ('a'), ('b'), ('c');"],
            &["tasks"],
        );
        let report = env.run().expect("导回");
        assert!(report.passed, "报告: {}", report.summary());
        assert_eq!(
            report.sqlite_sequence_synced,
            vec![("tasks".to_string(), 3)],
            "seq 必须同步为 cur 的值"
        );
        let old = Connection::open(&env.legacy_path).expect("重开旧库");
        let seq: i64 = old
            .query_row(
                "SELECT seq FROM sqlite_sequence WHERE name = 'tasks'",
                [],
                |r| r.get(0),
            )
            .expect("读 seq");
        assert_eq!(seq, 3);
    }

    /// 摘要不一致 → 整体失败、事务回滚、旧库不被写入（Req 18.8）
    #[test]
    fn digest_mismatch_rolls_back_entirely() {
        let env = StandardEnv::new(
            "CREATE TABLE tasks (id INTEGER PRIMARY KEY, title TEXT);
             CREATE TABLE task_steps (id INTEGER PRIMARY KEY, note TEXT);",
            &["INSERT INTO tasks VALUES (1, 'a');
                 INSERT INTO task_steps VALUES (10, 'x');"],
            &["INSERT INTO tasks VALUES (1, 'a'), (2, 'b');
                 INSERT INTO task_steps VALUES (10, 'x');"],
            &["tasks", "task_steps"],
        );
        // 导出之后、导回之前，治理库又多了一行（模拟漂移）→ tasks 摘要不一致
        Connection::open(&env.cur_path)
            .expect("cur")
            .execute_batch("INSERT INTO tasks VALUES (3, 'drift');")
            .expect("漂移写入");

        let report = env.run().expect("导回（返回失败报告）");
        assert!(!report.passed, "摘要不一致必须整体失败");
        assert!(!report.applied, "必须已回滚");
        let reason = report.failure_reason.as_deref().unwrap_or("");
        assert!(reason.contains("tasks"), "失败原因必须指明差异表: {reason}");
        let old = Connection::open(&env.legacy_path).expect("重开旧库");
        let count: i64 = old
            .query_row("SELECT COUNT(*) FROM tasks", [], |r| r.get(0))
            .expect("计数");
        assert_eq!(count, 1, "回滚后旧库必须保持导入前状态");
    }

    /// 外键违规 → 整体失败并回滚（手工构造孤儿插入行）
    #[test]
    fn foreign_key_violation_rolls_back() {
        let dir = tempfile::tempdir().expect("临时目录");
        let base_path = temp_db(&dir, "b2.db");
        let cur_path = temp_db(&dir, "governance.db");
        let legacy_path = temp_db(&dir, "legacy.db");
        let stage0_path = temp_db(&dir, "stage0.db");
        let pre_import_path = temp_db(&dir, "pre-import.db");
        let ddl = "CREATE TABLE parent (id INTEGER PRIMARY KEY, v TEXT);
                   CREATE TABLE child (id INTEGER PRIMARY KEY, parent_id INTEGER REFERENCES parent(id));";
        Connection::open(&base_path)
            .expect("base")
            .execute_batch(ddl)
            .expect("base 建表");
        Connection::open(&cur_path)
            .expect("cur")
            .execute_batch(ddl)
            .expect("cur 建表");
        std::fs::copy(&base_path, &legacy_path).expect("复制旧库");
        std::fs::copy(&base_path, &stage0_path).expect("复制阶段 0 备份");

        // 手工构造含孤儿 child 行的增量（child.parent_id=999 无父行）
        let delta = DeltaExportReport {
            tables: vec![TableDelta {
                table: "child".to_string(),
                columns: vec!["id".to_string(), "parent_id".to_string()],
                key_columns: vec!["id".to_string()],
                inserted: vec![vec![DeltaValue::Int(1), DeltaValue::Int(999)]],
                updated: vec![],
                deleted: vec![],
                cur_digest: TableDigest {
                    table: "child".to_string(),
                    row_count: 1,
                    sha256: "stub".to_string(),
                },
            }],
        };

        let report = import_governance_delta(
            &legacy_path,
            &stage0_path,
            &pre_import_path,
            &cur_path,
            &delta,
            &OK_PROBE,
        )
        .expect("导回（返回失败报告）");
        assert!(!report.passed);
        assert!(!report.applied);
        assert!(report.foreign_key_check_violations > 0, "必须检出外键违规");
        let old = Connection::open(&legacy_path).expect("重开旧库");
        let count: i64 = old
            .query_row("SELECT COUNT(*) FROM child", [], |r| r.get(0))
            .expect("计数");
        assert_eq!(count, 0, "孤儿行必须随事务回滚");
    }

    /// 排除表行数列入报告（Req 18.9）；排除表混入增量即拒绝
    #[test]
    fn excluded_tables_counted_and_rejected_from_delta() {
        let dir = tempfile::tempdir().expect("临时目录");
        let base_path = temp_db(&dir, "b2.db");
        let cur_path = temp_db(&dir, "governance.db");
        let legacy_path = temp_db(&dir, "legacy.db");
        let stage0_path = temp_db(&dir, "stage0.db");
        let pre_import_path = temp_db(&dir, "pre-import.db");
        let ddl = "CREATE TABLE tasks (id INTEGER PRIMARY KEY, title TEXT);
                   CREATE TABLE repos (id INTEGER PRIMARY KEY, identity_key TEXT);";
        {
            let base = Connection::open(&base_path).expect("base");
            base.execute_batch(ddl).expect("base 建表");
            base.execute_batch(
                "INSERT INTO tasks VALUES (1, 'a');
                 INSERT INTO repos VALUES (1, 'r1'), (2, 'r2'), (3, 'r3');",
            )
            .expect("写入");
            let cur = Connection::open(&cur_path).expect("cur");
            cur.execute_batch(ddl).expect("cur 建表");
            cur.execute_batch(
                "INSERT INTO tasks VALUES (1, 'a'), (2, 'b');
                 INSERT INTO repos VALUES (1, 'r1'), (2, 'r2'), (3, 'r3');",
            )
            .expect("写入");
        }
        std::fs::copy(&base_path, &legacy_path).expect("复制旧库");
        std::fs::copy(&base_path, &stage0_path).expect("复制阶段 0 备份");
        let delta = export_governance_delta_with_tables(
            &base_path,
            &cur_path,
            &OK_PROBE,
            &["tasks".to_string()],
        )
        .expect("导出增量");

        // 防御：增量含排除表 → 拒绝（在成功导入前运行，旧库仍处于未修改状态）
        let mut bad = DeltaExportReport {
            tables: delta.tables.clone(),
        };
        bad.tables.push(TableDelta {
            table: "repos".to_string(),
            columns: vec!["id".to_string(), "identity_key".to_string()],
            key_columns: vec!["id".to_string()],
            inserted: vec![],
            updated: vec![],
            deleted: vec![],
            cur_digest: TableDigest {
                table: "repos".to_string(),
                row_count: 3,
                sha256: "stub".to_string(),
            },
        });
        let pre2 = temp_db(&dir, "pre-import-2.db");
        let err = import_governance_delta(
            &legacy_path,
            &stage0_path,
            &pre2,
            &cur_path,
            &bad,
            &OK_PROBE,
        )
        .expect_err("增量含排除表必须拒绝");
        assert_eq!(err.code, E_DELTA_IMPORT_EXCLUDED_TABLE);

        let report = import_governance_delta(
            &legacy_path,
            &stage0_path,
            &pre_import_path,
            &cur_path,
            &delta,
            &OK_PROBE,
        )
        .expect("导回");
        assert!(report.passed);
        assert!(
            report
                .excluded_table_counts
                .contains(&("repos".to_string(), 3)),
            "排除表 repos 行数必须列入报告: {:?}",
            report.excluded_table_counts
        );
        assert!(
            report.tables.iter().all(|t| t.table != "repos"),
            "排除表不得出现在逐表结果中"
        );
    }

    /// 旧库 schema 与增量不一致 fail-closed；daemon 在跑拒绝导回
    #[test]
    fn schema_mismatch_and_daemon_probe_fail_closed() {
        let dir = tempfile::tempdir().expect("临时目录");
        let base_path = temp_db(&dir, "b2.db");
        let cur_path = temp_db(&dir, "governance.db");
        let legacy_path = temp_db(&dir, "legacy.db");
        let stage0_path = temp_db(&dir, "stage0.db");
        let pre_import_path = temp_db(&dir, "pre-import.db");
        {
            // base/cur 同 schema（增量可导出）；旧库少一列（schema 漂移）
            let base = Connection::open(&base_path).expect("base");
            base.execute_batch(
                "CREATE TABLE tasks (id INTEGER PRIMARY KEY, title TEXT);
                 INSERT INTO tasks VALUES (1, 'a');",
            )
            .expect("base");
            let cur = Connection::open(&cur_path).expect("cur");
            cur.execute_batch(
                "CREATE TABLE tasks (id INTEGER PRIMARY KEY, title TEXT);
                 INSERT INTO tasks VALUES (1, 'a'), (2, 'b');",
            )
            .expect("cur");
            let legacy = Connection::open(&legacy_path).expect("legacy");
            legacy
                .execute_batch(
                    "CREATE TABLE tasks (id INTEGER PRIMARY KEY, title TEXT, extra TEXT);
                 INSERT INTO tasks VALUES (1, 'a', 'x');",
                )
                .expect("legacy");
        }
        std::fs::copy(&legacy_path, &stage0_path).expect("复制阶段 0 备份");
        let delta = export_governance_delta_with_tables(
            &base_path,
            &cur_path,
            &OK_PROBE,
            &["tasks".to_string()],
        )
        .expect("导出增量");

        // 旧库列集合与增量不一致
        let err = import_governance_delta(
            &legacy_path,
            &stage0_path,
            &pre_import_path,
            &cur_path,
            &delta,
            &OK_PROBE,
        )
        .expect_err("schema 漂移必须拒绝");
        assert_eq!(err.code, E_DELTA_IMPORT_SCHEMA_MISMATCH);

        // daemon 在跑
        let pre3 = temp_db(&dir, "pre-import-3.db");
        let probe = || -> Result<(), String> { Err("daemon 仍在运行".to_string()) };
        let err =
            import_governance_delta(&legacy_path, &stage0_path, &pre3, &cur_path, &delta, &probe)
                .expect_err("必须拒绝");
        assert_eq!(err.code, E_DAEMON_RUNNING);
    }

    /// 外键依赖环 fail-closed（互引用两表）
    #[test]
    fn foreign_key_cycle_fails_closed() {
        let dir = tempfile::tempdir().expect("临时目录");
        let base_path = temp_db(&dir, "b2.db");
        let cur_path = temp_db(&dir, "governance.db");
        let legacy_path = temp_db(&dir, "legacy.db");
        let stage0_path = temp_db(&dir, "stage0.db");
        let pre_import_path = temp_db(&dir, "pre-import.db");
        let ddl = "CREATE TABLE a (id INTEGER PRIMARY KEY, b_id INTEGER REFERENCES b(id));
                   CREATE TABLE b (id INTEGER PRIMARY KEY, a_id INTEGER REFERENCES a(id));";
        Connection::open(&base_path)
            .expect("base")
            .execute_batch(ddl)
            .expect("base 建表");
        Connection::open(&cur_path)
            .expect("cur")
            .execute_batch(ddl)
            .expect("cur 建表");
        std::fs::copy(&base_path, &legacy_path).expect("复制旧库");
        std::fs::copy(&base_path, &stage0_path).expect("复制阶段 0 备份");

        let delta = DeltaExportReport {
            tables: vec![
                TableDelta {
                    table: "a".to_string(),
                    columns: vec!["b_id".to_string(), "id".to_string()],
                    key_columns: vec!["id".to_string()],
                    inserted: vec![],
                    updated: vec![],
                    deleted: vec![],
                    cur_digest: TableDigest {
                        table: "a".into(),
                        row_count: 0,
                        sha256: String::new(),
                    },
                },
                TableDelta {
                    table: "b".to_string(),
                    columns: vec!["a_id".to_string(), "id".to_string()],
                    key_columns: vec!["id".to_string()],
                    inserted: vec![],
                    updated: vec![],
                    deleted: vec![],
                    cur_digest: TableDigest {
                        table: "b".into(),
                        row_count: 0,
                        sha256: String::new(),
                    },
                },
            ],
        };

        let err = import_governance_delta(
            &legacy_path,
            &stage0_path,
            &pre_import_path,
            &cur_path,
            &delta,
            &OK_PROBE,
        )
        .expect_err("依赖环必须拒绝");
        assert_eq!(err.code, E_DELTA_IMPORT_FK_CYCLE);
    }
}
