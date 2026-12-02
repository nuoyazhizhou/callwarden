//! 阶段 1 前置检查 `E_STAGE1_PREREQ_MISSING`（tasks.md 3.1 / design §8.1 阶段 1）
//!
//! 设计基线：`.kiro/specs/architecture-adr-convergence/design.md` §8.1 阶段 1 与
//! Requirements 15.13、15.14：
//!
//! - WHEN stage 1 is about to start, THE Migration_Tool SHALL verify that task
//!   `T-1796049599272-3ba58568` is delivered, either independently or in the same
//!   batch as stage 1.
//! - IF that task is not delivered and not in the same batch, THEN the tool SHALL
//!   block stage 1 and fail with the explicit error `E_STAGE1_PREREQ_MISSING`.
//!
//! 判定顺序：
//! 1. 「同批交付」显式声明：环境变量 `CW_STAGE1_PREREQ_ACK=1`（由发起阶段 1 的批次
//!    负责人提供，表示止血任务与阶段 1 在同一批次交付）；
//! 2. 否则读取权威任务库（只读）`tasks` 表，`status ∈ {applied, closed}` 视为已交付；
//! 3. 任务行不存在、状态未达 `applied`/`closed`、或任务库不可读，一律 fail-closed
//!    返回 [`E_STAGE1_PREREQ_MISSING`]，绝不把「查不到」当成「已交付」。
//!
//! 只读性：本模块只用只读连接执行 `SELECT`/`PRAGMA`，不写任何表。

use std::path::Path;

use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};

// ============================================
// 常量
// ============================================

/// 阶段 1 的前置止血任务（tasks.md 3.1）。
pub const STAGE1_PREREQ_TASK_ID: &str = "T-1796049599272-3ba58568";

/// 阶段 1 前置未满足的稳定错误码（Requirements 15.14）。
pub const E_STAGE1_PREREQ_MISSING: &str = "E_STAGE1_PREREQ_MISSING";

/// 「与阶段 1 同批交付」的显式声明环境变量。
///
/// 取值为 `1` 时跳过任务库查询；其余取值（含空串）不生效。
pub const STAGE1_PREREQ_ACK_ENV: &str = "CW_STAGE1_PREREQ_ACK";

/// 视为「已交付」的任务生命周期状态。
pub const DELIVERED_STATUSES: [&str; 2] = ["applied", "closed"];

// ============================================
// 错误类型
// ============================================

/// 阶段 1 前置检查错误。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum StagePrereqError {
    /// 前置任务未交付或无法证明交付（fail-closed）。
    #[error("{E_STAGE1_PREREQ_MISSING}: 阶段 1 前置任务 {task_id} 未交付（{detail}）")]
    Missing {
        /// 前置任务 ID
        task_id: String,
        /// 具体原因（任务库缺失 / 行不存在 / 状态未达标 / 查询失败）
        detail: String,
    },
}

impl StagePrereqError {
    /// 稳定错误码（始终为 [`E_STAGE1_PREREQ_MISSING`]）。
    pub fn code(&self) -> &'static str {
        E_STAGE1_PREREQ_MISSING
    }

    fn missing(detail: impl Into<String>) -> Self {
        Self::Missing {
            task_id: STAGE1_PREREQ_TASK_ID.to_string(),
            detail: detail.into(),
        }
    }
}

// ============================================
// 结果
// ============================================

/// 前置检查通过时的证据（供迁移证据落档）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StagePrereqReport {
    /// 前置任务 ID
    pub task_id: String,
    /// 任务库中读到的状态；同批声明时为 `None`
    pub status: Option<String>,
    /// 判定依据：`same_batch_ack` 或 `task_db_status`
    pub evidence: String,
}

impl StagePrereqReport {
    /// 同批交付声明通过。
    pub fn same_batch() -> Self {
        Self {
            task_id: STAGE1_PREREQ_TASK_ID.to_string(),
            status: None,
            evidence: "same_batch_ack".to_string(),
        }
    }

    /// 任务库状态通过。
    pub fn from_status(status: &str) -> Self {
        Self {
            task_id: STAGE1_PREREQ_TASK_ID.to_string(),
            status: Some(status.to_string()),
            evidence: "task_db_status".to_string(),
        }
    }
}

// ============================================
// 前置检查
// ============================================

/// 校验阶段 1 前置任务已交付；未交付时返回 `E_STAGE1_PREREQ_MISSING`。
///
/// `db_path` 指向权威任务库（`~/.callwarden/callwarden.db`）。只读打开，
/// 不存在或不可读同样按前置未满足处理。
pub fn check_stage1_prereq(db_path: &Path) -> Result<StagePrereqReport, StagePrereqError> {
    if same_batch_acknowledged() {
        return Ok(StagePrereqReport::same_batch());
    }

    if !db_path.exists() {
        return Err(StagePrereqError::missing(format!(
            "任务库不存在: {}",
            db_path.display()
        )));
    }

    let conn = Connection::open_with_flags(db_path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|e| StagePrereqError::missing(format!("任务库只读打开失败: {e}")))?;
    // 双保险：即便连接以只读方式打开，也禁止任何写语句。
    let _ = conn.pragma_update(None, "query_only", true);

    let status: Option<String> = conn
        .query_row(
            "SELECT status FROM tasks WHERE id = ?1",
            [STAGE1_PREREQ_TASK_ID],
            |row| row.get(0),
        )
        .ok();

    check_status(status.as_deref())
}

/// 纯函数判定：给定前置任务状态，决定阶段 1 是否放行。
///
/// 拆出纯函数便于属性测试，不打开数据库。
pub fn check_status(status: Option<&str>) -> Result<StagePrereqReport, StagePrereqError> {
    let Some(raw) = status else {
        return Err(StagePrereqError::missing("任务库中不存在该任务行"));
    };
    let normalized = raw.trim().to_ascii_lowercase();
    if DELIVERED_STATUSES.contains(&normalized.as_str()) {
        Ok(StagePrereqReport::from_status(&normalized))
    } else {
        Err(StagePrereqError::missing(format!(
            "任务状态为 `{raw}`，未达到 applied/closed"
        )))
    }
}

/// 环境变量是否显式声明「与阶段 1 同批交付」。
pub fn same_batch_acknowledged() -> bool {
    std::env::var(STAGE1_PREREQ_ACK_ENV)
        .map(|v| v.trim() == "1")
        .unwrap_or(false)
}

// ============================================
// 测试
// ============================================

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_task_db(dir: &Path) -> std::path::PathBuf {
        let db = dir.join("tasks.db");
        let conn = Connection::open(&db).expect("建库");
        conn.execute_batch("CREATE TABLE tasks (id TEXT PRIMARY KEY, status TEXT NOT NULL);")
            .expect("建表");
        drop(conn);
        db
    }

    fn insert_task(db: &Path, status: &str) {
        let conn = Connection::open(db).expect("打开");
        conn.execute(
            "INSERT OR REPLACE INTO tasks (id, status) VALUES (?1, ?2)",
            [STAGE1_PREREQ_TASK_ID, status],
        )
        .expect("插入");
    }

    #[test]
    fn delivered_statuses_pass() {
        for status in DELIVERED_STATUSES {
            let report = check_status(Some(status)).expect("应放行");
            assert_eq!(report.status.as_deref(), Some(status));
            assert_eq!(report.evidence, "task_db_status");
        }
    }

    #[test]
    fn undelivered_statuses_fail_with_stable_code() {
        for status in ["open", "in_progress", "review", ""] {
            let err = check_status(Some(status)).expect_err("应阻止阶段 1");
            assert_eq!(err.code(), E_STAGE1_PREREQ_MISSING);
            assert_eq!(
                err,
                StagePrereqError::Missing {
                    task_id: STAGE1_PREREQ_TASK_ID.to_string(),
                    detail: format!("任务状态为 `{status}`，未达到 applied/closed"),
                }
            );
        }
    }

    #[test]
    fn missing_row_fails_closed() {
        let err = check_status(None).expect_err("缺行必须 fail-closed");
        assert_eq!(err.code(), E_STAGE1_PREREQ_MISSING);
    }

    #[test]
    fn reads_status_from_task_db() {
        let dir = tempfile::tempdir().expect("临时目录");
        let db = temp_task_db(dir.path());
        insert_task(&db, "closed");
        let report = check_stage1_prereq(&db).expect("closed 应放行");
        assert_eq!(report.status.as_deref(), Some("closed"));
    }

    #[test]
    fn review_status_in_task_db_blocks() {
        let dir = tempfile::tempdir().expect("临时目录");
        let db = temp_task_db(dir.path());
        insert_task(&db, "review");
        let err = check_stage1_prereq(&db).expect_err("review 应阻止");
        assert_eq!(err.code(), E_STAGE1_PREREQ_MISSING);
    }

    #[test]
    fn missing_db_fails_closed() {
        let dir = tempfile::tempdir().expect("临时目录");
        let err = check_stage1_prereq(&dir.path().join("nope.db"))
            .expect_err("任务库缺失必须 fail-closed");
        assert_eq!(err.code(), E_STAGE1_PREREQ_MISSING);
    }
}
