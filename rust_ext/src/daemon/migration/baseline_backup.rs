//! 阶段 0 备份与基线清单（tasks.md 1.7 / design §8.1 阶段 0）
//!
//! 设计基线：`.kiro/specs/architecture-adr-convergence/design.md` §8.1 阶段 0
//! 「用在线备份 API 备份 `callwarden.db`、`registry.db`、`cas.db`、`global-cas.db`；
//! 生成治理表摘要清单（§8.2）；生成 workspace 分布表（§3.3）」；
//! Requirements 15.1。
//!
//! 阶段 0 的验收条件是「备份文件可以打开且 `PRAGMA integrity_check = ok`；摘要清单与
//! 分布表入库为证据」，因此本模块 fail-closed：
//!
//! - 备份必须是**一致性快照**，不做「失败就 `fs::copy`」的降级——库开着 WAL 时裸拷
//!   文件会得到撕裂的副本，恰好违反验收条件（这是与 `backup_restore_handlers` 的
//!   刻意差异：那边是运行期尽力而为，这里是迁移前置证据）。
//! - 备份后必须 `PRAGMA integrity_check` 返回单行 `ok`，否则直接报错并带上原始消息。
//! - 目标文件已存在时报错，不静默覆盖旧的基线证据。
//!
//! ## 为什么用 `VACUUM INTO` 而不是 rusqlite `backup` 模块
//!
//! SQLite 官方把 `VACUUM INTO` 视为备份 API 的等价物：读事务取一致快照、期间不持写锁、
//! 结果是一个完整可打开的库。rusqlite 的 `backup` 模块需要 `backup` feature，而
//! `Cargo.toml` 不在本 step 冻结白名单；仓库既有实现（`daemon::backup_restore_handlers`）
//! 同样用 `VACUUM INTO` 产出 `.db` 快照，这里沿用同一手法，避免引入新的构建特性面。
//!
//! ## 源文件哈希的语义
//!
//! 备份前后各取一次源文件 SHA-256 并**都记录下来**，不强制相等：生产库在备份期间仍可能
//! 接受 WAL 写入，源文件哈希变化不代表快照不一致（一致性由 `integrity_check` 与
//! `VACUUM INTO` 保证）。阶段 2 验收时才用「旧库文件哈希与阶段 0 备份一致」判断迁移是否
//! 改动了旧库。

use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::digest::{governance_table_digest, DigestError, TableDigest};
use crate::daemon::diagnostics::db_stats::{open_readonly, DbStatsError, STATS_QUERY_BUDGET};
use crate::daemon::diagnostics::workspace_distribution::{
    collect_from, DistributionOptions, WorkspaceDistributionError, WorkspaceDistributionReport,
};

/// 读文件哈希时的缓冲区大小（流式，避免 1.6 GB 库整块读入内存）
const HASH_BUFFER: usize = 64 * 1024;

// ============================================
// G 层治理表清单（design §4.1）
// ============================================

/// 摘要清单覆盖的 G 层表（design §4.1「G：」各行）
///
/// 迁移时只有 `workspaces` 允许新增列与 tombstone 行，其余表必须摘要逐位相等（§8.2）；
/// 本清单只负责「给现有库算一份基线」，缺表跳过（历史库可能尚未落地某些治理表）。
pub const GOVERNANCE_TABLES: &[&str] = &[
    // G：身份
    "workspaces",
    "workspace_reconciliation_aliases",
    "daemon_workspaces",
    "container_mount_mappings",
    // G：任务与步骤
    "tasks",
    "task_steps",
    "task_events",
    "change_audit",
    "task_dependencies",
    "task_assignments",
    "task_supersede_relations",
    "task_supersede_events",
    "task_symbol_changes",
    "task_quality_findings",
    // G：Role Contract 与身份
    "agent_registrations",
    "role_contracts",
    "role_workers",
    "role_worker_instances",
    "role_runtime_provenance",
    "role_contract_lineages",
    "role_contract_revisions",
    "task_step_role_contract_bindings",
    "task_contract_revisions",
    "task_role_view_events",
    // G：verdict、证据、门禁
    "task_verdict_events",
    "task_evidence_events",
    "task_gate_decisions",
    "verifier_registry",
    "verifier_revocation_records",
    "evidence_retention_config",
    "verdict_normalization_rules",
    "verdict_normalization_rule_revocations",
    // G：P3 identity 与 attestation
    "artifact_identities",
    "interface_identities",
    "interface_provider_selections",
    "dependency_edges",
    "action_identities",
    "attestation_records",
    "attestation_revocation_records",
    // G：lease 与账本
    "task_leases",
    "task_lease_events",
    "task_operation_ledger",
    "canonicalization_rule_sets",
    "canonicalization_rule_revocations",
    "workspace_authority_captures",
    "task_workspace_bindings",
    "task_loop_capability_promotion_events",
    // G：审计与授权
    "audit_chain",
    "audit_key_rotations",
    "file_edit_audit",
    "destructive_operations",
    "pki_principals",
    "pki_issued_certs",
    "pki_revocations",
    "pki_enrollment_tokens",
    "workspace_principal_grants",
    "write_grants",
    "write_audit_events",
    // G：规则与配置
    "agent_rule_candidates",
    "agent_rules",
    "agent_rule_sync_log",
    "guardrail_rules",
    "rollback_config",
    "gc_policies",
    "stage_toggles",
    "toggle_audit_log",
    "independence_policies",
];

// ============================================
// 错误类型
// ============================================

/// 基线备份错误
#[derive(Debug, thiserror::Error)]
pub enum BaselineBackupError {
    /// 文件系统错误
    #[error("io 错误: {0}")]
    Io(#[from] std::io::Error),
    /// SQLite 错误
    #[error("sqlite 错误: {0}")]
    Sqlite(#[from] rusqlite::Error),
    /// 只读连接错误
    #[error("只读连接错误: {0}")]
    Stats(#[from] DbStatsError),
    /// 摘要错误
    #[error("摘要错误: {0}")]
    Digest(#[from] DigestError),
    /// 分布测量错误
    #[error("分布测量错误: {0}")]
    Distribution(#[from] WorkspaceDistributionError),
    /// 备份文件完整性校验失败
    #[error("备份完整性校验失败（{path}）: {messages:?}")]
    IntegrityFailed {
        /// 备份文件路径
        path: String,
        /// `PRAGMA integrity_check` 原始输出
        messages: Vec<String>,
    },
    /// 目标文件已存在，拒绝覆盖
    #[error("备份目标已存在，拒绝覆盖: {0}")]
    DestinationExists(String),
}

// ============================================
// 结果模型
// ============================================

/// 备份方式
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BackupMethod {
    /// `VACUUM INTO` 一致性快照（在线备份等价物）
    VacuumInto,
}

/// 备份产物的状态
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BackupStatus {
    /// 已生成备份
    Created,
    /// 源库不存在（登记为事实，不视为失败）
    SourceMissing,
}

/// `PRAGMA integrity_check` 结果
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IntegrityCheck {
    /// 是否单行 `ok`
    pub ok: bool,
    /// 原始输出行
    pub messages: Vec<String>,
}

/// 单个库的备份产物
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupArtifact {
    /// 源库路径
    pub source_path: String,
    /// 备份文件路径（`SourceMissing` 时为 `None`）
    pub backup_path: Option<String>,
    /// 状态
    pub status: BackupStatus,
    /// 备份方式（`SourceMissing` 时为 `None`）
    pub method: Option<BackupMethod>,
    /// 备份前源文件 SHA-256
    pub source_sha256_before: Option<String>,
    /// 备份后源文件 SHA-256（生产库备份期间可能有 WAL 写入，不强制相等）
    pub source_sha256_after: Option<String>,
    /// 备份文件 SHA-256
    pub backup_sha256: Option<String>,
    /// 备份文件大小（字节）
    pub size_bytes: u64,
    /// 备份文件完整性校验
    pub integrity: Option<IntegrityCheck>,
}

impl BackupArtifact {
    /// 源库缺失的产物
    fn source_missing(source: &Path) -> Self {
        Self {
            source_path: source.display().to_string(),
            backup_path: None,
            status: BackupStatus::SourceMissing,
            method: None,
            source_sha256_before: None,
            source_sha256_after: None,
            backup_sha256: None,
            size_bytes: 0,
            integrity: None,
        }
    }
}

/// 基线清单：备份 + 治理表摘要 + workspace 分布表（design §8.1 阶段 0）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BaselineManifest {
    /// 生成时间（Unix 秒）
    pub generated_at_unix: u64,
    /// 各库备份产物（主库在前）
    pub backups: Vec<BackupArtifact>,
    /// 治理表摘要清单（在**主库备份副本**上计算）
    pub governance_digests: Vec<TableDigest>,
    /// workspace 分布表（主库备份缺失时为 `None`）
    pub workspace_distribution: Option<WorkspaceDistributionReport>,
}

/// 备份选项
#[derive(Debug, Clone)]
pub struct BaselineBackupOptions {
    /// 打开源库的 busy 等待上限
    pub busy_timeout: Duration,
    /// 是否对备份文件跑 `PRAGMA integrity_check`
    pub verify_integrity: bool,
    /// 分布测量是否调用 git 探测 `repo_common_dir`
    pub probe_git: bool,
    /// 分布测量预算
    pub distribution_budget: Duration,
}

impl Default for BaselineBackupOptions {
    fn default() -> Self {
        Self {
            busy_timeout: Duration::from_secs(5),
            verify_integrity: true,
            probe_git: true,
            distribution_budget: STATS_QUERY_BUDGET,
        }
    }
}

// ============================================
// 哈希与完整性
// ============================================

/// 流式计算文件 SHA-256（小写 hex）
pub fn sha256_of_file(path: &Path) -> Result<String, BaselineBackupError> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; HASH_BUFFER];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hex::encode(hasher.finalize()))
}

/// 对备份副本执行 `PRAGMA integrity_check`
///
/// 备份副本是备份流程自己产出的私有快照，因此用读写连接打开：
/// 含 FTS5 影子表的库在 `integrity_check` 校验倒排索引时需要写权限，
/// 只读连接必然报 `attempt to write a readonly database`（F-1，verdict
/// V-8410f0d9def0d406707cfb4f）。fail-closed 语义不变：真实损坏仍以
/// 非 `ok` 消息返回，由调用方判 `IntegrityFailed`。
pub fn verify_integrity(path: &Path) -> Result<IntegrityCheck, BaselineBackupError> {
    let conn = Connection::open(path)?;
    let mut stmt = conn.prepare("PRAGMA integrity_check")?;
    let messages = stmt
        .query_map([], |row| row.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    let ok = messages.len() == 1 && messages[0].eq_ignore_ascii_case("ok");
    Ok(IntegrityCheck { ok, messages })
}

// ============================================
// 备份
// ============================================

/// 单个库用 `VACUUM INTO` 做一致性快照，并记录哈希与完整性
///
/// 源库不存在时返回 `status = SourceMissing` 的产物（阶段 0 里 `cas.db`、
/// `global-cas.db` 可能本来就没有），不视为错误。
pub fn backup_database(
    source: &Path,
    dest: &Path,
    opts: &BaselineBackupOptions,
) -> Result<BackupArtifact, BaselineBackupError> {
    if !source.is_file() {
        return Ok(BackupArtifact::source_missing(source));
    }
    if dest.exists() {
        return Err(BaselineBackupError::DestinationExists(
            dest.display().to_string(),
        ));
    }
    if let Some(parent) = dest.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }

    let before = sha256_of_file(source)?;
    {
        let conn = Connection::open(source)?;
        conn.busy_timeout(opts.busy_timeout)?;
        // PASSIVE checkpoint 失败不致命（被占用或只读介质），快照一致性由 VACUUM INTO 保证
        let _ = conn.execute_batch("PRAGMA wal_checkpoint(PASSIVE);");
        let escaped = dest.to_string_lossy().replace('\'', "''");
        conn.execute_batch(&format!("VACUUM INTO '{escaped}'"))?;
    }
    let after = sha256_of_file(source)?;
    let size_bytes = std::fs::metadata(dest)?.len();

    // FTS5 库的完整性校验可能写入备份副本（倒排索引验证），因此产物哈希
    // 必须在校验之后计算，保证记录的 backup_sha256 与最终文件一致（F-1）。
    let integrity = if opts.verify_integrity {
        let check = verify_integrity(dest)?;
        if !check.ok {
            return Err(BaselineBackupError::IntegrityFailed {
                path: dest.display().to_string(),
                messages: check.messages,
            });
        }
        Some(check)
    } else {
        None
    };
    let backup_sha256 = sha256_of_file(dest)?;

    Ok(BackupArtifact {
        source_path: source.display().to_string(),
        backup_path: Some(dest.display().to_string()),
        status: BackupStatus::Created,
        method: Some(BackupMethod::VacuumInto),
        source_sha256_before: Some(before),
        source_sha256_after: Some(after),
        backup_sha256: Some(backup_sha256),
        size_bytes,
        integrity,
    })
}

/// 批量备份：按传入顺序逐个产出（前项失败即中止，不留下无证据的批次）
pub fn backup_databases(
    sources: &[PathBuf],
    dest_dir: &Path,
    opts: &BaselineBackupOptions,
) -> Result<Vec<BackupArtifact>, BaselineBackupError> {
    let mut artifacts = Vec::with_capacity(sources.len());
    for source in sources {
        let file_name = source
            .file_name()
            .map(|name| name.to_owned())
            .ok_or_else(|| {
                BaselineBackupError::Io(std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    format!("无法从源路径取出文件名: {}", source.display()),
                ))
            })?;
        let dest = dest_dir.join(file_name);
        artifacts.push(backup_database(source, &dest, opts)?);
    }
    Ok(artifacts)
}

// ============================================
// 基线清单
// ============================================

/// 生成阶段 0 基线清单：备份 4 类库 → 在**主库备份副本**上算治理表摘要 → 算分布表
///
/// Args:
///     main_db: 主库路径（`callwarden.db`）
///     registry_db: daemon 注册表（`registry.db`），可为 `None`
///     extra_dbs: 其它需要备份的库（`cas.db`、`global-cas.db` 等，可缺失）
///     dest_dir: 备份输出目录
///     opts: 选项
pub fn build_baseline_manifest(
    main_db: &Path,
    registry_db: Option<&Path>,
    extra_dbs: &[PathBuf],
    dest_dir: &Path,
    opts: &BaselineBackupOptions,
) -> Result<BaselineManifest, BaselineBackupError> {
    std::fs::create_dir_all(dest_dir)?;

    let mut sources: Vec<PathBuf> = vec![main_db.to_path_buf()];
    if let Some(registry) = registry_db {
        sources.push(registry.to_path_buf());
    }
    sources.extend(extra_dbs.iter().cloned());

    let backups = backup_databases(&sources, dest_dir, opts)?;
    let main_backup = backups
        .first()
        .filter(|artifact| artifact.status == BackupStatus::Created)
        .and_then(|artifact| artifact.backup_path.as_deref())
        .map(PathBuf::from);
    let registry_backup = if registry_db.is_some() {
        backups
            .get(1)
            .filter(|artifact| artifact.status == BackupStatus::Created)
            .and_then(|artifact| artifact.backup_path.as_deref())
            .map(PathBuf::from)
    } else {
        None
    };

    // 摘要清单：在备份副本上算，保证「清单」与「备份」是同一份数据
    let (governance_digests, workspace_distribution) = match &main_backup {
        Some(path) => {
            let digests = governance_digests_of(path)?;
            let distribution = {
                let conn = open_readonly(path)?;
                let registry_conn = match &registry_backup {
                    Some(registry_path) => Some(open_readonly(registry_path)?),
                    None => None,
                };
                let distribution_opts = DistributionOptions {
                    probe_git: opts.probe_git,
                    budget: opts.distribution_budget,
                    ..DistributionOptions::default()
                };
                Some(collect_from(
                    &conn,
                    registry_conn.as_ref(),
                    &distribution_opts,
                )?)
            };
            (digests, distribution)
        }
        None => (Vec::new(), None),
    };

    Ok(BaselineManifest {
        generated_at_unix: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|elapsed| elapsed.as_secs())
            .unwrap_or(0),
        backups,
        governance_digests,
        workspace_distribution,
    })
}

/// 在主库（建议为备份副本）上逐表计算治理摘要；缺表跳过
fn governance_digests_of(path: &Path) -> Result<Vec<TableDigest>, BaselineBackupError> {
    let conn = open_readonly(path)?;
    let mut digests = Vec::new();
    for table in GOVERNANCE_TABLES {
        let exists: i64 = conn.query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
            [table],
            |row| row.get(0),
        )?;
        if exists == 0 {
            continue;
        }
        digests.push(governance_table_digest(&conn, table)?);
    }
    Ok(digests)
}

// ============================================
// 单元测试
// ============================================

#[cfg(test)]
mod tests {
    use super::*;

    /// 建一个小主库：G 层表 tasks / task_steps / workspaces + 一张 K 层表 symbols
    fn build_main_db(dir: &Path) -> PathBuf {
        let path = dir.join("callwarden.db");
        let conn = Connection::open(&path).expect("创建主库");
        conn.execute_batch(
            "CREATE TABLE workspaces (id INTEGER PRIMARY KEY, root_path TEXT);
             CREATE TABLE tasks (id TEXT PRIMARY KEY, title TEXT);
             CREATE TABLE task_steps (id TEXT PRIMARY KEY, task_id TEXT);
             CREATE TABLE file_instances (
                 id INTEGER PRIMARY KEY,
                 workspace_id INTEGER,
                 rel_path TEXT,
                 current_content_hash TEXT
             );
             CREATE TABLE symbols (
                 id INTEGER PRIMARY KEY,
                 file_instance_id INTEGER,
                 name TEXT
             );
             CREATE TABLE calls (id INTEGER PRIMARY KEY, caller_id INTEGER);
             INSERT INTO workspaces (id, root_path) VALUES (1, '/proj/a');
             INSERT INTO tasks (id, title) VALUES ('t1', '第一个任务'), ('t2', '第二个任务');
             INSERT INTO task_steps (id, task_id) VALUES ('s1', 't1');
             INSERT INTO symbols (id, file_instance_id, name) VALUES (1, 1, 'f');",
        )
        .expect("写入主库测试数据");
        path
    }

    fn opts() -> BaselineBackupOptions {
        BaselineBackupOptions {
            probe_git: false,
            ..BaselineBackupOptions::default()
        }
    }

    /// SHA-256 与已知向量一致
    #[test]
    fn sha256_of_file_matches_known_vector() {
        let dir = tempfile::tempdir().expect("临时目录");
        let file = dir.path().join("hello.txt");
        std::fs::write(&file, b"hello").expect("写文件");
        assert_eq!(
            sha256_of_file(&file).expect("算哈希"),
            "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824"
        );
    }

    /// 备份产物：可打开、integrity ok、内容完整、源文件未被修改
    #[test]
    fn backup_creates_consistent_snapshot() {
        let dir = tempfile::tempdir().expect("临时目录");
        let source = build_main_db(dir.path());
        let dest = dir.path().join("backup").join("callwarden.db");

        let artifact = backup_database(&source, &dest, &opts()).expect("备份必须成功");
        assert_eq!(artifact.status, BackupStatus::Created);
        assert_eq!(artifact.method, Some(BackupMethod::VacuumInto));
        assert_eq!(artifact.backup_path.as_deref(), Some(dest.to_str().unwrap()));
        assert!(artifact.size_bytes > 0);
        assert_eq!(
            artifact.source_sha256_before, artifact.source_sha256_after,
            "静止库在备份前后哈希必须一致"
        );
        assert_eq!(
            artifact.backup_sha256.as_deref(),
            Some(sha256_of_file(&dest).expect("备份哈希").as_str()),
            "产物记录的哈希必须与文件一致"
        );
        let integrity = artifact.integrity.expect("默认必须校验完整性");
        assert!(integrity.ok, "integrity_check 必须返回 ok: {integrity:?}");

        // 备份内容与源一致
        let conn = open_readonly(&dest).expect("备份必须可打开");
        let tasks: i64 = conn
            .query_row("SELECT COUNT(*) FROM tasks", [], |row| row.get(0))
            .expect("读备份");
        assert_eq!(tasks, 2);
    }

    /// 源库不存在：登记为 SourceMissing，不创建文件、不报错
    #[test]
    fn missing_source_is_recorded_not_fatal() {
        let dir = tempfile::tempdir().expect("临时目录");
        let source = dir.path().join("cas.db");
        let dest = dir.path().join("backup").join("cas.db");

        let artifact = backup_database(&source, &dest, &opts()).expect("缺失源不得视为失败");
        assert_eq!(artifact.status, BackupStatus::SourceMissing);
        assert!(artifact.backup_path.is_none());
        assert!(artifact.backup_sha256.is_none());
        assert!(!dest.exists(), "缺失源不得凭空造出备份文件");
    }

    /// 目标已存在：拒绝覆盖既有基线证据
    #[test]
    fn existing_destination_is_rejected() {
        let dir = tempfile::tempdir().expect("临时目录");
        let source = build_main_db(dir.path());
        let dest = dir.path().join("exists.db");
        std::fs::write(&dest, b"old evidence").expect("造一个旧文件");

        match backup_database(&source, &dest, &opts()) {
            Err(BaselineBackupError::DestinationExists(path)) => {
                assert!(path.ends_with("exists.db"));
            }
            other => panic!("期望 DestinationExists，实际 {other:?}"),
        }
        assert_eq!(
            std::fs::read(&dest).expect("读旧文件"),
            b"old evidence",
            "拒绝覆盖时必须保留原文件"
        );
    }

    /// 完整性校验：正常库返回单行 ok
    #[test]
    fn verify_integrity_on_healthy_db() {
        let dir = tempfile::tempdir().expect("临时目录");
        let source = build_main_db(dir.path());
        let check = verify_integrity(&source).expect("校验必须成功");
        assert!(check.ok);
        assert_eq!(check.messages, vec!["ok".to_string()]);
    }

    /// 基线清单：备份 2 个库 + 摘要只覆盖存在的 G 层表 + 分布表有行
    #[test]
    fn baseline_manifest_covers_backups_digests_and_distribution() {
        let dir = tempfile::tempdir().expect("临时目录");
        let main_db = build_main_db(dir.path());
        let registry = dir.path().join("registry.db");
        Connection::open(&registry)
            .expect("创建注册表")
            .execute_batch(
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
                 );
                 INSERT INTO daemon_workspaces
                     (workspace_instance_id, owner_uid, client_view_root, host_real_root,
                      registered_at, last_active_at)
                 VALUES ('inst-a', 0, '/proj/a', '/proj/a', 0.0, 0.0);",
            )
            .expect("写入注册表");
        let backup_dir = dir.path().join("baseline");

        let manifest = build_baseline_manifest(&main_db, Some(&registry), &[], &backup_dir, &opts())
            .expect("基线清单必须成功");

        assert_eq!(manifest.backups.len(), 2, "主库 + 注册表");
        assert!(manifest
            .backups
            .iter()
            .all(|artifact| artifact.status == BackupStatus::Created));
        assert!(manifest.generated_at_unix > 0);

        let tables: Vec<&str> = manifest
            .governance_digests
            .iter()
            .map(|digest| digest.table.as_str())
            .collect();
        assert!(tables.contains(&"tasks"), "必须包含 tasks: {tables:?}");
        assert!(tables.contains(&"task_steps"));
        assert!(tables.contains(&"workspaces"));
        assert!(
            !tables.contains(&"symbols"),
            "K 层表不得进入治理摘要清单: {tables:?}"
        );
        assert!(
            tables.len() < GOVERNANCE_TABLES.len(),
            "缺表必须跳过而不是伪造摘要"
        );

        let distribution = manifest
            .workspace_distribution
            .expect("主库备份存在时必须产出分布表");
        assert_eq!(distribution.rows.len(), 2, "1 个 registry 行 + 1 个 main_db 行");
        assert_eq!(distribution.metrics.registry_rows, 1);
        assert_eq!(distribution.metrics.file_instances_rows, 0);
    }

    /// 主库缺失：清单仍产出，但无摘要、无分布表
    #[test]
    fn manifest_without_main_db_has_no_digests() {
        let dir = tempfile::tempdir().expect("临时目录");
        let missing = dir.path().join("nope.db");
        let backup_dir = dir.path().join("baseline");
        let manifest =
            build_baseline_manifest(&missing, None, &[], &backup_dir, &opts()).expect("清单必须成功");
        assert_eq!(manifest.backups.len(), 1);
        assert_eq!(manifest.backups[0].status, BackupStatus::SourceMissing);
        assert!(manifest.governance_digests.is_empty());
        assert!(manifest.workspace_distribution.is_none());
    }
}
