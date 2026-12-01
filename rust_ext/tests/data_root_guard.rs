//! 数据根与测试隔离属性测试（tasks.md 3.7 / Property 19 / CP-19，Requirements 11.2）
//!
//! 被测对象：
//! - `callwarden_core::daemon::guards::test_client_guard`（client_class × data_class × 写 RPC）
//! - `callwarden_core::daemon::data_root`（`data_root.json` 分类语义）
//!
//! CP-19 原文：∀ `client_class=test` 的写请求，发往 `data_class=production` 的
//! daemon 时被拒绝，且不改变任何表。
//!
//! 本文件不引入 proptest 依赖（`Cargo.toml` 不在本 step 白名单），改为固定种子的
//! 确定性伪随机生成器 + 多轮迭代（≥100）：失败时可按种子与迭代号复现。
//! 「不改变任何表」用真实 SQLite 文件在调用前后 SHA-256 相等证明。

use std::path::Path;

use serde_json::json;
use sha2::{Digest, Sha256};
use tempfile::TempDir;

use callwarden_core::daemon::data_root::{self, DataClass, DataRootMarker};
use callwarden_core::daemon::guards::test_client_guard::{
    self as guard, ClientClass, E_TEST_CLIENT_ON_PRODUCTION,
};

/// 属性迭代次数（CI `check_property_coverage.py` 要求 ≥100）
const ITERATIONS: usize = 128;

/// 确定性线性同余伪随机数（失败可复现，无需外部依赖）
struct Lcg(u64);

impl Lcg {
    fn new(seed: u64) -> Self {
        Self(
            seed.wrapping_mul(2862933555777941757)
                .wrapping_add(3037000493),
        )
    }

    fn next_u64(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        self.0 >> 11
    }

    fn below(&mut self, upper: u64) -> u64 {
        if upper == 0 {
            0
        } else {
            self.next_u64() % upper
        }
    }

    fn pick<'a>(&mut self, items: &'a [&'a str]) -> &'a str {
        items[self.below(items.len() as u64) as usize]
    }
}

/// 路由矩阵中已知的写 RPC（含治理写）
const WRITE_METHODS: &[&str] = &[
    "task.report",
    "task.next",
    "task.handoff",
    "workspace.register",
    "verdict.submit",
    "evidence.append",
];

/// 路由矩阵中已知的只读 RPC
const READ_METHODS: &[&str] = &["query.stats", "get_stats", "lease.status", "role_view.get"];

fn sha256_file(path: &Path) -> String {
    let bytes = std::fs::read(path).expect("读取文件");
    let mut hasher = Sha256::new();
    hasher.update(&bytes);
    format!("{:x}", hasher.finalize())
}

/// CP-19 主性质：test 客户端 + production 数据根 + 写 RPC ⇒ 必须拒绝；
/// 其余组合不得误伤。
#[test]
fn cp19_test_client_writes_are_rejected_on_production_root() {
    let mut rng = Lcg::new(0xC0FF_EE19);
    for iteration in 0..ITERATIONS {
        let write_method = rng.pick(WRITE_METHODS);
        let read_method = rng.pick(READ_METHODS);

        // 1) 必须拒绝：production + test + 写
        let violation = guard::violation(DataClass::Production, ClientClass::Test, write_method)
            .unwrap_or_else(|| {
                panic!("iteration {iteration}: {write_method} 未被拒绝（CP-19 违反）")
            });
        assert_eq!(violation.code, E_TEST_CLIENT_ON_PRODUCTION);

        // 2) 生产客户端写生产根：放行（不得误伤）
        assert_eq!(
            guard::violation(DataClass::Production, ClientClass::Production, write_method),
            None,
            "iteration {iteration}: 生产客户端被误伤"
        );

        // 3) test 客户端写 test 根：放行（隔离数据根本身允许测试写）
        assert_eq!(
            guard::violation(DataClass::Test, ClientClass::Test, write_method),
            None,
            "iteration {iteration}: 测试数据根上的测试写被误伤"
        );

        // 4) test 客户端读生产根：放行（只读不污染）
        assert_eq!(
            guard::violation(DataClass::Production, ClientClass::Test, read_method),
            None,
            "iteration {iteration}: 只读请求被误伤"
        );
    }
}

/// CP-19 未登记 method：fail-closed 视为写，test 客户端发往生产根必须被拒绝。
#[test]
fn cp19_unregistered_method_fails_closed_as_write() {
    let mut rng = Lcg::new(0xDEAD_BEEF);
    for iteration in 0..ITERATIONS {
        let method = format!("unregistered.method.{}", rng.below(1_000));
        let violation = guard::violation(DataClass::Production, ClientClass::Test, &method)
            .unwrap_or_else(|| panic!("iteration {iteration}: 未登记 method 未被 fail-closed"));
        assert_eq!(violation.code, E_TEST_CLIENT_ON_PRODUCTION);
    }
}

/// CP-19 的「不改变任何表」：拒绝判定路径不得打开/写入数据库文件。
#[test]
fn cp19_rejection_path_does_not_touch_database() {
    let dir = TempDir::new().expect("临时目录");
    let root = dir.path().join("prod-data-root");
    // 生产数据根标记
    data_root::write_marker(&root, &DataRootMarker::production("cp19", 1))
        .expect("写 data_root.json");
    // 真实 SQLite 文件（模拟治理库）
    let db_path = root.join("callwarden.db");
    {
        let conn = rusqlite::Connection::open(&db_path).expect("建库");
        conn.execute_batch(
            "CREATE TABLE tasks (id TEXT PRIMARY KEY, status TEXT NOT NULL);
             INSERT INTO tasks (id, status) VALUES ('T-1', 'open');",
        )
        .expect("建表并写入");
    }

    // violation_for_request 的数据根分类在进程内缓存：本测试是唯一设置该 env 的用例。
    std::env::set_var(guard::CW_DAEMON_DATA_ROOT_ENV, &root);

    let before = sha256_file(&db_path);
    let mut rng = Lcg::new(0x19_19_19);
    for iteration in 0..ITERATIONS {
        let method = rng.pick(WRITE_METHODS);
        let params = json!({ guard::CLIENT_CLASS_PARAM: "test" });
        let violation = guard::violation_for_request(method, &params)
            .unwrap_or_else(|| panic!("iteration {iteration}: {method} 未被拒绝"));
        assert_eq!(violation.code, E_TEST_CLIENT_ON_PRODUCTION);
    }
    let after = sha256_file(&db_path);
    assert_eq!(before, after, "拒绝判定路径不得改动数据库文件");

    let conn = rusqlite::Connection::open(&db_path).expect("读库");
    let status: String = conn
        .query_row("SELECT status FROM tasks WHERE id = 'T-1'", [], |r| {
            r.get(0)
        })
        .expect("读行");
    assert_eq!(status, "open", "表内容必须保持不变");

    std::env::remove_var(guard::CW_DAEMON_DATA_ROOT_ENV);
}

/// data_root.json 属性：分类往返不变，且缺失标记按 production 创建（Req 11.1）。
#[test]
fn cp19_data_root_marker_roundtrip_and_default() {
    let mut rng = Lcg::new(0x5EED_0019);
    for iteration in 0..ITERATIONS {
        let dir = TempDir::new().expect("临时目录");
        let root = dir.path().join(format!("root-{}", rng.below(1_000)));
        let is_test = rng.below(2) == 0;
        let marker = if is_test {
            DataRootMarker::test("cp19", rng.below(1_000) as i64)
        } else {
            DataRootMarker::production("cp19", rng.below(1_000) as i64)
        };
        data_root::write_marker(&root, &marker).expect("写标记");
        let loaded = data_root::load_or_init_marker(&root).expect("读标记");
        assert_eq!(loaded, marker, "iteration {iteration}: 已存在标记被改写");
    }

    // 缺失标记 → production 且创建文件
    let dir = TempDir::new().expect("临时目录");
    let fresh = dir.path().join("fresh-root");
    let created = data_root::load_or_init_marker(&fresh).expect("创建默认标记");
    assert_eq!(created.data_class, DataClass::Production);
    assert!(data_root::marker_path(&fresh).exists());
}
