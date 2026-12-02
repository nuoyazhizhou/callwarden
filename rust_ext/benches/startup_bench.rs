//! 启动基准（tasks.md 5.3 / Req 12.9、19.4、19.7）。
//!
//! 度量 **两个库规模**（默认 1 MB 与 64 MB，CI 用 `CW_STARTUP_BENCH_LARGE_MB=1600`
//! 放大到 1.6 GB 级）下的启动成本，验证 ADR 指纹改造后启动时间与库大小无关：
//!
//! - `fingerprint_ms`：`AuthorityService::governance_fingerprint` 的中位耗时（20 次，
//!   先热身 3 次）——Requirement 12.9 要求 1.6 GB 级库上该阶段 **< 1 秒**；
//! - `startup_ms`：`DaemonState::default()`（daemon 启动路径，含指纹与 pin 派生）
//!   的中位耗时，用于 Requirement 19.4 的「两个库规模启动时间比值」门禁。
//!
//! 每个规模打印一行机器可读 JSON：
//!
//! ```text
//! CW_STARTUP_BENCH {"db_mb":1,"bytes":1048576,"fingerprint_ms":0.412,"startup_ms":0.531,"iterations":20}
//! ```
//!
//! # 运行方式
//!
//! 本测试默认 `#[ignore]`（避免 `cargo test --all-targets` 在开发机上意外写入
//! GB 级临时库）；门禁脚本 `scripts/ci/check_startup_bench.py` 显式带
//! `--ignored` 运行；**没有测量值即判定门禁失败**（Req 19.7），绝不把「没跑」
//! 当成「通过」。
//!
//! ```text
//! cargo test --no-default-features --features sqlite-bundled --bench startup_bench -- --ignored --nocapture
//! ```

use std::path::Path;
use std::time::{Duration, Instant};

use callwarden_core::daemon::authority_service::AuthorityService;
use callwarden_core::daemon::dispatch::DaemonState;
use rusqlite::{params, Connection};
use serde_json::json;

/// 每个规模先热身次数。
const WARMUP: usize = 3;

fn env_usize(key: &str, default: usize) -> usize {
    std::env::var(key)
        .ok()
        .and_then(|v| v.trim().parse::<usize>().ok())
        .filter(|v| *v > 0)
        .unwrap_or(default)
}

fn median(mut samples: Vec<Duration>) -> f64 {
    samples.sort();
    let mid = samples.len() / 2;
    let value = if samples.len() % 2 == 1 {
        samples[mid]
    } else {
        (samples[mid - 1] + samples[mid]) / 2
    };
    value.as_secs_f64() * 1000.0
}

/// 建一个 `target_mb` 量级的治理库（含 authority_meta 与填充表）。
fn build_db(path: &Path, target_mb: usize) {
    if path.exists() {
        std::fs::remove_file(path).expect("清理旧基准库");
    }
    let service = AuthorityService::new(path);
    service.init_authority_meta().expect("初始化 authority_meta");
    let conn = Connection::open(path).expect("打开基准库");
    conn.execute_batch(
        "PRAGMA journal_mode=OFF;
         PRAGMA synchronous=OFF;
         CREATE TABLE IF NOT EXISTS payload (x BLOB);",
    )
    .expect("建表");
    const CHUNK: i64 = 8 * 1024 * 1024;
    let target_bytes = (target_mb as u64) * 1024 * 1024;
    let mut current = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    while current < target_bytes {
        conn.execute(
            "INSERT INTO payload (x) VALUES (zeroblob(?1))",
            params![CHUNK],
        )
        .expect("填充基准库");
        current += CHUNK as u64;
    }
    drop(conn);
}

/// 测量一个库规模的两个指标，返回 `(bytes, fingerprint_ms, startup_ms)`。
fn measure(path: &Path, iterations: usize) -> (u64, f64, f64) {
    let bytes = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    let service = AuthorityService::new(path);

    for _ in 0..WARMUP {
        let _ = service.governance_fingerprint().expect("指纹");
    }
    let mut fingerprint_samples = Vec::with_capacity(iterations);
    for _ in 0..iterations {
        let started = Instant::now();
        let _ = service.governance_fingerprint().expect("指纹");
        fingerprint_samples.push(started.elapsed());
    }

    // daemon 启动路径（`DaemonState::default()` 读取 CW_DAEMON_TASK_DB）
    let saved_task_db = std::env::var_os("CW_DAEMON_TASK_DB");
    std::env::set_var("CW_DAEMON_TASK_DB", path);
    for _ in 0..WARMUP {
        let _ = DaemonState::default();
    }
    let mut startup_samples = Vec::with_capacity(iterations);
    for _ in 0..iterations {
        let started = Instant::now();
        let _ = DaemonState::default();
        startup_samples.push(started.elapsed());
    }
    match saved_task_db {
        Some(v) => std::env::set_var("CW_DAEMON_TASK_DB", v),
        None => std::env::remove_var("CW_DAEMON_TASK_DB"),
    }

    (
        bytes,
        median(fingerprint_samples),
        median(startup_samples),
    )
}

#[test]
#[ignore = "启动基准：由 scripts/ci/check_startup_bench.py 显式 --ignored 运行"]
fn startup_bench_two_db_sizes() {
    let small_mb = env_usize("CW_STARTUP_BENCH_SMALL_MB", 1);
    let large_mb = env_usize("CW_STARTUP_BENCH_LARGE_MB", 64);
    let iterations = env_usize("CW_STARTUP_BENCH_ITERATIONS", 20);
    assert!(
        large_mb >= small_mb,
        "CW_STARTUP_BENCH_LARGE_MB({large_mb}) 必须 >= CW_STARTUP_BENCH_SMALL_MB({small_mb})"
    );

    let sandbox = tempfile::tempdir().expect("基准沙箱");
    for target_mb in [small_mb, large_mb] {
        let path = sandbox.path().join(format!("governance-{target_mb}mb.db"));
        build_db(&path, target_mb);
        let (bytes, fingerprint_ms, startup_ms) = measure(&path, iterations);
        println!(
            "CW_STARTUP_BENCH {}",
            json!({
                "db_mb": target_mb,
                "bytes": bytes,
                "fingerprint_ms": fingerprint_ms,
                "startup_ms": startup_ms,
                "iterations": iterations,
                "profile": if cfg!(debug_assertions) { "debug" } else { "release" },
                "os": std::env::consts::OS,
            })
        );
    }
}
