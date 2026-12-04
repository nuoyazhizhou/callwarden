//! 迁移与回滚子命令入口（tasks.md 8.4 / design §8.1 阶段 2）
//!
//! 设计基线：`.kiro/specs/architecture-adr-convergence/design.md` §8.1 阶段 2 执行序：
//! 「daemon 停机 → 创建 `governance.db` 复制 G 层 → 执行 §8.3 workspace 合并 →
//! §8.2 校验 → B2 基线备份 → `task_db_path` 切换」。
//! Requirements 覆盖：15.12（迁移工具只在 daemon 停机时运行、旧库只读）、18.3
//! （回滚入口同样要求 daemon 停机）。
//!
//! 编排序（[`run_migrate_stage2`]）：
//! 1. daemon 停机门禁（fail-closed，[`ensure_daemon_stopped`]）；
//! 2. 收集合并输入（旧库只读 + 注册表只读，[`collect_merge_inputs`]）；
//! 3. 生成合并计划（7.3 纯函数）并渲染（7.4）；
//! 4. 治理引用映射自查（非空 → `E_MERGE_UNMAPPED_REFS`，Req 17.1）；
//! 5. 确认门（7.4 `require_confirmation`，未确认 → `E_PLAN_NOT_CONFIRMED`）；
//! 6. [`super::split_governance::split_governance`]（8.1，旧库 ro attach）；
//! 7. 应用合并计划（[`apply_merge_plan`]，单事务）；
//! 8. [`super::verify::verify_governance_migration_checked`]（8.2，失败清理）；
//! 9. [`super::b2_backup::create_b2_backup`]（8.3）。
//!
//! 配置切换（`task_db_path` → `governance.db`，tasks.md 8.5）不属于本入口：
//! 切换只改 daemon 配置路径，由 8.5 交付承接（Req 15.8/15.9）。
//!
//! 回滚子命令（Req 18.3-18.11）依赖 tasks.md 10.1-10.3 的 `delta_export` /
//! `delta_import` / `rollback_window` 模块（任务 `T-1796109870881-4f757208`）。
//! 任务树把本任务排在该任务之前，形成顺序冲突；经主理人确认（2026-12-02），
//! 本入口的回滚命令 **fail-closed 预留**（`E_ROLLBACK_UNAVAILABLE`，不伪造任何
//! 回滚语义），完整回滚接线归 4f757208 承接。缺口在 task.report 披露，交
//! Planner 修订任务树。
//!
//! apply 语义的解释性决定（task.report 披露，交 Planner 修订/确认）：
//! - design §6.4 未定义注册表 id 与主库 id 的冲突处理（两表 id 空间重叠）。本
//!   实现为**注册表来源行统一分配新 id**（现有 max(id) 与计划内注册表/悬空 id
//!   最大值之后顺延），原注册表 id 保留在 `workspace_aliases.legacy_key` 可追
//!   溯；治理外键只指向主库 id 空间，不受影响；
//! - 7.3 的 `GovernanceReferences.counts` 未区分来源空间，混合桶中注册表行可能
//!   读到同号主库行的幻影引用计数；即便存活选择翻转，治理绑定仍经别名 tombstone
//!   解析保留（结果正确性不变），交 Planner 评估修订 7.3 输入模型；
//! - `repos.owner_key` 使用固定迁移常量 [`MIGRATION_OWNER_KEY`]（计划未携带
//!   owner 信息）；`git_dir` / `workspace_instance_id` 留空，由后续登记/刷新
//!   流程补齐；`external_repo_identity_keys` 中无对应 view 的键不建 repo 行
//!   （计划未携带 kind，不能安全填 `CHECK (kind IN ('git','plain'))`）。
//!
//! 接线说明：本模块只提供入口 API（[`dispatch_migration_command`] 等）；
//! `cw_cli.rs` / daemon 派发接线不在本任务白名单，作为机械必要的后续接入披露。

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use rusqlite::{Connection, OpenFlags};

use super::b2_backup::create_b2_backup;
use super::plan_report::{render_merge_plan, require_confirmation, PlanConfirmation};
use super::split_governance::{split_governance, SplitOutcome};
use super::verify::verify_governance_migration_checked;
use super::workspace_merge::{
    dedupe_legacy_workspaces, GovernanceReferences, LegacySource, LegacyWorkspaceRow,
    MergeEnvironment, MergePlan,
};
use crate::daemon::authority_service::AuthorityService;
use crate::daemon::data_root::{default_data_root, now_unix_secs};
use crate::daemon::governance_store::schema::create_workspaces_active_unique_index;
use crate::daemon::identity::register_decision::EligibilityPolicy;

// ============================================
// 错误
// ============================================

/// daemon 未停机（socket 探针判定运行中，Req 15.12 fail-closed）。
pub const E_DAEMON_RUNNING: &str = "E_DAEMON_RUNNING";
/// 合并计划存在未映射的治理引用（Req 17.1，需人工核对后重建计划）。
pub const E_MERGE_UNMAPPED_REFS: &str = "E_MERGE_UNMAPPED_REFS";
/// 应用合并计划失败（事务回滚）。
pub const E_MERGE_FAILED: &str = "E_MERGE_FAILED";
/// 迁移编排其他失败。
pub const E_MIGRATE_FAILED: &str = "E_MIGRATE_FAILED";
/// 回滚模块未交付（tasks.md 10.1-10.3，fail-closed 预留）。
pub const E_ROLLBACK_UNAVAILABLE: &str = "E_ROLLBACK_UNAVAILABLE";

/// 迁移入口错误（fail-closed：调用方据此中止阶段 2）。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{code}: {message}")]
pub struct MigrateCliError {
    /// 稳定错误码
    pub code: String,
    /// 人读信息
    pub message: String,
}

impl MigrateCliError {
    pub(crate) fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.to_string(),
            message: message.into(),
        }
    }
}

impl From<super::split_governance::SplitError> for MigrateCliError {
    fn from(err: super::split_governance::SplitError) -> Self {
        Self {
            code: err.code,
            message: err.message,
        }
    }
}

impl From<super::b2_backup::B2BackupError> for MigrateCliError {
    fn from(err: super::b2_backup::B2BackupError) -> Self {
        Self {
            code: err.code,
            message: err.message,
        }
    }
}

impl From<rusqlite::Error> for MigrateCliError {
    fn from(err: rusqlite::Error) -> Self {
        Self::new(E_MIGRATE_FAILED, format!("数据库操作失败: {err}"))
    }
}

// ============================================
// 常量与输入
// ============================================

/// 迁移期写入 `repos.owner_key` 的固定键（计划未携带 owner 信息；披露见模块头）。
pub const MIGRATION_OWNER_KEY: &str = "stage2_migration";

/// 阶段 2 迁移的路径参数。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MigrateStage2Paths {
    /// 旧库（只读，Req 15.12）
    pub legacy_path: std::path::PathBuf,
    /// daemon 注册表（只读；不存在时按空输入处理，F-04 Windows 旧根可能缺失）
    pub registry_path: std::path::PathBuf,
    /// 新治理库（不存在；由 split 创建）
    pub governance_path: std::path::PathBuf,
    /// B2 基线备份输出路径（不存在；Req 18.1）
    pub b2_path: std::path::PathBuf,
}

/// 合并计划应用结果。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ApplyMergeReport {
    /// 写入/已存在的 repos 行数（按 view 去重后的 identity_key 数）
    pub repos_written: u64,
    /// 回填的存活 view 行数（主库来源 UPDATE）
    pub views_updated: u64,
    /// 别名 tombstone 行（主库来源 UPDATE）
    pub alias_tombstones_updated: u64,
    /// 终局 tombstone 行（主库来源 UPDATE）
    pub terminal_tombstones_updated: u64,
    /// 注册表来源插入的 workspaces 行（新 id，见模块头披露）
    pub registry_rows_inserted: u64,
    /// 悬空补建的 tombstone 行（Req 17.5）
    pub dangling_rows_inserted: u64,
    /// `workspace_aliases` 条目数
    pub aliases_written: u64,
    /// 计划中无对应 view 的 external repo 键数（未建 repo 行，披露见模块头）
    pub external_keys_without_view: u64,
}

/// 阶段 2 编排结果（供迁移证据落档）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MigrateStage2Report {
    /// 合并计划渲染文本（确定性，7.4；未经确认版本亦随证据保留）
    pub plan_rendered: String,
    /// split 结果（8.1）
    pub split: SplitOutcome,
    /// 合并应用统计
    pub apply: ApplyMergeReport,
    /// 8.2 校验是否全部通过
    pub verify_passed: bool,
    /// 8.2 校验摘要
    pub verify_summary: String,
    /// B2 备份结果（8.3）
    pub b2: super::b2_backup::B2BackupReport,
}

// ============================================
// daemon 停机门禁
// ============================================

/// 默认停机探针：daemon socket 文件存在即视为可能运行（fail-closed）。
///
/// UDS socket 在 daemon 正常退出时移除；崩溃残留的 socket 文件会**误报运行中**
/// （保守方向，只会阻止迁移不会误放行）。运维按 runbook 先确认进程清单再清理
/// 残留 socket（与陈旧 `.git/index.lock` 同纪律）。
pub fn ensure_daemon_stopped(socket_path: &Path) -> Result<(), MigrateCliError> {
    if socket_path.exists() {
        return Err(MigrateCliError::new(
            E_DAEMON_RUNNING,
            format!(
                "daemon socket 存在，视为可能运行中，拒绝迁移: {}",
                socket_path.display()
            ),
        ));
    }
    Ok(())
}

// ============================================
// 合并输入收集（只读）
// ============================================

/// 合并输入：遗留行清单 + 治理引用计数。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MergeInputs {
    /// 主库 + 注册表的遗留行（7.3 输入）
    pub rows: Vec<LegacyWorkspaceRow>,
    /// 治理引用计数与悬空 id（7.3 输入）
    pub refs: GovernanceReferences,
}

/// 收集合并输入（全部只读）：主库 `workspaces` + 注册表 `daemon_workspaces`
/// + 旧库治理表中 `workspace_id` 列的引用计数。
///
/// 计数只来自旧库治理表（治理外键只指向主库 id 空间）；悬空 id = 被引用但
/// 两张来源表都不存在的 id（M-09）。
pub fn collect_merge_inputs(
    legacy_path: &Path,
    registry_path: &Path,
) -> Result<MergeInputs, MigrateCliError> {
    let ro = OpenFlags::SQLITE_OPEN_READ_ONLY
        | OpenFlags::SQLITE_OPEN_URI
        | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let legacy = Connection::open_with_flags(legacy_path, ro)?;

    let mut rows = Vec::new();
    {
        let mut stmt = legacy.prepare("SELECT id, root_path FROM workspaces ORDER BY id")?;
        let it = stmt.query_map([], |r| {
            Ok(LegacyWorkspaceRow {
                id: r.get(0)?,
                source: LegacySource::MainDbWorkspaces,
                raw_root: r.get(1)?,
                recorded_cwd: None,
                // 旧主库 workspaces 无 owner 列：留空（repos owner_key 用迁移常量）
                owner_key: String::new(),
            })
        })?;
        for row in it {
            rows.push(row?);
        }
    }

    // 注册表行（文件缺失 → 空输入；文件存在但缺表 → fail-closed）
    if registry_path.exists() {
        let reg = Connection::open_with_flags(registry_path, ro)?;
        let has_table: i64 = reg.query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='daemon_workspaces'",
            [],
            |r| r.get(0),
        )?;
        if has_table == 0 {
            return Err(MigrateCliError::new(
                E_MIGRATE_FAILED,
                format!(
                    "注册表 {} 缺少 daemon_workspaces 表（形态漂移，fail-closed）",
                    registry_path.display()
                ),
            ));
        }
        let mut stmt = reg.prepare(
            "SELECT workspace_id, client_view_root, host_real_root, owner_uid
             FROM daemon_workspaces ORDER BY workspace_id",
        )?;
        let it = stmt.query_map([], |r| {
            let id: i64 = r.get(0)?;
            let view_root: String = r.get(1)?;
            let real_root: String = r.get(2)?;
            let owner_uid: i64 = r.get(3)?;
            Ok(LegacyWorkspaceRow {
                id,
                source: LegacySource::DaemonRegistry,
                // 注册根取 client_view_root（remote 优先，F-05），为空时退回宿主根
                raw_root: if view_root.trim().is_empty() {
                    real_root
                } else {
                    view_root
                },
                recorded_cwd: None,
                owner_key: owner_uid.to_string(),
            })
        })?;
        for row in it {
            rows.push(row?);
        }
    }

    // 治理引用计数：旧库中含 `workspace_id` 列的表逐表累加（F-08 的 28 张表）
    //
    // 生产旧库存在 SQLite 动态类型混用（2026-12-04 生产首跑实测）：
    // - `task_events.workspace_id` 声明 TEXT，值含 "1"/"1707"/"ws-cli"/空串；
    // - `workspace_principal_grants.workspace_id` 声明 INTEGER，但混入
    //   `c:\git_work\callwarden`、`ws_ext936` 等历史文本。
    // 因此按动态类型读取：Integer / 整值 Real / 可解析为 i64 的 Text 计入引用数；
    // 其余（历史 instance id、root 路径、空串）不指向 `workspaces.id`，忽略并汇总
    // 告警，不阻断 bootstrap。
    let mut counts: BTreeMap<i64, u64> = BTreeMap::new();
    let mut ignored_refs: u64 = 0;
    let mut ignored_samples: BTreeSet<String> = BTreeSet::new();
    let tables: Vec<String> = {
        let mut stmt = legacy.prepare(
            "SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%'",
        )?;
        let it = stmt.query_map([], |r| r.get::<_, String>(0))?;
        it.collect::<Result<Vec<_>, _>>()?
    };
    for table in &tables {
        let cols: Vec<String> = {
            let mut stmt = legacy.prepare(&format!("PRAGMA table_info({})", quote_ident(table)))?;
            let it = stmt.query_map([], |r| r.get::<_, String>(1))?;
            it.collect::<Result<Vec<_>, _>>()?
        };
        if !cols.iter().any(|c| c == "workspace_id") {
            continue;
        }
        let mut stmt = legacy.prepare(&format!(
            "SELECT workspace_id, COUNT(*) FROM {} WHERE workspace_id IS NOT NULL GROUP BY workspace_id",
            quote_ident(table)
        ))?;
        let it = stmt.query_map([], |r| {
            Ok((r.get::<_, rusqlite::types::Value>(0)?, r.get::<_, i64>(1)?))
        })?;
        for row in it {
            let (raw, n) = row?;
            let n = n.max(0) as u64;
            let sample = match &raw {
                rusqlite::types::Value::Text(text) => Some(text.trim().to_string()),
                _ => None,
            };
            let resolved = match raw {
                rusqlite::types::Value::Integer(i) => Some(i),
                rusqlite::types::Value::Real(f) if f.fract() == 0.0 => Some(f as i64),
                rusqlite::types::Value::Text(text) => text.trim().parse::<i64>().ok(),
                _ => None,
            };
            match resolved {
                Some(id) => *counts.entry(id).or_insert(0) += n,
                None => {
                    ignored_refs += n;
                    if ignored_samples.len() < 8 {
                        if let Some(sample) = sample.filter(|s| !s.is_empty()) {
                            ignored_samples.insert(sample);
                        }
                    }
                }
            }
        }
    }
    if ignored_refs > 0 {
        eprintln!(
            "[migration][WARN] 治理表 workspace_id 含非整数引用 {ignored_refs} 行\
             （历史 instance id / root 路径 / 空串），已忽略且不计入合并引用计数；样例={ignored_samples:?}"
        );
    }

    // 悬空 id：被引用但两源都不存在（M-09）
    let known: BTreeSet<i64> = rows.iter().map(|r| r.id).collect();
    let dangling_ids: BTreeSet<i64> = counts
        .keys()
        .filter(|id| !known.contains(id))
        .copied()
        .collect();

    Ok(MergeInputs {
        rows,
        refs: GovernanceReferences {
            counts,
            dangling_ids,
        },
    })
}

fn quote_ident(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

// ============================================
// 合并计划应用（写 governance.db）
// ============================================

/// final id 映射键：来源（0=主库 / 1=注册表 / 2=悬空自指）+ 旧 id。
type FinalKey = (i8, i64);

fn key_of(source: Option<LegacySource>, id: i64) -> FinalKey {
    match source {
        None => (2, id),
        Some(LegacySource::MainDbWorkspaces) => (0, id),
        Some(LegacySource::DaemonRegistry) => (1, id),
    }
}

/// 应用合并计划到治理库（Req 17.4-17.11 的执行半边；确认门由编排层先过）。
///
/// 单事务；任一步失败整体回滚。写序：repos → 存活行 → 别名 tombstone →
/// 终局 tombstone/悬空补建 → `workspace_aliases` → active 唯一索引重建
/// （8.1 迁移路径把索引延后至此，见 split_governance.rs 注释）。
pub fn apply_merge_plan(
    conn: &Connection,
    plan: &MergePlan,
    refs: &GovernanceReferences,
) -> Result<ApplyMergeReport, MigrateCliError> {
    // Req 17.1 自查：未映射引用 fail-closed（渲染层已标注，执行层拒绝）
    let unmapped = plan.unmapped_referenced_ids(refs);
    if !unmapped.is_empty() {
        return Err(MigrateCliError::new(
            E_MERGE_UNMAPPED_REFS,
            format!(
                "治理引用 id 未映射到任何桶，需人工核对后重建计划: {}",
                unmapped
                    .iter()
                    .map(|i| i.to_string())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        ));
    }

    conn.execute_batch("PRAGMA foreign_keys = OFF;")?;
    conn.execute_batch("BEGIN IMMEDIATE;")?;
    let mut report = ApplyMergeReport::default();
    match apply_inner(conn, plan, &mut report) {
        Ok(()) => {
            conn.execute_batch("COMMIT;")
                .map_err(|err| MigrateCliError::new(E_MERGE_FAILED, format!("提交失败: {err}")))?;
            Ok(report)
        }
        Err(err) => {
            let _ = conn.execute_batch("ROLLBACK;");
            Err(err)
        }
    }
}

fn apply_inner(
    conn: &Connection,
    plan: &MergePlan,
    report: &mut ApplyMergeReport,
) -> Result<(), MigrateCliError> {
    let now = now_unix_secs() as f64;

    // 主库既有行快照：id → (root_path, is_active)（display_root/别名 raw_root 用）
    let mut existing: BTreeMap<i64, (String, i64)> = BTreeMap::new();
    {
        let mut stmt = conn.prepare("SELECT id, root_path, is_active FROM workspaces")?;
        let it = stmt.query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
            ))
        })?;
        for row in it {
            let (id, root, active) = row?;
            existing.insert(id, (root, active));
        }
    }

    // 新 id 分配起点：现有 max(id) 与计划内注册表/悬空 id 最大值之后顺延
    let mut next_id = existing.keys().copied().next_back().unwrap_or(0);
    for t in &plan.tombstones {
        next_id = next_id.max(t.id);
    }
    for view in &plan.views {
        for m in &view.members {
            if m.source == LegacySource::DaemonRegistry {
                next_id = next_id.max(m.id);
            }
        }
    }
    next_id += 1;

    // ---- repos upsert（先于 workspaces 引用）----
    let mut repo_ids: BTreeMap<String, i64> = BTreeMap::new();
    for view in &plan.views {
        let key = view.repo_identity_key.clone();
        if repo_ids.contains_key(&key) {
            continue;
        }
        conn.execute(
            "INSERT INTO repos (kind, identity_key, owner_key, data_class, status, created_at)
             VALUES (?1, ?2, ?3, ?4, 'active', ?5)
             ON CONFLICT(owner_key, identity_key) DO NOTHING",
            rusqlite::params![
                view.repo_kind,
                key,
                MIGRATION_OWNER_KEY,
                view.repo_data_class,
                now
            ],
        )
        .map_err(|err| MigrateCliError::new(E_MERGE_FAILED, format!("写 repos 失败: {err}")))?;
        let repo_id: i64 = conn.query_row(
            "SELECT repo_id FROM repos WHERE owner_key = ?1 AND identity_key = ?2",
            rusqlite::params![MIGRATION_OWNER_KEY, key],
            |r| r.get(0),
        )?;
        repo_ids.insert(key, repo_id);
        report.repos_written += 1;
    }
    // external repo 键无对应 view：不建行（kind 未知，披露见模块头）
    let view_repo_keys: BTreeSet<&str> = plan
        .views
        .iter()
        .map(|v| v.repo_identity_key.as_str())
        .collect();
    report.external_keys_without_view = plan
        .external_repo_identity_keys
        .iter()
        .filter(|k| !view_repo_keys.contains(k.as_str()))
        .count() as u64;

    let mut final_ids: BTreeMap<FinalKey, i64> = BTreeMap::new();

    // ---- 存活 view 行 ----
    for view in &plan.views {
        let repo_id = repo_ids[view.repo_identity_key.as_str()];
        let kind = if view.scope_prefix.is_empty() {
            "checkout"
        } else {
            "scoped_view"
        };
        match view.survivor_source {
            LegacySource::MainDbWorkspaces => {
                let (root_path, is_active) =
                    existing.get(&view.survivor_id).cloned().ok_or_else(|| {
                        MigrateCliError::new(
                            E_MERGE_FAILED,
                            format!(
                                "存活行 #{} 不在主库 workspaces（计划与库不一致）",
                                view.survivor_id
                            ),
                        )
                    })?;
                let status = if is_active == 1 { "active" } else { "archived" };
                conn.execute(
                    "UPDATE workspaces SET repo_id = ?1, canonical_root = ?2, scope_prefix = ?3,
                     display_root = ?4, kind = ?5, status = ?6 WHERE id = ?7",
                    rusqlite::params![
                        repo_id,
                        view.canonical_root,
                        view.scope_prefix,
                        root_path,
                        kind,
                        status,
                        view.survivor_id
                    ],
                )
                .map_err(|err| {
                    MigrateCliError::new(E_MERGE_FAILED, format!("回填存活行失败: {err}"))
                })?;
                report.views_updated += 1;
                final_ids.insert(
                    key_of(Some(view.survivor_source), view.survivor_id),
                    view.survivor_id,
                );
            }
            LegacySource::DaemonRegistry => {
                let raw_root = view
                    .members
                    .iter()
                    .find(|m| m.id == view.survivor_id && m.source == LegacySource::DaemonRegistry)
                    .map(|m| m.raw_root.clone())
                    .unwrap_or_default();
                let id = next_id;
                next_id += 1;
                conn.execute(
                    "INSERT INTO workspaces (id, name, root_path, created_at, repo_id,
                     canonical_root, scope_prefix, display_root, kind, status)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 'active')",
                    rusqlite::params![
                        id,
                        format!("registry#{}", view.survivor_id),
                        raw_root,
                        now,
                        repo_id,
                        view.canonical_root,
                        view.scope_prefix,
                        raw_root,
                        kind
                    ],
                )
                .map_err(|err| {
                    MigrateCliError::new(E_MERGE_FAILED, format!("插入注册表存活行失败: {err}"))
                })?;
                report.registry_rows_inserted += 1;
                final_ids.insert(key_of(Some(view.survivor_source), view.survivor_id), id);
            }
        }
    }

    // ---- 别名 tombstone 行（view 非存活成员）----
    for view in &plan.views {
        let survivor_final = final_ids[&key_of(Some(view.survivor_source), view.survivor_id)];
        for m in &view.members {
            if m.id == view.survivor_id && m.source == view.survivor_source {
                continue;
            }
            match m.source {
                LegacySource::MainDbWorkspaces => {
                    let root_path = existing
                        .get(&m.id)
                        .map(|(root, _)| root.clone())
                        .unwrap_or_default();
                    conn.execute(
                        "UPDATE workspaces SET kind = 'tombstone', status = 'tombstone',
                         alias_of = ?1, canonical_root = ?2, scope_prefix = ?3, display_root = ?4
                         WHERE id = ?5",
                        rusqlite::params![
                            survivor_final,
                            view.canonical_root,
                            view.scope_prefix,
                            root_path,
                            m.id
                        ],
                    )
                    .map_err(|err| {
                        MigrateCliError::new(E_MERGE_FAILED, format!("别名 tombstone 失败: {err}"))
                    })?;
                    report.alias_tombstones_updated += 1;
                    final_ids.insert(key_of(Some(m.source), m.id), m.id);
                }
                LegacySource::DaemonRegistry => {
                    let id = next_id;
                    next_id += 1;
                    conn.execute(
                        "INSERT INTO workspaces (id, name, root_path, created_at,
                         canonical_root, scope_prefix, display_root, kind, status, alias_of)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'tombstone', 'tombstone', ?8)",
                        rusqlite::params![
                            id,
                            format!("registry#{}", m.id),
                            m.raw_root,
                            now,
                            view.canonical_root,
                            view.scope_prefix,
                            m.raw_root,
                            survivor_final
                        ],
                    )
                    .map_err(|err| {
                        MigrateCliError::new(E_MERGE_FAILED, format!("插入注册表别名行失败: {err}"))
                    })?;
                    report.registry_rows_inserted += 1;
                    final_ids.insert(key_of(Some(m.source), m.id), id);
                }
            }
        }
    }

    // ---- 终局 tombstone（dangling 的 source 为 None 排最前）----
    for t in &plan.tombstones {
        match t.source {
            None => {
                // 悬空补建（Req 17.5）：id 即被引用 id（两源都无该行，无冲突）
                conn.execute(
                    "INSERT INTO workspaces (id, name, root_path, created_at,
                     canonical_root, scope_prefix, display_root, kind, status)
                     VALUES (?1, ?2, '', ?3, '', '', '', 'tombstone', 'tombstone')",
                    rusqlite::params![t.id, format!("dangling#{}", t.id), now],
                )
                .map_err(|err| {
                    MigrateCliError::new(E_MERGE_FAILED, format!("悬空补建失败: {err}"))
                })?;
                report.dangling_rows_inserted += 1;
                final_ids.insert(key_of(t.source, t.id), t.id);
            }
            Some(LegacySource::MainDbWorkspaces) => {
                let root_path = existing
                    .get(&t.id)
                    .map(|(root, _)| root.clone())
                    .unwrap_or_default();
                match &t.canonical_root {
                    Some(canonical) => {
                        conn.execute(
                            "UPDATE workspaces SET kind = 'tombstone', status = 'tombstone',
                             canonical_root = ?1, scope_prefix = '', display_root = ?2 WHERE id = ?3",
                            rusqlite::params![canonical, root_path, t.id],
                        )
                        .map_err(|err| MigrateCliError::new(E_MERGE_FAILED, format!("终局 tombstone 失败: {err}")))?;
                    }
                    None => {
                        // relative_path：canonical 未知，仅标记 tombstone（canonical_root 保持空）
                        conn.execute(
                            "UPDATE workspaces SET kind = 'tombstone', status = 'tombstone',
                             scope_prefix = '', display_root = ?1 WHERE id = ?2",
                            rusqlite::params![root_path, t.id],
                        )
                        .map_err(|err| {
                            MigrateCliError::new(
                                E_MERGE_FAILED,
                                format!("终局 tombstone 失败: {err}"),
                            )
                        })?;
                    }
                }
                report.terminal_tombstones_updated += 1;
                final_ids.insert(key_of(t.source, t.id), t.id);
            }
            Some(LegacySource::DaemonRegistry) => {
                let canonical = t.canonical_root.clone().unwrap_or_default();
                let id = next_id;
                next_id += 1;
                conn.execute(
                    "INSERT INTO workspaces (id, name, root_path, created_at,
                     canonical_root, scope_prefix, display_root, kind, status)
                     VALUES (?1, ?2, ?3, ?4, ?5, '', ?6, 'tombstone', 'tombstone')",
                    rusqlite::params![
                        id,
                        format!("registry#{}", t.id),
                        canonical,
                        now,
                        canonical,
                        canonical
                    ],
                )
                .map_err(|err| {
                    MigrateCliError::new(
                        E_MERGE_FAILED,
                        format!("插入注册表终局 tombstone 失败: {err}"),
                    )
                })?;
                report.registry_rows_inserted += 1;
                final_ids.insert(key_of(t.source, t.id), id);
            }
        }
    }

    // ---- workspace_aliases 条目 ----
    // 视图别名（非存活成员）：workspace_id = 存活行 final id，legacy_key = 旧 id
    for view in &plan.views {
        let survivor_final = final_ids[&key_of(Some(view.survivor_source), view.survivor_id)];
        for m in &view.members {
            if m.id == view.survivor_id && m.source == view.survivor_source {
                continue;
            }
            conn.execute(
                "INSERT INTO workspace_aliases
                 (workspace_id, legacy_source, legacy_key, raw_root, reason, migrated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                rusqlite::params![
                    survivor_final,
                    m.source.as_str(),
                    m.id.to_string(),
                    m.raw_root,
                    m.alias_reason.as_str(),
                    now
                ],
            )
            .map_err(|err| MigrateCliError::new(E_MERGE_FAILED, format!("写别名失败: {err}")))?;
            report.aliases_written += 1;
        }
    }
    // 终局 tombstone：reason 只能落在 workspace_aliases（workspaces 无 reason 列）
    for t in &plan.tombstones {
        let (legacy_source, legacy_key, raw_root) = match t.source {
            None => ("main_db_workspaces", t.id.to_string(), String::new()),
            Some(LegacySource::MainDbWorkspaces) => (
                "main_db_workspaces",
                t.id.to_string(),
                existing
                    .get(&t.id)
                    .map(|(root, _)| root.clone())
                    .unwrap_or_default(),
            ),
            Some(LegacySource::DaemonRegistry) => (
                "daemon_registry",
                t.id.to_string(),
                t.canonical_root.clone().unwrap_or_default(),
            ),
        };
        let ws_id = final_ids[&key_of(t.source, t.id)];
        conn.execute(
            "INSERT INTO workspace_aliases
             (workspace_id, legacy_source, legacy_key, raw_root, reason, migrated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            rusqlite::params![
                ws_id,
                legacy_source,
                legacy_key,
                raw_root,
                t.reason.as_str(),
                now
            ],
        )
        .map_err(|err| {
            MigrateCliError::new(E_MERGE_FAILED, format!("写 tombstone 别名失败: {err}"))
        })?;
        report.aliases_written += 1;
    }

    // ---- active 行部分唯一索引重建（Req 10.9；8.1 延后至此）----
    create_workspaces_active_unique_index(conn).map_err(|err| {
        MigrateCliError::new(E_MERGE_FAILED, format!("重建 active 唯一索引失败: {err}"))
    })?;

    Ok(())
}

// ============================================
// 编排入口
// ============================================

/// 阶段 2 迁移编排（生产环境：真实 FS/git 探测，见模块头编排序）。
pub fn run_migrate_stage2(
    paths: &MigrateStage2Paths,
    confirmation: &PlanConfirmation,
    daemon_probe: &dyn Fn() -> Result<(), String>,
) -> Result<MigrateStage2Report, MigrateCliError> {
    let data_root = default_data_root();
    let policy = EligibilityPolicy::from_env(&data_root.to_string_lossy());
    let env = MergeEnvironment::production(&policy);
    run_migrate_stage2_with_env(paths, confirmation, daemon_probe, &env)
}

/// 阶段 2 迁移编排（环境注入版，测试用固定探测；编排序见模块头）。
pub fn run_migrate_stage2_with_env(
    paths: &MigrateStage2Paths,
    confirmation: &PlanConfirmation,
    daemon_probe: &dyn Fn() -> Result<(), String>,
    env: &MergeEnvironment<'_>,
) -> Result<MigrateStage2Report, MigrateCliError> {
    // 1. daemon 停机门禁（Req 15.12）
    daemon_probe().map_err(|m| MigrateCliError::new(E_DAEMON_RUNNING, m))?;

    // 2-3. 输入（只读）→ 计划（纯函数）→ 渲染（确定性）
    let inputs = collect_merge_inputs(&paths.legacy_path, &paths.registry_path)?;
    let plan = dedupe_legacy_workspaces(&inputs.rows, &inputs.refs, env);
    let rendered = render_merge_plan(&plan, &inputs.refs);

    // 4. 治理引用映射自查（Req 17.1）
    let unmapped = plan.unmapped_referenced_ids(&inputs.refs);
    if !unmapped.is_empty() {
        return Err(MigrateCliError::new(
            E_MERGE_UNMAPPED_REFS,
            format!(
                "治理引用 id 未映射到任何桶，需人工核对后重建计划: {}",
                unmapped
                    .iter()
                    .map(|i| i.to_string())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        ));
    }

    // 5. 确认门（Req 17.12；确认发生在计划呈现之后——先跑一次只读拿到渲染文本，
    //    用户确认后再以 Confirmed 进入本函数执行写路径）
    require_confirmation(confirmation).map_err(|_| {
        MigrateCliError::new(
            super::plan_report::E_PLAN_NOT_CONFIRMED,
            "迁移计划未经用户确认，禁止执行（Requirement 17.12）",
        )
    })?;

    // 6. split（8.1：旧库 ro attach，G 层复制）
    let authority = AuthorityService::new(&paths.governance_path);
    let split = split_governance(&paths.legacy_path, &paths.governance_path, &authority)?;

    // 7. 应用合并计划（单事务；连接随语句块结束关闭）
    let apply = {
        let conn = Connection::open(&paths.governance_path)?;
        apply_merge_plan(&conn, &plan, &inputs.refs)
    }?;

    // 8. 校验（8.2；失败清理部分生成的目标文件）
    let verify = verify_governance_migration_checked(&paths.legacy_path, &paths.governance_path)?;
    if !verify.passed {
        return Err(MigrateCliError::new(
            E_MIGRATE_FAILED,
            format!(
                "迁移校验未通过（Req 16.7，不切换配置）: {}",
                verify.summary()
            ),
        ));
    }

    // 9. B2 基线备份（8.3；Req 18.1）
    let b2 = create_b2_backup(&paths.governance_path, &paths.b2_path)?;

    Ok(MigrateStage2Report {
        plan_rendered: rendered,
        split,
        apply,
        verify_passed: verify.passed,
        verify_summary: verify.summary(),
        b2,
    })
}

// ============================================
// 子命令面
// ============================================

/// 迁移/回滚子命令（入口面；transport 接线见模块头「接线说明」）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MigrationCommand {
    /// 阶段 2 正向迁移（确认信息随命令携带，Req 17.12）
    MigrateStage2 {
        /// 路径参数
        paths: MigrateStage2Paths,
        /// 确认人（用户标识 / 会话身份）
        confirmed_by: String,
        /// 确认说明
        note: String,
    },
    /// 回滚（窗口内增量导回 + 配置指回旧库；Req 18.3-18.11）
    Rollback {
        /// 回滚原因（记录进回滚证据）
        reason: String,
    },
}

/// 派发迁移/回滚子命令。回滚 fail-closed 预留（见模块头），不伪造语义。
pub fn dispatch_migration_command(
    cmd: &MigrationCommand,
    daemon_probe: &dyn Fn() -> Result<(), String>,
) -> Result<MigrateStage2Report, MigrateCliError> {
    match cmd {
        MigrationCommand::MigrateStage2 {
            paths,
            confirmed_by,
            note,
        } => run_migrate_stage2(
            paths,
            &PlanConfirmation::Confirmed {
                confirmed_by: confirmed_by.clone(),
                note: note.clone(),
            },
            daemon_probe,
        ),
        MigrationCommand::Rollback { reason } => Err(MigrateCliError::new(
            E_ROLLBACK_UNAVAILABLE,
            format!(
                "回滚增量模块未交付（tasks.md 10.1-10.3，任务 T-1796109870881-4f757208），\
                 本入口 fail-closed 预留，不执行任何回滚动作: {reason}"
            ),
        )),
    }
}

// ============================================
// 测试
// ============================================

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::params;
    use std::collections::HashMap;
    use std::path::PathBuf;
    use tempfile::TempDir;

    /// 构建旧库 fixture（G 层子集 + K/H/O 各一 + workspaces + 绑定引用）。
    fn make_legacy(dir: &TempDir) -> PathBuf {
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
             CREATE TABLE task_workspace_bindings (
                 binding_id INTEGER PRIMARY KEY,
                 task_id TEXT NOT NULL,
                 workspace_id INTEGER
             );
             CREATE TABLE symbols (symbol_id INTEGER PRIMARY KEY, name TEXT NOT NULL);
             CREATE TABLE defect_patterns (pattern_id INTEGER PRIMARY KEY, pattern TEXT);
             CREATE TABLE token_savings_ledger (id INTEGER PRIMARY KEY, tokens INTEGER);",
        )
        .unwrap();
        conn.execute(
            "INSERT INTO workspaces (id, name, root_path, created_at, is_active)
             VALUES (1, 'main', 'C:/repo/main', 1.0, 1),
                    (2, 'alias', 'C:/repo/main', 2.0, 1),
                    (3, 'res', 'C:/temp/x_ws', 3.0, 1)",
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
        // 治理引用：ws1×5、ws2×2、ws3×3、ws99×1（99 两源都不存在 → 悬空）
        for (binding, ws) in [
            (1, 1),
            (2, 1),
            (3, 1),
            (4, 1),
            (5, 1),
            (6, 2),
            (7, 2),
            (8, 3),
            (9, 3),
            (10, 3),
            (11, 99),
        ] {
            conn.execute(
                "INSERT INTO task_workspace_bindings (binding_id, task_id, workspace_id) VALUES (?1, 'T-1', ?2)",
                params![binding, ws],
            )
            .unwrap();
        }
        conn.execute("INSERT INTO symbols VALUES (1, 'foo')", [])
            .unwrap();
        conn.execute("INSERT INTO defect_patterns VALUES (1, 'null-deref')", [])
            .unwrap();
        conn.execute("INSERT INTO token_savings_ledger VALUES (1, 100)", [])
            .unwrap();
        conn.close().unwrap();
        path
    }

    /// 构建注册表 fixture（daemon_workspaces 三行）。
    fn make_registry(dir: &TempDir) -> PathBuf {
        let path = dir.path().join("registry.db");
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch(
            "CREATE TABLE daemon_workspaces (
                 workspace_id INTEGER PRIMARY KEY AUTOINCREMENT,
                 workspace_instance_id TEXT NOT NULL UNIQUE,
                 snapshot_id TEXT,
                 owner_uid INTEGER NOT NULL,
                 git_remote_url TEXT DEFAULT '',
                 git_head_commit_sha TEXT DEFAULT '',
                 client_view_root TEXT NOT NULL,
                 host_real_root TEXT NOT NULL,
                 toolchain_fingerprint TEXT DEFAULT '',
                 registered_at REAL NOT NULL,
                 last_active_at REAL NOT NULL,
                 status TEXT DEFAULT 'active'
             );",
        )
        .unwrap();
        for (id, view_root, real_root) in [
            (1, "C:/repo/main", "C:/repo/main"),
            (7, "C:/temp/x_ws", "C:/temp/x_ws"),
            (8, "C:/repo/other", "C:/repo/other"),
        ] {
            conn.execute(
                "INSERT INTO daemon_workspaces
                 (workspace_id, workspace_instance_id, owner_uid, client_view_root, host_real_root,
                  registered_at, last_active_at)
                 VALUES (?1, ?2, 1000, ?3, ?4, 1.0, 1.0)",
                params![id, format!("inst-{id}"), view_root, real_root],
            )
            .unwrap();
        }
        conn.close().unwrap();
        path
    }

    /// 测试环境：规范化恒等、存在性/身份探测按 fixture 表驱动。
    /// 宏展开为**绑定语句**（不是表达式），policy 与闭包位于调用方作用域，
    /// 借用生命周期覆盖整个测试函数（E0521/E0597 规避）。
    macro_rules! make_env {
        ($env_ident:ident) => {
            let policy = EligibilityPolicy {
                temp_dirs: vec!["C:/temp".to_string()],
                program_dirs: vec![],
                data_root: "C:/data_root".to_string(),
            };
            let identify_map: HashMap<String, String> = HashMap::from([
                ("C:/repo/main".to_string(), "git-main".to_string()),
                ("C:/repo/other".to_string(), "git-other".to_string()),
            ]);
            let canon = move |s: &str| {
                Ok::<String, crate::daemon::identity::path_canon::PathError>(s.to_string())
            };
            let exists_fn =
                move |root: &str| matches!(root, "C:/repo/main" | "C:/repo/other" | "C:/temp/x_ws");
            let identify_fn = move |root: &str| match identify_map.get(root) {
                Some(key) => Ok(crate::daemon::identity::git_probe::RepoIdentity {
                    kind: crate::daemon::identity::git_probe::RepoKind::Git,
                    identity_key: key.clone(),
                    toplevel: Some(root.to_string()),
                    common_dir: Some(format!("{root}/.git")),
                    git_dir: Some(format!("{root}/.git")),
                    superproject: None,
                    head_commit: None,
                    head_ref: None,
                    hash_algo: None,
                    origin_key: None,
                }),
                None => Err(crate::daemon::identity::path_canon::PathError::new(
                    "E_TEST_PROBE",
                    "fixture",
                )),
            };
            #[allow(unused_variables)]
            let $env_ident = MergeEnvironment {
                policy: &policy,
                canonicalize: &canon,
                exists: &exists_fn,
                identify: &identify_fn,
            };
        };
    }

    fn paths_of(dir: &TempDir) -> MigrateStage2Paths {
        MigrateStage2Paths {
            legacy_path: dir.path().join("legacy.db"),
            registry_path: dir.path().join("registry.db"),
            governance_path: dir.path().join("governance.db"),
            b2_path: dir.path().join("b2.db"),
        }
    }

    fn confirmed() -> PlanConfirmation {
        PlanConfirmation::Confirmed {
            confirmed_by: "test-user".to_string(),
            note: "按呈现计划执行".to_string(),
        }
    }

    fn ok_probe() -> impl Fn() -> Result<(), String> {
        || Ok(())
    }

    #[test]
    fn test_stage2_end_to_end() {
        let dir = TempDir::new().unwrap();
        let legacy = make_legacy(&dir);
        let _registry = make_registry(&dir);
        let paths = paths_of(&dir);
        make_env!(merge_env);

        let report = run_migrate_stage2_with_env(&paths, &confirmed(), &ok_probe(), &merge_env)
            .expect("编排应成功");

        // 计划渲染与确认信息在报告中
        assert!(report.plan_rendered.contains("view #1"));
        assert!(report.plan_rendered.contains("test_residue x2"));
        assert!(report.plan_rendered.contains("dangling_reference x1"));
        assert!(report.verify_passed);
        assert!(paths.b2_path.exists());
        assert!(!report.b2.sha256.is_empty());

        // 合并应用统计
        let a = &report.apply;
        assert_eq!(a.repos_written, 2, "两个 repo（main/other）");
        assert_eq!(a.views_updated, 1, "主库存活行 ws1");
        assert_eq!(a.alias_tombstones_updated, 1, "主库别名行 ws2");
        assert_eq!(a.terminal_tombstones_updated, 1, "主库终局 tombstone ws3");
        assert_eq!(
            a.registry_rows_inserted, 3,
            "注册表来源三行（survivor#8/alias#1/terminal#7）"
        );
        assert_eq!(a.dangling_rows_inserted, 1);
        assert_eq!(a.aliases_written, 5, "视图别名 2 条 + 终局 tombstone 3 条");
        assert_eq!(a.external_keys_without_view, 0);

        // 治理库内容核验
        let gov = Connection::open(&paths.governance_path).unwrap();
        let (canonical, kind, status, repo_id, display): (String, String, String, i64, String) = gov
            .query_row(
                "SELECT canonical_root, kind, status, repo_id, display_root FROM workspaces WHERE id = 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .unwrap();
        assert_eq!(canonical, "C:/repo/main");
        assert_eq!((kind.as_str(), status.as_str()), ("checkout", "active"));
        assert!(repo_id > 0);
        assert_eq!(display, "C:/repo/main", "display_root 初始值取自 root_path");

        let (kind, status, alias_of): (String, String, i64) = gov
            .query_row(
                "SELECT kind, status, alias_of FROM workspaces WHERE id = 2",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!((kind.as_str(), status.as_str()), ("tombstone", "tombstone"));
        assert_eq!(alias_of, 1);

        let (kind, canonical): (String, String) = gov
            .query_row(
                "SELECT kind, canonical_root FROM workspaces WHERE id = 3",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(kind, "tombstone");
        assert_eq!(canonical, "C:/temp/x_ws");

        // 悬空补建行
        let (name, kind): (String, String) = gov
            .query_row("SELECT name, kind FROM workspaces WHERE id = 99", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .unwrap();
        assert_eq!((name.as_str(), kind.as_str()), ("dangling#99", "tombstone"));

        // 注册表来源行：新 id 顺延（max=99 → 100/101/102），legacy_key 可追溯
        let (id8, id1, id7): (i64, i64, i64) = (
            gov.query_row(
                "SELECT id FROM workspaces WHERE name = 'registry#8'",
                [],
                |r| r.get(0),
            )
            .unwrap(),
            gov.query_row(
                "SELECT id FROM workspaces WHERE name = 'registry#1'",
                [],
                |r| r.get(0),
            )
            .unwrap(),
            gov.query_row(
                "SELECT id FROM workspaces WHERE name = 'registry#7'",
                [],
                |r| r.get(0),
            )
            .unwrap(),
        );
        assert_eq!((id8, id1, id7), (100, 101, 102));
        let status8: String = gov
            .query_row("SELECT status FROM workspaces WHERE id = 100", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(status8, "active", "注册表存活 view");
        let alias_of_101: i64 = gov
            .query_row("SELECT alias_of FROM workspaces WHERE id = 101", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(alias_of_101, 1, "registry#1 别名 tombstone 指向存活行 ws1");

        // workspace_aliases：原注册表 id 保留在 legacy_key
        let aliases: Vec<(String, String, String)> = {
            let mut stmt = gov
                .prepare("SELECT legacy_source, legacy_key, reason FROM workspace_aliases ORDER BY legacy_source, legacy_key")
                .unwrap();
            let it = stmt
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
                .unwrap();
            it.collect::<Result<Vec<_>, _>>().unwrap()
        };
        assert_eq!(aliases.len(), 5);
        assert!(aliases.contains(&("daemon_registry".into(), "1".into(), "path_alias".into())));
        assert!(aliases.contains(&("daemon_registry".into(), "7".into(), "test_residue".into())));
        assert!(aliases.contains(&("main_db_workspaces".into(), "2".into(), "path_alias".into())));
        assert!(aliases.contains(&(
            "main_db_workspaces".into(),
            "3".into(),
            "test_residue".into()
        )));
        assert!(aliases.contains(&(
            "main_db_workspaces".into(),
            "99".into(),
            "dangling_reference".into()
        )));

        // active 唯一索引已重建（Req 10.9）
        let idx: i64 = gov
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='index' AND name='idx_workspaces_active_root_scope'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(idx, 1);

        // repos
        let repos: Vec<(String, String)> = {
            let mut stmt = gov
                .prepare("SELECT identity_key, data_class FROM repos ORDER BY identity_key")
                .unwrap();
            let it = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
            it.collect::<Result<Vec<_>, _>>().unwrap()
        };
        assert_eq!(
            repos,
            vec![
                ("git-main".to_string(), "production".to_string()),
                ("git-other".to_string(), "production".to_string()),
            ]
        );

        // 旧库未被改写（Req 15.12 只读）：旧 workspaces 行未被合并触碰
        let legacy_conn =
            Connection::open_with_flags(&legacy, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        let n: i64 = legacy_conn
            .query_row(
                "SELECT COUNT(*) FROM workspaces WHERE id = 2 AND root_path = 'C:/repo/main'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 1);
    }

    #[test]
    fn test_daemon_running_gate_blocks_before_any_write() {
        let dir = TempDir::new().unwrap();
        let _legacy = make_legacy(&dir);
        let _registry = make_registry(&dir);
        let paths = paths_of(&dir);
        make_env!(merge_env);
        let probe = || Err::<(), String>("daemon socket 存在".to_string());

        let err =
            run_migrate_stage2_with_env(&paths, &confirmed(), &probe, &merge_env).unwrap_err();
        assert_eq!(err.code, E_DAEMON_RUNNING);
        assert!(!paths.governance_path.exists(), "门禁失败不得创建目标库");
    }

    #[test]
    fn test_unconfirmed_gate_blocks_before_any_write() {
        let dir = TempDir::new().unwrap();
        let _legacy = make_legacy(&dir);
        let _registry = make_registry(&dir);
        let paths = paths_of(&dir);
        make_env!(merge_env);

        let err = run_migrate_stage2_with_env(
            &paths,
            &PlanConfirmation::Unconfirmed,
            &ok_probe(),
            &merge_env,
        )
        .unwrap_err();
        assert_eq!(
            err.code,
            crate::daemon::migration::plan_report::E_PLAN_NOT_CONFIRMED
        );
        assert!(!paths.governance_path.exists(), "未确认不得创建目标库");
    }

    #[test]
    fn test_apply_rejects_unmapped_refs() {
        let dir = TempDir::new().unwrap();
        let legacy = make_legacy(&dir);
        let gov_path = dir.path().join("governance.db");
        let authority = AuthorityService::new(&gov_path);
        super::super::split_governance::split_governance(&legacy, &gov_path, &authority).unwrap();

        make_env!(merge_env);
        let inputs = collect_merge_inputs(&legacy, &dir.path().join("registry.db")).unwrap();
        let plan = dedupe_legacy_workspaces(&inputs.rows, &inputs.refs, &merge_env);
        // 注入一个两源都不存在且未登记悬空的引用 id
        let mut counts = inputs.refs.counts.clone();
        counts.insert(500, 1);
        let bad_refs = GovernanceReferences {
            counts,
            dangling_ids: inputs.refs.dangling_ids.clone(),
        };
        let conn = Connection::open(&gov_path).unwrap();
        let err = apply_merge_plan(&conn, &plan, &bad_refs).unwrap_err();
        assert_eq!(err.code, E_MERGE_UNMAPPED_REFS);
        assert!(err.message.contains("500"));
        // 未写任何行
        let aliases: i64 = conn
            .query_row("SELECT COUNT(*) FROM workspace_aliases", [], |r| r.get(0))
            .unwrap();
        assert_eq!(aliases, 0);
    }

    #[test]
    fn test_rollback_entry_is_fail_closed_placeholder() {
        let cmd = MigrationCommand::Rollback {
            reason: "演练：窗口内写入导回".to_string(),
        };
        let err = dispatch_migration_command(&cmd, &ok_probe()).unwrap_err();
        assert_eq!(err.code, E_ROLLBACK_UNAVAILABLE);
        assert!(err.message.contains("T-1796109870881-4f757208"));
    }

    #[test]
    fn test_default_probe_fails_on_existing_socket() {
        let dir = TempDir::new().unwrap();
        let socket = dir.path().join("callwarden.sock");
        assert!(
            ensure_daemon_stopped(&socket).is_ok(),
            "socket 不存在 → 停机"
        );
        std::fs::write(&socket, b"").unwrap();
        let err = ensure_daemon_stopped(&socket).unwrap_err();
        assert_eq!(err.code, E_DAEMON_RUNNING);
    }

    /// 生产首跑缺陷回归（2026-12-04）：`workspace_id` 列动态类型混用。
    ///
    /// 旧库既有声明 TEXT 的 `task_events.workspace_id`（整数串 + `ws-cli` + 空串），
    /// 也有声明 INTEGER 但混入 root 路径的 `workspace_principal_grants`。
    /// 读取必须按 SQLite 动态类型兼容：可解析为 i64 的 Text 计入引用，
    /// 非整数值忽略且不报错。
    #[test]
    fn test_collect_merge_inputs_tolerates_mixed_workspace_id_types() {
        let dir = TempDir::new().unwrap();
        let legacy = make_legacy(&dir);
        {
            let conn = Connection::open(&legacy).unwrap();
            conn.execute_batch(
                "CREATE TABLE task_events (
                     event_id INTEGER PRIMARY KEY,
                     workspace_id TEXT
                 );
                 CREATE TABLE workspace_principal_grants (
                     grant_id INTEGER PRIMARY KEY,
                     workspace_id INTEGER
                 );",
            )
            .unwrap();
            // 整数串：计入 ws1（2 行）
            conn.execute_batch(
                "INSERT INTO task_events (event_id, workspace_id) VALUES
                     (1, '1'), (2, '1'), (3, 'ws-cli'), (4, ''), (5, NULL);
                 INSERT INTO workspace_principal_grants (grant_id, workspace_id) VALUES
                     (1, 2), (2, 'c:/git_work/callwarden'), (3, 3);",
            )
            .unwrap();
        }
        let registry = dir.path().join("registry.db");
        let inputs = collect_merge_inputs(&legacy, &registry).expect("混合类型不得报错");
        // 原有 5 条 + TEXT '1' 两条
        assert_eq!(inputs.refs.counts.get(&1).copied(), Some(7));
        // INTEGER 与整值路径互不干扰
        assert_eq!(inputs.refs.counts.get(&2).copied(), Some(3));
        assert_eq!(inputs.refs.counts.get(&3).copied(), Some(4));
        // 非整数文本不产生幽灵 id
        assert!(!inputs.refs.counts.contains_key(&0));
    }
}
