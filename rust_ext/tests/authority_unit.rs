//! 指纹单元测试（tasks.md 5.7）。
//!
//! 覆盖：
//! - `CW_DAEMON_AUTHORITY_ID` pin 优先级高于算出的指纹（Req 12.6 / 15.3 回滚手段）；
//! - 缺少 `db_uuid`（库不存在 / 空库 / 有表无行 / 空值）一律 fail-closed 为
//!   `E_AUTHORITY_DB_UUID_MISSING`，绝不回退内容指纹（Req 12.10）；
//! - 文件身份可用性：可用时进入指纹，不可用时标记降级并以空串参与（Req 12.2 附带语义）。
//!
//! **Validates: Requirements 12.2, 12.6, 12.7, 12.8, 12.10**

use std::sync::Mutex;

use callwarden_core::daemon::authority_service::{
    AuthorityService, AUTHORITY_META_DDL, E_AUTHORITY_DB_UUID_MISSING,
};
use callwarden_core::daemon::dispatch::{authority_id_from_env, DaemonState};
use rusqlite::Connection;

/// 本测试二进制内串行化环境变量修改（仅本文件使用）。
static ENV_LOCK: Mutex<()> = Mutex::new(());

const PIN_ENV: &str = "CW_DAEMON_AUTHORITY_ID";
const TASK_DB_ENV: &str = "CW_DAEMON_TASK_DB";
const SWITCH_ENV: &str = "CW_STAGE1_AUTHORITY_FINGERPRINT";

struct EnvRestore {
    saved: Vec<(&'static str, Option<std::ffi::OsString>)>,
}

impl EnvRestore {
    fn capture(keys: &[&'static str]) -> Self {
        Self {
            saved: keys
                .iter()
                .map(|key| (*key, std::env::var_os(key)))
                .collect(),
        }
    }
}

impl Drop for EnvRestore {
    fn drop(&mut self) {
        for (key, value) in self.saved.drain(..) {
            match value {
                Some(v) => std::env::set_var(key, v),
                None => std::env::remove_var(key),
            }
        }
    }
}

fn init_service(dir: &std::path::Path) -> (std::path::PathBuf, AuthorityService) {
    let path = dir.join("governance.db");
    let service = AuthorityService::new(&path);
    service.init_authority_meta().expect("初始化 authority_meta");
    (path, service)
}

#[test]
fn pin_overrides_computed_governance_fingerprint() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|err| err.into_inner());
    let _restore = EnvRestore::capture(&[PIN_ENV, TASK_DB_ENV, SWITCH_ENV]);

    let dir = tempfile::tempdir().expect("tempdir");
    let (path, service) = init_service(dir.path());
    let computed = service.governance_fingerprint().expect("指纹").hex;

    std::env::set_var(TASK_DB_ENV, &path);
    std::env::remove_var(SWITCH_ENV);
    std::env::remove_var(PIN_ENV);

    let unpinned = authority_id_from_env();
    assert!(
        unpinned.ends_with(&computed),
        "未 pin 时 authority 必须以算出的指纹结尾：{unpinned} vs {computed}"
    );
    let state = DaemonState::default();
    assert_eq!(
        state.authority_id, unpinned,
        "default() 与独立派生必须一致"
    );
    assert_eq!(state.task_db_fingerprint, computed);

    // pin 优先级最高（回滚/迁移期保持客户端连续性的手段）
    std::env::set_var(PIN_ENV, "pinned-authority-id-for-test");
    assert_eq!(authority_id_from_env(), "pinned-authority-id-for-test");
    let pinned_state = DaemonState::default();
    assert_eq!(pinned_state.authority_id, "pinned-authority-id-for-test");
    assert_eq!(
        pinned_state.task_db_fingerprint, computed,
        "pin 只覆盖 authority，不改变上报的指纹字段"
    );

    // 移除 pin 后恢复为计算值
    std::env::remove_var(PIN_ENV);
    assert_eq!(authority_id_from_env(), unpinned);
}

#[test]
fn missing_db_uuid_refuses_startup_in_all_shapes() {
    let dir = tempfile::tempdir().expect("tempdir");

    // 形态 1：库文件不存在
    let absent = AuthorityService::new(dir.path().join("absent.db"));
    let err = absent.governance_fingerprint().expect_err("不存在必须拒绝");
    assert_eq!(err.code(), E_AUTHORITY_DB_UUID_MISSING);

    // 形态 2：空库（无 authority_meta 表）
    let empty_path = dir.path().join("empty.db");
    Connection::open(&empty_path).expect("create");
    let err = AuthorityService::new(&empty_path)
        .governance_fingerprint()
        .expect_err("未初始化必须拒绝");
    assert_eq!(err.code(), E_AUTHORITY_DB_UUID_MISSING);

    // 形态 3：有表但缺 db_uuid 行
    let bare_path = dir.path().join("bare.db");
    let conn = Connection::open(&bare_path).expect("create");
    conn.execute_batch(AUTHORITY_META_DDL).expect("ddl");
    drop(conn);
    let err = AuthorityService::new(&bare_path)
        .governance_fingerprint()
        .expect_err("缺行必须拒绝");
    assert_eq!(err.code(), E_AUTHORITY_DB_UUID_MISSING);

    // 形态 4：db_uuid 为空串
    let blank_path = dir.path().join("blank.db");
    let conn = Connection::open(&blank_path).expect("create");
    conn.execute_batch(AUTHORITY_META_DDL).expect("ddl");
    conn.execute(
        "INSERT INTO authority_meta (key, value) VALUES ('db_uuid', ''), ('restore_epoch', '0')",
        [],
    )
    .expect("insert");
    drop(conn);
    let err = AuthorityService::new(&blank_path)
        .governance_fingerprint()
        .expect_err("空 uuid 必须拒绝");
    assert_eq!(err.code(), E_AUTHORITY_DB_UUID_MISSING);

    // 拒绝时绝不返回内容指纹（错误码即 fail-closed 证据）
    assert_eq!(err.message().contains("db_uuid"), true);
}

#[test]
fn file_identity_participates_or_is_marked_degraded() {
    let dir = tempfile::tempdir().expect("tempdir");
    let (path, service) = init_service(dir.path());
    let first = service.governance_fingerprint().expect("指纹");

    if first.file_identity_degraded {
        assert!(
            first.file_identity.is_empty(),
            "降级时必须用空串参与指纹（Req 12.2 附带语义）"
        );
    } else {
        assert!(
            !first.file_identity.is_empty(),
            "可用时文件身份必须进入指纹组成"
        );
        // 复制到另一路径 → 文件身份与 canonical 路径都变 → 指纹必须变
        let copy = dir.path().join("copy.db");
        std::fs::copy(&path, &copy).expect("复制");
        let copied = AuthorityService::new(&copy)
            .governance_fingerprint()
            .expect("副本指纹");
        assert_ne!(first.hex, copied.hex);
        assert_ne!(first.file_identity, copied.file_identity);
    }
}

#[test]
fn restore_epoch_bumps_fingerprint_and_is_monotonic() {
    let dir = tempfile::tempdir().expect("tempdir");
    let (_path, service) = init_service(dir.path());
    let initial = service.governance_fingerprint().expect("初始指纹").hex;
    let mut previous = initial.clone();
    for expected_epoch in 1..=3 {
        let epoch = service.on_restore_from_backup().expect("epoch++");
        assert_eq!(epoch, expected_epoch);
        let current = service.governance_fingerprint().expect("指纹").hex;
        assert_ne!(current, previous, "每次恢复都必须产生新指纹");
        previous = current;
    }
    assert_ne!(previous, initial);
}
