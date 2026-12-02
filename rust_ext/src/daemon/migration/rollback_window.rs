//! 24 小时回滚窗口管理（tasks.md 10.3 / design §8.6）
//!
//! 设计基线：`.kiro/specs/architecture-adr-convergence/design.md` §8.6：
//!
//! > 阶段 2 回滚窗口为切换后 24 小时，窗口内不暂停任务写入（已确认，§12 U-13）。
//! > 治理库切换后产生的新治理写入不能丢，回滚时先把窗口内的治理增量导回旧库，
//! > 再改回配置。窗口结束即视为阶段 2 回滚期关闭，此后不再提供回滚到旧治理库的
//! > 路径；B2 与阶段 0 备份按上条规则保留。
//!
//! Requirements 覆盖：
//! - **18.2**：窗口自配置切换（[`StageSwitchRecord::switched_at`]，config.rs 8.5
//!   写入）起 [`ROLLBACK_WINDOW_SECS`]（24 小时）；窗口内 daemon **不暂停任务写入**
//!   ——本模块只做只读窗口判定，不引入任何写锁或暂停机制，daemon 在窗口内的
//!   行为无需任何改动。
//! - **18.10**：窗口结束后不再提供回滚到旧治理库的路径
//!   （[`RollbackAvailability::Closed`] / `E_ROLLBACK_WINDOW_CLOSED`），B2 与
//!   阶段 0 备份**保留**——本模块只核验其存在（[`verify_backups_retained`]），
//!   从不删除任何备份文件。
//! - **15.11**：各阶段备份保留至下一阶段验收通过，同上只核验不删除。
//!
//! 窗口区间的语义：`[switched_at, switched_at + 24h)`，即恰好到达结束时刻
//! 即视为窗口关闭（fail-closed 边界）。

use std::path::Path;

use crate::daemon::config::StageSwitchRecord;
use crate::daemon::data_root::now_unix_secs;

// ============================================
// 常量与错误
// ============================================

/// 回滚窗口时长（秒）：24 小时（Req 18.2）。
pub const ROLLBACK_WINDOW_SECS: i64 = 24 * 60 * 60;

/// 窗口已关闭仍请求回滚（Req 18.10：不再提供回滚路径）。
pub const E_ROLLBACK_WINDOW_CLOSED: &str = "E_ROLLBACK_WINDOW_CLOSED";
/// B2 / 阶段 0 备份缺失（Req 18.10、15.11：必须保留，缺失即 fail-closed）。
pub const E_BACKUP_NOT_RETAINED: &str = "E_BACKUP_NOT_RETAINED";

/// 回滚窗口错误。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{code}: {message}")]
pub struct RollbackWindowError {
    /// 稳定错误码
    pub code: String,
    /// 人读信息
    pub message: String,
}

impl RollbackWindowError {
    fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.to_string(),
            message: message.into(),
        }
    }
}

// ============================================
// 窗口模型
// ============================================

/// 回滚窗口可用性（Req 18.2 / 18.10）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RollbackAvailability {
    /// 窗口内：可回滚（回滚前须先把窗口内治理增量导回旧库，见 10.1/10.2）
    Open {
        /// 距窗口关闭剩余秒数（> 0）
        remaining_secs: i64,
    },
    /// 窗口已关闭：不再提供回滚到旧治理库的路径；B2 与阶段 0 备份保留
    Closed,
}

/// 回滚窗口：自配置切换起 24 小时。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RollbackWindow {
    switched_at: i64,
}

impl RollbackWindow {
    /// 从阶段 2 切换记录构造（config.rs 8.5 的 switched_at，unix secs）。
    pub fn from_switch_record(record: &StageSwitchRecord) -> Self {
        Self {
            switched_at: record.switched_at,
        }
    }

    /// 从切换时刻构造（测试与证据重放用）。
    pub fn from_switched_at(switched_at: i64) -> Self {
        Self { switched_at }
    }

    /// 切换时刻（unix secs）
    pub fn switched_at(&self) -> i64 {
        self.switched_at
    }

    /// 窗口关闭时刻（unix secs）＝ 切换时刻 + 24 小时
    pub fn ends_at(&self) -> i64 {
        self.switched_at + ROLLBACK_WINDOW_SECS
    }

    /// 窗口是否开启（`now < ends_at`；恰好到达结束时刻即关闭）。
    pub fn is_open(&self, now: i64) -> bool {
        now < self.ends_at()
    }

    /// 距窗口关闭剩余秒数（窗口已关闭返回 0）。
    pub fn remaining_secs(&self, now: i64) -> i64 {
        (self.ends_at() - now).max(0)
    }

    /// 以真实时钟判定可用性。
    pub fn availability(&self) -> RollbackAvailability {
        self.availability_at(now_unix_secs())
    }

    /// 以给定时刻判定可用性（测试/证据重放注入）。
    pub fn availability_at(&self, now: i64) -> RollbackAvailability {
        if self.is_open(now) {
            RollbackAvailability::Open {
                remaining_secs: self.remaining_secs(now),
            }
        } else {
            RollbackAvailability::Closed
        }
    }

    /// 守卫：窗口内才允许回滚（Req 18.10，fail-closed）。
    ///
    /// 返回剩余秒数；窗口已关闭 → `E_ROLLBACK_WINDOW_CLOSED`。
    pub fn ensure_rollback_allowed_at(&self, now: i64) -> Result<i64, RollbackWindowError> {
        match self.availability_at(now) {
            RollbackAvailability::Open { remaining_secs } => Ok(remaining_secs),
            RollbackAvailability::Closed => Err(RollbackWindowError::new(
                E_ROLLBACK_WINDOW_CLOSED,
                format!(
                    "回滚窗口已关闭（切换于 {}，结束于 {}，当前 {}）：不再提供回滚到旧治理库的路径；B2 与阶段 0 备份保留",
                    self.switched_at,
                    self.ends_at(),
                    now
                ),
            )),
        }
    }
}

// ============================================
// 备份保留核验（Req 18.10、15.11）
// ============================================

/// 必须保留的备份文件清单（Req 18.10：B2 与阶段 0 备份；Req 15.11：
/// 各阶段备份保留至下一阶段验收通过）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequiredBackups<'a> {
    /// B2 增量基线备份（8.3）
    pub b2_path: &'a Path,
    /// 阶段 0 备份（S1 基线备份）
    pub stage0_backup_path: &'a Path,
    /// 阶段 2 导入前备份（10.2 生成；存在才核验——导入未发生时为 None）
    pub pre_import_backup_path: Option<&'a Path>,
}

/// 备份保留核验结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupRetentionReport {
    /// B2 存在
    pub b2_present: bool,
    /// 阶段 0 备份存在
    pub stage0_present: bool,
    /// 导入前备份存在（None = 未纳入核验）
    pub pre_import_present: Option<bool>,
    /// 全部在位
    pub all_retained: bool,
}

impl BackupRetentionReport {
    /// 人读汇总（回滚证据用）
    pub fn summary(&self) -> String {
        format!(
            "备份保留：B2 {}，阶段 0 {}，导入前 {}",
            self.b2_present,
            self.stage0_present,
            self.pre_import_present
                .map(|p| if p { "在位" } else { "缺失" }.to_string())
                .unwrap_or_else(|| "未核验".to_string())
        )
    }
}

/// 核验备份保留（Req 18.10、15.11）：只读检查，从不删除文件。
///
/// 任一必需备份缺失 → `E_BACKUP_NOT_RETAINED`（fail-closed：保留承诺被破坏
/// 必须显式暴露，不得静默）。
pub fn verify_backups_retained(
    required: &RequiredBackups<'_>,
) -> Result<BackupRetentionReport, RollbackWindowError> {
    let b2_present = required.b2_path.exists();
    let stage0_present = required.stage0_backup_path.exists();
    let pre_import_present = required.pre_import_backup_path.map(|p| p.exists());
    let report = BackupRetentionReport {
        b2_present,
        stage0_present,
        pre_import_present,
        all_retained: b2_present && stage0_present && pre_import_present.unwrap_or(true),
    };
    if !report.all_retained {
        let missing = [
            (!b2_present).then(|| format!("B2 ({})", required.b2_path.display())),
            (!stage0_present)
                .then(|| format!("阶段 0 ({})", required.stage0_backup_path.display())),
            pre_import_present
                .map(|p| {
                    (!p).then(|| {
                        format!(
                            "导入前备份 ({})",
                            required
                                .pre_import_backup_path
                                .map(|x| x.display())
                                .unwrap()
                        )
                    })
                })
                .flatten(),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join("、");
        return Err(RollbackWindowError::new(
            E_BACKUP_NOT_RETAINED,
            format!("必需备份缺失（Req 18.10/15.11 保留承诺被破坏）：{missing}"),
        ));
    }
    Ok(report)
}

// ============================================
// 单元测试
// ============================================

#[cfg(test)]
mod tests {
    use super::*;

    /// 窗口时长恒为 24 小时
    #[test]
    fn window_is_exactly_24_hours() {
        let window = RollbackWindow::from_switched_at(1_000_000);
        assert_eq!(window.ends_at(), 1_000_000 + 86_400);
        assert_eq!(ROLLBACK_WINDOW_SECS, 86_400);
    }

    /// 从切换记录构造（config.rs 8.5 的 switched_at）
    #[test]
    fn builds_from_switch_record() {
        let record = StageSwitchRecord {
            original_task_db_path: std::path::PathBuf::from("C:/legacy/callwarden.db"),
            original_codegraph_db_path_template: String::from("C:/legacy/codegraph-{{id}}.db"),
            original_toolchain_db_path: std::path::PathBuf::from("C:/legacy/toolchain.db"),
            governance_db_path: std::path::PathBuf::from("C:/new/governance.db"),
            switched_at: 1_234_567,
        };
        let window = RollbackWindow::from_switch_record(&record);
        assert_eq!(window.switched_at(), 1_234_567);
        assert_eq!(window.ends_at(), 1_234_567 + 86_400);
    }

    /// 区间语义：[switched_at, switched_at+24h)，边界时刻即关闭
    #[test]
    fn boundary_semantics_are_fail_closed() {
        let window = RollbackWindow::from_switched_at(10_000);
        assert!(window.is_open(10_000), "切换时刻窗口即开启");
        assert!(window.is_open(10_000 + 86_399), "结束前 1 秒仍开启");
        assert!(!window.is_open(10_000 + 86_400), "恰好到达结束时刻即关闭");
        assert!(!window.is_open(10_000 + 86_401), "结束后关闭");
    }

    /// 剩余秒数：窗口内为正、递减，关闭后为 0
    #[test]
    fn remaining_secs_decreases_to_zero() {
        let window = RollbackWindow::from_switched_at(0);
        assert_eq!(window.remaining_secs(0), 86_400);
        assert_eq!(window.remaining_secs(3_600), 82_800);
        assert_eq!(window.remaining_secs(86_400), 0);
        assert_eq!(window.remaining_secs(200_000), 0);
    }

    /// 可用性判定：Open 携带剩余秒数，Closed 表示不再提供回滚
    #[test]
    fn availability_reflects_window_state() {
        let window = RollbackWindow::from_switched_at(0);
        assert_eq!(
            window.availability_at(1_000),
            RollbackAvailability::Open {
                remaining_secs: 85_400
            }
        );
        assert_eq!(window.availability_at(86_400), RollbackAvailability::Closed);
    }

    /// 守卫：窗口内放行（返回剩余秒数），窗口关闭 fail-closed（Req 18.10）
    #[test]
    fn ensure_rollback_allowed_guards_window() {
        let window = RollbackWindow::from_switched_at(0);
        let remaining = window
            .ensure_rollback_allowed_at(1_000)
            .expect("窗口内必须放行");
        assert_eq!(remaining, 85_400);

        let err = window
            .ensure_rollback_allowed_at(86_400)
            .expect_err("窗口关闭必须拒绝");
        assert_eq!(err.code, E_ROLLBACK_WINDOW_CLOSED);
    }

    /// 备份保留核验：全部在位通过，任一缺失 fail-closed（Req 18.10/15.11）
    #[test]
    fn verify_backups_retained_checks_presence() {
        let dir = tempfile::tempdir().expect("临时目录");
        let b2 = dir.path().join("b2.db");
        let stage0 = dir.path().join("stage0.db");
        let pre = dir.path().join("pre-import.db");
        std::fs::write(&b2, b"b2").expect("写 B2");
        std::fs::write(&stage0, b"stage0").expect("写阶段 0");

        // 导入前备份未纳入核验（导入未发生）
        let required = RequiredBackups {
            b2_path: &b2,
            stage0_backup_path: &stage0,
            pre_import_backup_path: None,
        };
        let report = verify_backups_retained(&required).expect("在位备份必须通过");
        assert!(report.all_retained);
        assert_eq!(report.pre_import_present, None);

        // 导入前备份已发生但缺失 → fail-closed
        let required_with_pre = RequiredBackups {
            b2_path: &b2,
            stage0_backup_path: &stage0,
            pre_import_backup_path: Some(&pre),
        };
        let err = verify_backups_retained(&required_with_pre).expect_err("导入前备份缺失必须报错");
        assert_eq!(err.code, E_BACKUP_NOT_RETAINED);
        assert!(err.message.contains("导入前备份"));

        // 补齐后通过
        std::fs::write(&pre, b"pre").expect("写导入前备份");
        let report = verify_backups_retained(&required_with_pre).expect("补齐后必须通过");
        assert_eq!(report.pre_import_present, Some(true));
        assert!(report.all_retained);
        assert!(report.summary().contains("B2 true"));

        // B2 缺失 → fail-closed（18.10：B2 必须保留）
        std::fs::remove_file(&b2).expect("删除 B2");
        let err = verify_backups_retained(&required).expect_err("B2 缺失必须报错");
        assert_eq!(err.code, E_BACKUP_NOT_RETAINED);
        assert!(err.message.contains("B2"));
    }

    /// 核验只读：不删除任何备份文件（Req 18.10 保留承诺）
    #[test]
    fn verify_backups_never_deletes() {
        let dir = tempfile::tempdir().expect("临时目录");
        let b2 = dir.path().join("b2.db");
        let stage0 = dir.path().join("stage0.db");
        std::fs::write(&b2, b"b2").expect("写 B2");
        std::fs::write(&stage0, b"stage0").expect("写阶段 0");
        let required = RequiredBackups {
            b2_path: &b2,
            stage0_backup_path: &stage0,
            pre_import_backup_path: None,
        };
        let _ = verify_backups_retained(&required).expect("通过");
        assert!(b2.exists() && stage0.exists(), "核验不得删除备份文件");
    }
}
