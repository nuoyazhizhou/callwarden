//! B2 增量基线备份（tasks.md 8.3 / design §8.6、§8.6.1）
//!
//! 设计基线：`.kiro/specs/architecture-adr-convergence/design.md` §8.6（B2 为
//! 「迁移并校验完成、daemon 尚未以新配置启动时的 `governance.db` 在线备份」）。
//! Requirement 覆盖：18.1——迁移校验通过后、daemon 以新配置启动前，用在线备份
//! API 创建 B2 并记录其 SHA-256。
//!
//! ## 为什么用 `VACUUM INTO` 而不是 rusqlite `backup` 模块
//!
//! 与 S1 [`baseline_backup`]（阶段 0）同一手法与理由（见其模块文档）：rusqlite 的
//! `backup` 模块需要 `backup` feature，而 `Cargo.toml` 不在本 step 冻结白名单；
//! SQLite 官方把 `VACUUM INTO` 视为备份 API 的等价物——读事务取一致快照、期间不
//! 持写锁、结果是完整可打开的库；仓库既有实现（`daemon::backup_restore_handlers`）
//! 同样用 `VACUUM INTO`。本模块沿用，避免引入新的构建特性面。
//!
//! B2 是回滚窗口增量导回（Req 18.4，tasks.md 9.x）的基线：窗口结束后按主键比较
//! 当前 `governance.db` 与 B2 导出 inserted/updated/deleted。因此 B2 必须满足：
//!
//! - 通过在线备份等价 API 生成（`VACUUM INTO`）；
//! - 备份完成后 `PRAGMA integrity_check = ok`；
//! - G 层表摘要与当前 `governance.db` 一致（基线可用性）；
//! - 记录文件 SHA-256（小写 hex），供阶段 2 检查点证据与任务 10 的保留规则。
//!
//! 只读性：`governance.db` 以只读连接作为备份源；B2 为新建文件（已存在则拒绝）。

use std::path::{Path, PathBuf};

use rusqlite::{Connection, OpenFlags};

use super::baseline_backup::sha256_of_file;

// ============================================
// 错误
// ============================================

/// B2 目标已存在（拒绝覆盖，保证基线不可变）。
pub const E_B2_TARGET_EXISTS: &str = "E_B2_TARGET_EXISTS";
/// 其他备份失败。
pub const E_B2_BACKUP_FAILED: &str = "E_B2_BACKUP_FAILED";

/// B2 备份错误（fail-closed：调用方据此中止切换，不进入回滚窗口）。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{code}: {message}")]
pub struct B2BackupError {
    /// 稳定错误码
    pub code: String,
    /// 人读信息
    pub message: String,
}

impl B2BackupError {
    fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.to_string(),
            message: message.into(),
        }
    }
}

// ============================================
// 结果
// ============================================

/// B2 备份结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct B2BackupReport {
    /// B2 文件路径
    pub b2_path: PathBuf,
    /// B2 文件 SHA-256（小写 hex，Req 18.1 记录）
    pub sha256: String,
    /// B2 文件字节数
    pub size_bytes: u64,
    /// G 层表摘要抽查一致的表数（基线可用性）
    pub digest_checked_tables: usize,
}

// ============================================
// 执行
// ============================================

/// 用在线备份 API 创建 B2（Req 18.1）。
///
/// # 前提
/// - 迁移校验（8.2）已通过；
/// - daemon 尚未以新配置启动；
/// - `b2_path` 不存在（拒绝覆盖，保证基线不可变）。
pub fn create_b2_backup(governance_path: &Path, b2_path: &Path) -> Result<B2BackupReport, B2BackupError> {
    if b2_path.exists() {
        return Err(B2BackupError::new(
            E_B2_TARGET_EXISTS,
            format!("B2 已存在，拒绝覆盖（基线不可变）：{}", b2_path.display()),
        ));
    }
    if !governance_path.exists() {
        return Err(B2BackupError::new(
            E_B2_BACKUP_FAILED,
            format!("治理库不存在：{}", governance_path.display()),
        ));
    }

    let ro = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let source = Connection::open_with_flags(governance_path, ro)
        .map_err(|err| B2BackupError::new(E_B2_BACKUP_FAILED, format!("只读打开治理库失败: {err}")))?;

    // 在线备份等价 API（S1 先例：VACUUM INTO，见模块文档）。
    // 在源连接上执行：源库只读、目标文件由 SQLite 新建（目标不能被其他连接打开）。
    {
        let escaped = b2_path
            .to_string_lossy()
            .replace('\\', "/")
            .replace('\'', "''");
        source
            .execute_batch(&format!("VACUUM INTO '{escaped}'"))
            .map_err(|err| B2BackupError::new(E_B2_BACKUP_FAILED, format!("在线备份失败: {err}")))?;
    }

    // integrity_check（Req 18.1 同族：备份文件可打开且完整性 ok）
    let dest = Connection::open(b2_path)
        .map_err(|err| B2BackupError::new(E_B2_BACKUP_FAILED, format!("打开 B2 失败: {err}")))?;
    let integrity: String = dest
        .query_row("PRAGMA integrity_check", [], |r| r.get(0))
        .map_err(|err| B2BackupError::new(E_B2_BACKUP_FAILED, format!("{err}")))?;
    if integrity != "ok" {
        let _ = std::fs::remove_file(b2_path);
        return Err(B2BackupError::new(
            E_B2_BACKUP_FAILED,
            format!("B2 integrity_check != ok: {integrity}"),
        ));
    }

    // 基线可用性：G 层表摘要与源库一致
    let gov_tables = user_tables(&source);
    let mut digest_checked = 0usize;
    let digest_err = |msg: String| {
        let _ = std::fs::remove_file(b2_path);
        B2BackupError::new(E_B2_BACKUP_FAILED, msg)
    };
    for table in &gov_tables {
        let is_g = super::table_classification::classify(table)
            .map(|l| l.to_string() == "G")
            .unwrap_or(false)
            || super::split_governance::GOVERNANCE_IDENTITY_EXTRA_TABLES.contains(&table.as_str());
        if !is_g {
            continue;
        }
        let a = super::digest::governance_table_digest(&source, table);
        let b = super::digest::governance_table_digest(&dest, table);
        match (a, b) {
            (Ok(x), Ok(y)) => {
                if x.sha256 != y.sha256 || x.row_count != y.row_count {
                    return Err(digest_err(format!("B2 基线摘要与治理库不一致：{table}")));
                }
                digest_checked += 1;
            }
            (Err(err), _) | (_, Err(err)) => {
                return Err(digest_err(format!("B2 摘要计算失败：{table}: {err}")))
            }
        }
    }

    // 关闭连接后对 B2 文件字节取 SHA-256（小写 hex，Req 18.1 记录）
    dest.close()
        .map_err(|(_, err)| B2BackupError::new(E_B2_BACKUP_FAILED, format!("关闭 B2 失败: {err}")))?;
    source
        .close()
        .map_err(|(_, err)| B2BackupError::new(E_B2_BACKUP_FAILED, format!("关闭治理库连接失败: {err}")))?;
    let bytes = std::fs::read(b2_path)
        .map_err(|err| B2BackupError::new(E_B2_BACKUP_FAILED, format!("读 B2 失败: {err}")))?;
    let size_bytes = bytes.len() as u64;
    let sha256 = sha256_of_file(b2_path)
        .map_err(|err| B2BackupError::new(E_B2_BACKUP_FAILED, format!("{err}")))?;

    Ok(B2BackupReport {
        b2_path: b2_path.to_path_buf(),
        sha256,
        size_bytes,
        digest_checked_tables: digest_checked,
    })
}

fn user_tables(conn: &Connection) -> Vec<String> {
    let mut stmt = match conn
        .prepare("SELECT name FROM main.sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%' ORDER BY name")
    {
        Ok(stmt) => stmt,
        Err(_) => return Vec::new(),
    };
    stmt.query_map([], |r| r.get::<_, String>(0))
        .map(|rows| rows.flatten().collect())
        .unwrap_or_default()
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
             CREATE TABLE tasks (id TEXT PRIMARY KEY, title TEXT NOT NULL, status TEXT NOT NULL DEFAULT 'open');
             CREATE TABLE task_steps (
                 step_id TEXT PRIMARY KEY,
                 task_id TEXT NOT NULL REFERENCES tasks(id),
                 seq INTEGER NOT NULL,
                 status TEXT NOT NULL DEFAULT 'pending'
             );
             CREATE TABLE symbols (symbol_id INTEGER PRIMARY KEY, name TEXT NOT NULL);
             CREATE TABLE authority_meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
             INSERT INTO authority_meta VALUES ('db_uuid', 'legacy-uuid-0001');",
        )
        .unwrap();
        conn.execute(
            "INSERT INTO workspaces (id, name, root_path, created_at) VALUES (1, 'main', 'C:/repo/main', 1.0)",
            [],
        )
        .unwrap();
        conn.execute("INSERT INTO tasks VALUES ('T-1', 'first', 'closed')", []).unwrap();
        conn.close().unwrap();
        path
    }

    fn prepare_gov(dir: &TempDir) -> std::path::PathBuf {
        let legacy = make_legacy(dir);
        let gov = dir.path().join("governance.db");
        let authority = AuthorityService::new(&gov);
        split_governance(&legacy, &gov, &authority).unwrap();
        gov
    }

    #[test]
    fn test_b2_backup_created_with_sha256() {
        let dir = TempDir::new().unwrap();
        let gov = prepare_gov(&dir);
        let b2 = dir.path().join("governance-b2.db");
        let report = create_b2_backup(&gov, &b2).expect("B2 备份应成功");
        assert!(report.sha256.len() == 64, "SHA-256 小写 hex：{}", report.sha256);
        assert!(report.sha256.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
        assert!(report.size_bytes > 0);
        assert!(report.digest_checked_tables >= 2, "至少对照 tasks/authority_meta");
        // B2 文件可打开且 integrity ok
        let conn = Connection::open(&b2).unwrap();
        let ok: String = conn.query_row("PRAGMA integrity_check", [], |r| r.get(0)).unwrap();
        assert_eq!(ok, "ok");
        // 基线内容：tasks 行与治理库一致
        let title: String = conn
            .query_row("SELECT title FROM tasks WHERE id='T-1'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(title, "first");
        // K 层不进 B2？B2 是治理库的完整备份（含 K/H/O——治理库本就不含 K/H/O）
        let symbols: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='symbols'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(symbols, 0, "B2 是 governance.db 的备份，不含 K 层");
    }

    #[test]
    fn test_b2_refuses_existing_target() {
        let dir = TempDir::new().unwrap();
        let gov = prepare_gov(&dir);
        let b2 = dir.path().join("governance-b2.db");
        std::fs::write(&b2, b"existing").unwrap();
        let err = create_b2_backup(&gov, &b2).unwrap_err();
        assert_eq!(err.code, E_B2_TARGET_EXISTS);
    }

    #[test]
    fn test_b2_refuses_missing_governance() {
        let dir = TempDir::new().unwrap();
        let gov = dir.path().join("nope.db");
        let b2 = dir.path().join("b2.db");
        let err = create_b2_backup(&gov, &b2).unwrap_err();
        assert_eq!(err.code, E_B2_BACKUP_FAILED);
        assert!(!b2.exists());
    }

    #[test]
    fn test_b2_baseline_tracks_subsequent_writes() {
        let dir = TempDir::new().unwrap();
        let gov = prepare_gov(&dir);
        let b2 = dir.path().join("governance-b2.db");
        create_b2_backup(&gov, &b2).unwrap();
        // 模拟回滚窗口内的治理写入（daemon 以新配置启动后）
        {
            let conn = Connection::open(&gov).unwrap();
            conn.execute("INSERT INTO tasks VALUES ('T-9', 'window-write', 'in_progress')", [])
                .unwrap();
            conn.close().unwrap();
        }
        // B2 与当前治理库在 tasks 表上出现差异（增量导出的前提）
        let b2_conn = Connection::open(&b2).unwrap();
        let gov_conn = Connection::open(&gov).unwrap();
        let a = crate::daemon::migration::digest::governance_table_digest(&b2_conn, "tasks").unwrap();
        let b = crate::daemon::migration::digest::governance_table_digest(&gov_conn, "tasks").unwrap();
        assert_ne!(a.sha256, b.sha256, "窗口写入后 B2 与当前库应有差异");
    }
}
