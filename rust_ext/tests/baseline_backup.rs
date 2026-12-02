//! 阶段 0 备份工具集成测试（tasks.md 1.14 / Requirements 15.1、16.2）
//!
//! 验收契约（design §8.1 阶段 0）：
//!
//! 1. 备份文件**可以打开**且 `PRAGMA integrity_check = ok`；
//! 2. SHA-256 记录准确：备份文件哈希与文件一致，源库在备份前后的**内容**不变；
//! 3. 备份是**一致快照**：WAL 里已提交但尚未合并进主文件的帧必须出现在备份中；
//! 4. `integrity_check` 不为 `ok` 时必须失败（fail-closed），不得产出「看起来成功」的备份；
//! 5. 源库缺失登记为 `SourceMissing`，目标已存在拒绝覆盖。
//!
//! 摘要（`governance_table_digest`）与物理布局无关（CP-14），因此用它做
//! 「源 ↔ 备份」的内容等价判定，而不是比较文件哈希。

use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::Connection;
use tempfile::TempDir;

use callwarden_core::daemon::migration::baseline_backup::{
    backup_database, sha256_of_file, verify_integrity, BackupStatus, BaselineBackupError,
    BaselineBackupOptions,
};
use callwarden_core::daemon::migration::digest::governance_table_digest;

const TABLES: [&str; 3] = ["workspaces", "tasks", "task_steps"];

/// 建一个带治理表的小库并写入数据
fn build_source(dir: &Path) -> PathBuf {
    let path = dir.join("callwarden.db");
    let conn = Connection::open(&path).expect("创建源库");
    conn.execute_batch(
        "CREATE TABLE workspaces (id INTEGER PRIMARY KEY, root_path TEXT);
         CREATE TABLE tasks (id TEXT PRIMARY KEY, title TEXT, priority INTEGER);
         CREATE TABLE task_steps (id TEXT PRIMARY KEY, task_id TEXT, status TEXT);
         INSERT INTO workspaces (id, root_path) VALUES (1, 'c:/proj/a'), (2, 'c:/proj/b');
         INSERT INTO tasks (id, title, priority) VALUES
             ('t1', '阶段 0 备份', 1),
             ('t2', '阶段 1 数据根', 2),
             ('t3', '阶段 2 双库', 3);
         INSERT INTO task_steps (id, task_id, status) VALUES
             ('s1', 't1', 'done'), ('s2', 't2', 'pending');",
    )
    .expect("写入测试数据");
    path
}

fn options() -> BaselineBackupOptions {
    BaselineBackupOptions {
        busy_timeout: Duration::from_secs(5),
        verify_integrity: true,
        probe_git: false,
        distribution_budget: Duration::from_secs(30),
    }
}

/// 对每个治理表取 (表名, 行数, 摘要) 三元组
fn content_fingerprint(path: &Path) -> Vec<(String, u64, String)> {
    let conn = Connection::open(path).expect("打开库");
    TABLES
        .iter()
        .map(|table| {
            let digest = governance_table_digest(&conn, table).expect("摘要必须成功");
            (digest.table, digest.row_count, digest.sha256)
        })
        .collect()
}

/// 备份可打开、integrity_check 为 ok、内容与源逐表一致
#[test]
fn backup_is_openable_with_ok_integrity() {
    let dir = TempDir::new().expect("临时目录");
    let source = build_source(dir.path());
    let dest = dir.path().join("baseline").join("callwarden.db");

    let artifact = backup_database(&source, &dest, &options()).expect("备份必须成功");
    assert_eq!(artifact.status, BackupStatus::Created);
    assert!(
        artifact
            .integrity
            .as_ref()
            .map(|check| check.ok)
            .unwrap_or(false),
        "必须记录 integrity_check=ok: {:?}",
        artifact.integrity
    );
    assert_eq!(
        artifact.integrity.as_ref().map(|check| check.messages.clone()),
        Some(vec!["ok".to_string()])
    );

    let check = verify_integrity(&dest).expect("备份必须能打开并校验");
    assert!(check.ok);

    assert_eq!(
        content_fingerprint(&source),
        content_fingerprint(&dest),
        "源与备份的治理表内容必须逐表一致"
    );
}

/// SHA-256 记录准确，且源库内容未被备份修改
#[test]
fn sha256_is_recorded_and_source_content_unchanged() {
    let dir = TempDir::new().expect("临时目录");
    let source = build_source(dir.path());
    let dest = dir.path().join("baseline").join("callwarden.db");

    let before = content_fingerprint(&source);
    let artifact = backup_database(&source, &dest, &options()).expect("备份必须成功");
    let after = content_fingerprint(&source);

    assert_eq!(before, after, "备份不得修改源库内容");

    assert_eq!(
        artifact.backup_sha256.as_deref(),
        Some(sha256_of_file(&dest).expect("备份哈希").as_str()),
        "产物记录的备份哈希必须与文件一致"
    );
    assert_eq!(
        artifact.source_sha256_before.as_deref(),
        Some(sha256_of_file(&source).expect("源哈希").as_str()),
        "记录的前置源哈希必须与当前文件一致（静止库无并发写入）"
    );
    // 静止库（非 WAL 未检查点状态）备份前后源文件哈希相同
    assert_eq!(artifact.source_sha256_before, artifact.source_sha256_after);
    assert_eq!(artifact.size_bytes, std::fs::metadata(&dest).expect("元数据").len());
    assert!(artifact.size_bytes > 0);
}

/// WAL 中已提交但尚未合并的帧必须出现在备份里（一致性快照，而非裸拷）
#[test]
fn backup_includes_committed_wal_frames() {
    let dir = TempDir::new().expect("临时目录");
    let source = dir.path().join("wal.db");
    let writer = Connection::open(&source).expect("创建源库");
    writer
        .execute_batch(
            "PRAGMA journal_mode=WAL;
             CREATE TABLE tasks (id TEXT PRIMARY KEY, title TEXT);
             INSERT INTO tasks (id, title) VALUES ('t1', '已提交到 WAL');",
        )
        .expect("写入 WAL 数据");
    // 关键：保持 writer 连接存活且不做检查点，数据仍在 -wal 文件里
    let wal_path = dir.path().join("wal.db-wal");
    assert!(wal_path.exists(), "WAL 文件必须存在");

    let dest = dir.path().join("baseline").join("wal.db");
    let artifact = backup_database(&source, &dest, &options()).expect("备份必须成功");
    assert_eq!(artifact.status, BackupStatus::Created);

    // 用只读方式读取备份，行的数量与内容必须与已提交状态一致
    let digest_source = {
        let conn = Connection::open(&source).expect("打开源库");
        governance_table_digest(&conn, "tasks").expect("源摘要")
    };
    let digest_backup = {
        let conn = Connection::open(&dest).expect("打开备份");
        governance_table_digest(&conn, "tasks").expect("备份摘要")
    };
    assert_eq!(digest_source.row_count, 1, "WAL 中的行在源库里可见");
    assert_eq!(
        digest_backup.row_count, 1,
        "WAL 中已提交的行必须进入备份（裸拷主文件会丢失它们）"
    );
    assert_eq!(digest_source.sha256, digest_backup.sha256);

    drop(writer);
}

/// 备份可被当作还原源：拷贝到新路径后内容与源一致
#[test]
fn backup_can_serve_as_restore_source() {
    let dir = TempDir::new().expect("临时目录");
    let source = build_source(dir.path());
    let dest = dir.path().join("baseline").join("callwarden.db");
    let artifact = backup_database(&source, &dest, &options()).expect("备份必须成功");

    // 模拟还原：把备份拷到「恢复目标」再打开
    let restored = dir.path().join("restored").join("callwarden.db");
    std::fs::create_dir_all(restored.parent().expect("父目录")).expect("建目录");
    std::fs::copy(&dest, &restored).expect("拷贝备份");

    assert_eq!(
        sha256_of_file(&restored).expect("还原副本哈希"),
        artifact.backup_sha256.expect("必须记录备份哈希")
    );
    assert!(verify_integrity(&restored).expect("还原副本校验").ok);
    assert_eq!(
        content_fingerprint(&source),
        content_fingerprint(&restored),
        "还原副本内容必须与源一致"
    );
}

/// 含 FTS5 影子表的库：备份与完整性校验不得误判（F-1 回归）
///
/// 背景（S0 检查点 finding F-1，verdict V-8410f0d9def0d406707cfb4f）：
/// `PRAGMA integrity_check` 在含 FTS5 影子表的库上会尝试写入（FTS5 校验路径），
/// 只读连接必然报 `attempt to write a readonly database`，导致健康库被误判为
/// IntegrityFailed。修复后备份副本改用读写连接校验，健康库必须 ok，
/// 真实损坏仍 fail-closed（见 `corrupted_backup_fails_closed`）。
#[test]
fn fts5_database_backup_and_integrity_ok() {
    let dir = TempDir::new().expect("临时目录");
    let source = dir.path().join("fts5.db");
    {
        let conn = Connection::open(&source).expect("创建源库");
        conn.execute_batch(
            "CREATE TABLE docs (id INTEGER PRIMARY KEY, body TEXT);
             CREATE VIRTUAL TABLE docs_fts USING fts5(body);
             INSERT INTO docs (body) VALUES ('阶段 0 基线备份'), ('FTS5 影子表回归');
             INSERT INTO docs_fts (body) SELECT body FROM docs;",
        )
        .expect("写入 FTS5 数据");
    }

    let dest = dir.path().join("baseline").join("fts5.db");
    let artifact = backup_database(&source, &dest, &options()).expect("FTS5 库备份必须成功");
    assert_eq!(artifact.status, BackupStatus::Created);
    assert!(
        artifact
            .integrity
            .as_ref()
            .map(|check| check.ok)
            .unwrap_or(false),
        "FTS5 库备份不得被误判为 IntegrityFailed: {:?}",
        artifact.integrity
    );

    let check = verify_integrity(&dest).expect("备份必须能打开并校验");
    assert!(check.ok, "FTS5 库的 integrity_check 必须为 ok: {check:?}");
}

/// 非 ok 的完整性校验必须让备份失败（fail-closed），不留下「成功」假象
#[test]
fn corrupted_backup_fails_closed() {
    let dir = TempDir::new().expect("临时目录");
    let source = build_source(dir.path());
    let dest = dir.path().join("baseline").join("callwarden.db");

    // 先正常备份，再在备份文件上写入垃圾字节破坏页结构，直接校验必须报 not ok
    backup_database(&source, &dest, &options()).expect("首次备份必须成功");
    {
        use std::io::{Seek, SeekFrom, Write};
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .open(&dest)
            .expect("打开备份写入");
        file.seek(SeekFrom::Start(100)).expect("定位");
        file.write_all(&[0xFF; 64]).expect("写坏字节");
    }

    let check = verify_integrity(&dest);
    match check {
        Ok(result) => {
            // 若 SQLite 仍认为可读，至少不得报告 ok 之外的「成功」
            assert!(
                !result.ok,
                "被破坏的备份不得报 ok: {:?}",
                result.messages
            );
        }
        Err(error) => {
            // 打不开也属于 fail-closed，可接受
            assert!(
                matches!(
                    error,
                    BaselineBackupError::Sqlite(_) | BaselineBackupError::Stats(_)
                ),
                "损坏备份必须以 sqlite/只读错误失败: {error:?}"
            );
        }
    }
}

/// 源库缺失与目标已存在：登记事实 / 拒绝覆盖
#[test]
fn missing_source_is_recorded_and_existing_destination_rejected() {
    let dir = TempDir::new().expect("临时目录");
    let missing = dir.path().join("cas.db");
    let dest = dir.path().join("baseline").join("cas.db");

    let artifact = backup_database(&missing, &dest, &options()).expect("缺失源不得视为失败");
    assert_eq!(artifact.status, BackupStatus::SourceMissing);
    assert!(artifact.backup_path.is_none());
    assert!(artifact.source_sha256_before.is_none());
    assert!(!dest.exists());

    let source = build_source(dir.path());
    let existing = dir.path().join("existing.db");
    std::fs::write(&existing, b"prior evidence").expect("写入旧文件");
    match backup_database(&source, &existing, &options()) {
        Err(BaselineBackupError::DestinationExists(path)) => {
            assert!(path.ends_with("existing.db"))
        }
        other => panic!("期望 DestinationExists，实际 {other:?}"),
    }
    assert_eq!(
        std::fs::read(&existing).expect("读旧文件"),
        b"prior evidence",
        "拒绝覆盖时必须保留原有基线证据"
    );
}
