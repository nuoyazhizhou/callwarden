//! AuthorityService：治理库指纹与 authority 元数据（design §6.6，Req 12.1–12.5,
//! 12.7, 12.8, 12.10）。
//!
//! # 为什么改
//!
//! 现行 `task_db_fingerprint_from_env()`（`daemon::dispatch`）对 `callwarden.db` 与
//! `-wal` 做**一次流式全量 SHA-256**，代价是 O(库大小)：1.6 GB 库在 daemon 启动时
//! 要读满整库（F-01），且内容一变指纹就变（F-02），把「库的身份」退化成「库的内容」。
//!
//! 新算法为 **O(1)**：只读 `authority_meta` 的两行（`db_uuid` / `restore_epoch`）
//! 与文件身份，**绝不打开 `graph.db`**，也不对任何库做内容哈希。
//!
//! # 指纹组成（长度前缀拼接，避免歧义）
//!
//! `sha256("cw-governance-fp/v2" ‖ canonical(gov_path) ‖ db_uuid ‖ restore_epoch ‖ file_id)`
//!
//! 输出保持 64 位小写 hex，因此 `authority_id = host/platform/user/fingerprint` 的
//! 格式与 `CW_DAEMON_AUTHORITY_ID` pin 语义完全不变（Req 12.5）。
//!
//! # 性质
//!
//! - 同一文件正常写入（含 WAL 提交）→ 指纹不变（与现行行为相反，见风险 R-03）；
//! - 复制文件到另一路径 → canonical path 与文件身份都变 → 指纹变（Req 12.3）；
//! - 从备份恢复 → `restore_epoch` 加一 → 指纹变，旧 pin 失效（Req 12.4）；
//! - 缺少 `db_uuid` → **拒绝启动**（`E_AUTHORITY_DB_UUID_MISSING`，Req 12.10），
//!   绝不回退到内容哈希或空指纹；
//! - 文件身份不可用（网络盘 / 不支持的文件系统）→ 用空串并在结果中标记降级
//!   （`file_identity_degraded`），由调用方记录日志。

use std::path::{Path, PathBuf};

use rusqlite::{params, Connection, OpenFlags};
use sha2::{Digest, Sha256};

use super::identity::IdentityError;
use super::identity::path_canon::canonicalize_root;

/// `authority_meta` 缺少 `db_uuid`（未初始化或迁移未执行）→ daemon 必须拒绝启动。
pub const E_AUTHORITY_DB_UUID_MISSING: &str = "E_AUTHORITY_DB_UUID_MISSING";
/// `authority_meta` 无法读取（表损坏、权限不足等）。
pub const E_AUTHORITY_META_UNREADABLE: &str = "E_AUTHORITY_META_UNREADABLE";
/// 初始化 `authority_meta` 失败（无法创建表 / CSPRNG 失败）。
pub const E_AUTHORITY_INIT_FAILED: &str = "E_AUTHORITY_INIT_FAILED";
/// 递增 `restore_epoch` 失败。
pub const E_AUTHORITY_RESTORE_FAILED: &str = "E_AUTHORITY_RESTORE_FAILED";

/// `authority_meta` 表 DDL（design §3.4；`key` 为 PRIMARY KEY）。
pub const AUTHORITY_META_DDL: &str = r#"
CREATE TABLE IF NOT EXISTS authority_meta (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
"#;

/// 指纹域分隔前缀（v2 = 非内容指纹；v1 内容指纹已废弃）。
const FINGERPRINT_DOMAIN: &str = "cw-governance-fp/v2";

/// 一次指纹计算的完整结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GovernanceFingerprint {
    /// 64 位小写 hex（对外契约不变）
    pub hex: String,
    /// canonical 后的治理库路径
    pub canonical_path: String,
    /// 文件身份（Windows 卷序列号 + 文件索引；Unix dev:ino）；不可用时为空串
    pub file_identity: String,
    /// `authority_meta.restore_epoch` 的原始文本（缺键时为空串）
    pub restore_epoch: String,
    /// 文件身份不可用，已降级为空串（调用方必须记录日志）
    pub file_identity_degraded: bool,
}

impl GovernanceFingerprint {
    /// 指纹本体（便于 `authority_id` 拼接）。
    pub fn as_str(&self) -> &str {
        &self.hex
    }
}

/// 治理库指纹服务。
#[derive(Debug, Clone)]
pub struct AuthorityService {
    gov_path: PathBuf,
}

impl AuthorityService {
    /// 绑定治理库路径（不打开连接）。
    pub fn new(gov_path: impl Into<PathBuf>) -> Self {
        Self {
            gov_path: gov_path.into(),
        }
    }

    /// 治理库路径。
    pub fn gov_path(&self) -> &Path {
        &self.gov_path
    }

    /// 计算 governance 指纹（O(1)，不读 `graph.db`，不做内容哈希）。
    ///
    /// 缺少 `db_uuid` 时返回 `E_AUTHORITY_DB_UUID_MISSING`（调用方须拒绝启动）。
    pub fn governance_fingerprint(&self) -> Result<GovernanceFingerprint, IdentityError> {
        let canonical = canonicalize_root(&self.gov_path.to_string_lossy()).map_err(|err| {
            IdentityError::new(
                E_AUTHORITY_DB_UUID_MISSING,
                format!(
                    "治理库 {} 不存在或不可规范化（{}），拒绝启动；请运行初始化/迁移",
                    self.gov_path.display(),
                    err
                ),
            )
        })?;

        let file_identity = os_file_identity(&canonical);
        let degraded = file_identity.is_none();
        let file_identity = file_identity.unwrap_or_default();

        let conn = Connection::open_with_flags(
            &canonical,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .map_err(|err| {
            IdentityError::new(
                E_AUTHORITY_META_UNREADABLE,
                format!("无法以只读方式打开治理库 {}: {}", canonical, err),
            )
        })?;

        let db_uuid = read_meta(&conn, "db_uuid")?;
        let db_uuid = db_uuid.ok_or_else(|| {
            IdentityError::new(
                E_AUTHORITY_DB_UUID_MISSING,
                format!(
                    "治理库 {} 的 authority_meta 缺少 db_uuid，拒绝启动；请运行迁移工具 init_authority_meta",
                    canonical
                ),
            )
        })?;
        if db_uuid.trim().is_empty() {
            return Err(IdentityError::new(
                E_AUTHORITY_DB_UUID_MISSING,
                format!("治理库 {} 的 db_uuid 为空，拒绝启动", canonical),
            ));
        }
        let restore_epoch = read_meta(&conn, "restore_epoch")?.unwrap_or_default();
        drop(conn);

        let mut hasher = Sha256::new();
        for part in [
            FINGERPRINT_DOMAIN,
            canonical.as_str(),
            db_uuid.as_str(),
            restore_epoch.as_str(),
            file_identity.as_str(),
        ] {
            hasher.update((part.len() as u64).to_be_bytes());
            hasher.update(part.as_bytes());
        }
        Ok(GovernanceFingerprint {
            hex: format!("{:x}", hasher.finalize()),
            canonical_path: canonical,
            file_identity,
            restore_epoch,
            file_identity_degraded: degraded,
        })
    }

    /// 初始化 `authority_meta`（治理库首次创建时调用一次；迁移工具同样调用）。
    ///
    /// `db_uuid` 用 **OS CSPRNG** 生成的 UUID v4（不使用时间 / PID / 主机名）。
    /// 已存在时 `INSERT OR IGNORE` 不覆盖（幂等）。
    pub fn init_authority_meta(&self) -> Result<String, IdentityError> {
        let mut conn = Connection::open(&self.gov_path).map_err(|err| {
            IdentityError::new(
                E_AUTHORITY_INIT_FAILED,
                format!("无法打开治理库 {}: {}", self.gov_path.display(), err),
            )
        })?;
        let tx = conn.transaction().map_err(|err| {
            IdentityError::new(
                E_AUTHORITY_INIT_FAILED,
                format!("无法开启事务: {}", err),
            )
        })?;
        tx.execute_batch(AUTHORITY_META_DDL).map_err(|err| {
            IdentityError::new(
                E_AUTHORITY_INIT_FAILED,
                format!("创建 authority_meta 失败: {}", err),
            )
        })?;
        let uuid = random_uuid_v4()?;
        tx.execute(
            "INSERT OR IGNORE INTO authority_meta (key, value) VALUES ('db_uuid', ?1)",
            params![uuid],
        )
        .map_err(|err| {
            IdentityError::new(E_AUTHORITY_INIT_FAILED, format!("写入 db_uuid 失败: {}", err))
        })?;
        tx.execute(
            "INSERT OR IGNORE INTO authority_meta (key, value) VALUES ('restore_epoch', '0')",
            [],
        )
        .map_err(|err| {
            IdentityError::new(
                E_AUTHORITY_INIT_FAILED,
                format!("写入 restore_epoch 失败: {}", err),
            )
        })?;
        tx.commit().map_err(|err| {
            IdentityError::new(E_AUTHORITY_INIT_FAILED, format!("提交失败: {}", err))
        })?;
        let stored = read_meta(&conn, "db_uuid")?.unwrap_or_default();
        Ok(stored)
    }

    /// 从备份恢复后调用：`restore_epoch += 1`（使旧 pin 失效，Req 12.4）。
    pub fn on_restore_from_backup(&self) -> Result<i64, IdentityError> {
        let conn = Connection::open(&self.gov_path).map_err(|err| {
            IdentityError::new(
                E_AUTHORITY_RESTORE_FAILED,
                format!("无法打开治理库 {}: {}", self.gov_path.display(), err),
            )
        })?;
        let updated = conn
            .execute(
                "UPDATE authority_meta
                    SET value = CAST(CAST(value AS INTEGER) + 1 AS TEXT)
                  WHERE key = 'restore_epoch'",
                [],
            )
            .map_err(|err| {
                IdentityError::new(
                    E_AUTHORITY_RESTORE_FAILED,
                    format!("递增 restore_epoch 失败: {}", err),
                )
            })?;
        if updated == 0 {
            return Err(IdentityError::new(
                E_AUTHORITY_RESTORE_FAILED,
                "authority_meta 缺少 restore_epoch，拒绝在未初始化库上执行恢复标记",
            ));
        }
        let epoch = read_meta(&conn, "restore_epoch")?.unwrap_or_default();
        epoch.parse::<i64>().map_err(|err| {
            IdentityError::new(
                E_AUTHORITY_RESTORE_FAILED,
                format!("restore_epoch 不是整数: {:?} ({})", epoch, err),
            )
        })
    }
}

/// 读取 `authority_meta` 单键（缺表视为「没有该键」，交由调用方判定错误语义）。
fn read_meta(conn: &Connection, key: &str) -> Result<Option<String>, IdentityError> {
    match conn.query_row(
        "SELECT value FROM authority_meta WHERE key = ?1",
        params![key],
        |row| row.get::<_, String>(0),
    ) {
        Ok(value) => Ok(Some(value)),
        Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
        Err(err) => {
            // 表不存在 = 库未初始化（仍是「缺少 db_uuid」语义，不降级为内容指纹）
            let text = err.to_string();
            if text.contains("no such table") {
                return Ok(None);
            }
            Err(IdentityError::new(
                E_AUTHORITY_META_UNREADABLE,
                format!("读取 authority_meta.{} 失败: {}", key, err),
            ))
        }
    }
}

/// 生成 UUID v4（OS CSPRNG，Req 12.7）。
fn random_uuid_v4() -> Result<String, IdentityError> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|err| {
        IdentityError::new(
            E_AUTHORITY_INIT_FAILED,
            format!("OS CSPRNG 失败，无法生成 db_uuid: {}", err),
        )
    })?;
    bytes[6] = (bytes[6] & 0x0f) | 0x40; // version 4
    bytes[8] = (bytes[8] & 0x3f) | 0x80; // RFC 4122 variant
    let hex: String = bytes.iter().map(|b| format!("{:02x}", b)).collect();
    Ok(format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    ))
}

/// 文件身份：Windows 卷序列号 + 文件索引；Unix (st_dev, st_ino)。
///
/// 不可用时返回 `None`（调用方用空串并标记降级）。
#[cfg(windows)]
fn os_file_identity(path: &str) -> Option<String> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;

    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, GetFileInformationByHandleEx, FileIdInfo, FILE_FLAG_BACKUP_SEMANTICS,
        FILE_ID_INFO, FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
        OPEN_EXISTING,
    };

    let wide: Vec<u16> = OsStr::new(path)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    // SAFETY: 指针指向本函数栈上有效内存；句柄在返回前关闭。
    unsafe {
        let handle = CreateFileW(
            wide.as_ptr(),
            FILE_READ_ATTRIBUTES,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            std::ptr::null(),
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS,
            std::ptr::null_mut(),
        );
        if handle == INVALID_HANDLE_VALUE {
            return None;
        }
        let mut info: FILE_ID_INFO = std::mem::zeroed();
        let ok = GetFileInformationByHandleEx(
            handle,
            FileIdInfo,
            &mut info as *mut FILE_ID_INFO as *mut core::ffi::c_void,
            std::mem::size_of::<FILE_ID_INFO>() as u32,
        );
        CloseHandle(handle);
        if ok == 0 {
            return None;
        }
        let file_id: String = info
            .FileId
            .Identifier
            .iter()
            .map(|b| format!("{:02x}", b))
            .collect();
        Some(format!("{:016x}:{}", info.VolumeSerialNumber, file_id))
    }
}

#[cfg(unix)]
fn os_file_identity(path: &str) -> Option<String> {
    use std::os::unix::fs::MetadataExt;
    let meta = std::fs::metadata(path).ok()?;
    Some(format!("{:x}:{:x}", meta.dev(), meta.ino()))
}

#[cfg(not(any(windows, unix)))]
fn os_file_identity(_path: &str) -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn init_temp_gov() -> (tempfile::TempDir, PathBuf, AuthorityService) {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("governance.db");
        let service = AuthorityService::new(&path);
        service.init_authority_meta().expect("初始化 authority_meta");
        (dir, path, service)
    }

    #[test]
    fn init_writes_uuid_v4_and_epoch_zero() {
        let (_dir, path, service) = init_temp_gov();
        let conn = Connection::open(&path).expect("open");
        let uuid: String = conn
            .query_row(
                "SELECT value FROM authority_meta WHERE key = 'db_uuid'",
                [],
                |row| row.get(0),
            )
            .expect("db_uuid");
        let epoch: String = conn
            .query_row(
                "SELECT value FROM authority_meta WHERE key = 'restore_epoch'",
                [],
                |row| row.get(0),
            )
            .expect("restore_epoch");
        assert_eq!(epoch, "0");
        assert_eq!(uuid.len(), 36, "UUID v4 文本长度");
        assert_eq!(uuid.as_bytes()[14], b'4', "version 4");
        let variant = uuid.as_bytes()[19];
        assert!(
            variant == b'8' || variant == b'9' || variant == b'a' || variant == b'b',
            "RFC 4122 variant: {}",
            variant as char
        );
        // 幂等：再次初始化不覆盖 uid
        let again = service.init_authority_meta().expect("重复初始化");
        assert_eq!(again, uuid);
    }

    #[test]
    fn fingerprint_is_64_lower_hex_and_stable_across_writes() {
        let (_dir, path, service) = init_temp_gov();
        let first = service.governance_fingerprint().expect("fingerprint");
        assert_eq!(first.hex.len(), 64);
        assert!(first
            .hex
            .chars()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));

        // 同库写入（新表 + 数据 + WAL 提交）后指纹不变（Req 12.2 / R-03 语义）
        let conn = Connection::open(&path).expect("open");
        conn.execute_batch(
            "CREATE TABLE demo (id INTEGER PRIMARY KEY, payload BLOB);
             INSERT INTO demo (payload) VALUES (randomblob(4096));",
        )
        .expect("写入");
        drop(conn);
        let second = service.governance_fingerprint().expect("fingerprint 2");
        assert_eq!(first.hex, second.hex, "内容变化不得改变治理库指纹");
    }

    #[test]
    fn fingerprint_changes_when_file_is_copied() {
        let (_dir, path, service) = init_temp_gov();
        let before = service.governance_fingerprint().expect("fingerprint");
        let copy = path.with_file_name("governance-copy.db");
        std::fs::copy(&path, &copy).expect("复制");
        let copied = AuthorityService::new(&copy)
            .governance_fingerprint()
            .expect("copy fingerprint");
        assert_ne!(
            before.hex, copied.hex,
            "Req 12.3：不同路径/文件身份必须是不同库"
        );
    }

    #[test]
    fn restore_from_backup_changes_fingerprint() {
        let (_dir, _path, service) = init_temp_gov();
        let before = service.governance_fingerprint().expect("fingerprint");
        let epoch = service.on_restore_from_backup().expect("恢复标记");
        assert_eq!(epoch, 1);
        let after = service.governance_fingerprint().expect("fingerprint after");
        assert_ne!(before.hex, after.hex, "Req 12.4：恢复后指纹必须变化");
        assert_eq!(after.restore_epoch, "1");
        assert_eq!(service.on_restore_from_backup().expect("再次恢复"), 2);
    }

    #[test]
    fn missing_db_uuid_refuses_startup() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("governance.db");
        let service = AuthorityService::new(&path);
        // 文件不存在
        let err = service.governance_fingerprint().expect_err("不存在必须拒绝");
        assert_eq!(err.code(), E_AUTHORITY_DB_UUID_MISSING);

        // 存在但没有 authority_meta 表
        Connection::open(&path).expect("create empty db");
        let err = service.governance_fingerprint().expect_err("未初始化必须拒绝");
        assert_eq!(err.code(), E_AUTHORITY_DB_UUID_MISSING);

        // 表存在但缺 db_uuid
        let conn = Connection::open(&path).expect("open");
        conn.execute_batch(AUTHORITY_META_DDL).expect("ddl");
        drop(conn);
        let err = service.governance_fingerprint().expect_err("缺 db_uuid 必须拒绝");
        assert_eq!(err.code(), E_AUTHORITY_DB_UUID_MISSING);
    }

    #[test]
    fn restore_on_uninitialized_db_fails_closed() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("governance.db");
        Connection::open(&path).expect("create empty db");
        let service = AuthorityService::new(&path);
        let err = service.on_restore_from_backup().expect_err("未初始化必须拒绝");
        assert_eq!(err.code(), E_AUTHORITY_RESTORE_FAILED);
    }

    #[test]
    fn file_identity_is_reported_or_marked_degraded() {
        let (_dir, _path, service) = init_temp_gov();
        let fp = service.governance_fingerprint().expect("fingerprint");
        if fp.file_identity_degraded {
            assert!(fp.file_identity.is_empty(), "降级时文件身份必须为空串");
        } else {
            assert!(!fp.file_identity.is_empty(), "可用时必须给出文件身份");
        }
    }
}
