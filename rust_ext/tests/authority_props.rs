//! 指纹属性测试（tasks.md 5.6）。
//!
//! - **Property 16: 指纹不读图谱库（CP-16）** — 计算治理库指纹时不得打开
//!   `graph.db`：即使该路径是同目录下的目录或不可解析内容，指纹仍成功且结果不变。
//! - **Property 17: 指纹 O(1)（CP-17）** — 治理库从 1 MB 增长到 32 MB，指纹耗时
//!   不随库大小线性增长（比值与绝对增量双重约束）。
//! - **Property 18: 指纹区分库（CP-18）** — 不同 `db_uuid` / 路径的治理库必须
//!   得到不同指纹（128 轮随机组合）。
//!
//! **Validates: Requirements 12.1, 12.2, 12.3, 12.4, 12.5, 12.9**
//!
//! 固定种子 LCG（128 轮）替代 proptest：`Cargo.toml` 不在本 step 白名单。

use std::path::Path;
use std::time::{Duration, Instant};

use callwarden_core::daemon::authority_service::AuthorityService;
use rusqlite::{params, Connection};

const ITERATIONS: usize = 128;

struct Lcg(u64);

impl Lcg {
    fn new(seed: u64) -> Self {
        Self(seed)
    }

    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        self.0 >> 33
    }

    fn range(&mut self, upper: usize) -> usize {
        (self.next() as usize) % upper
    }
}

fn init_db(path: &Path) -> String {
    let service = AuthorityService::new(path);
    service.init_authority_meta().expect("初始化 authority_meta");
    service.governance_fingerprint().expect("指纹").hex
}

/// 把治理库填充到约 `target_mb` 大小（只用于 CP-17 的规模对比）。
fn grow_db(path: &Path, target_mb: usize) {
    let conn = Connection::open(path).expect("打开治理库");
    conn.execute_batch(
        "PRAGMA journal_mode=OFF;
         PRAGMA synchronous=OFF;
         CREATE TABLE IF NOT EXISTS payload (x BLOB);",
    )
    .expect("建表");
    const CHUNK: i64 = 4 * 1024 * 1024;
    let target = (target_mb as u64) * 1024 * 1024;
    let mut current = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    while current < target {
        conn.execute("INSERT INTO payload (x) VALUES (zeroblob(?1))", params![CHUNK])
            .expect("填充");
        current += CHUNK as u64;
    }
}

fn median_ms(mut samples: Vec<Duration>) -> f64 {
    samples.sort();
    let mid = samples.len() / 2;
    let value = if samples.len() % 2 == 1 {
        samples[mid]
    } else {
        (samples[mid - 1] + samples[mid]) / 2
    };
    value.as_secs_f64() * 1000.0
}

#[test]
fn cp16_fingerprint_never_opens_graph_db() {
    let dir = tempfile::tempdir().expect("tempdir");
    let gov = dir.path().join("governance.db");
    let baseline = init_db(&gov);

    // 把 graph.db 造成目录：任何试图打开它作为 SQLite 库的代码都会失败
    let graph_dir = dir.path().join("graph.db");
    std::fs::create_dir_all(&graph_dir).expect("mkdir graph.db");
    std::fs::write(graph_dir.join("sentinel"), b"not-a-database").expect("write sentinel");
    let after_dir = AuthorityService::new(&gov)
        .governance_fingerprint()
        .expect("graph.db 是目录时指纹仍必须成功")
        .hex;
    assert_eq!(baseline, after_dir, "graph.db 的存在/类型不得影响指纹");

    // 再把 graph.db 换成 8 MB 的随机内容文件：指纹依旧不变（不读其内容）
    std::fs::remove_dir_all(&graph_dir).expect("rm dir");
    std::fs::write(&graph_dir, vec![0xABu8; 8 * 1024 * 1024]).expect("write graph.db");
    let after_file = AuthorityService::new(&gov)
        .governance_fingerprint()
        .expect("graph.db 内容变化时指纹仍必须成功")
        .hex;
    assert_eq!(baseline, after_file, "graph.db 内容变化不得改变治理库指纹");
    assert_eq!(
        std::fs::metadata(&graph_dir).expect("stat").len(),
        8 * 1024 * 1024,
        "夹具自身未被指纹计算改动"
    );
}

#[test]
fn cp17_fingerprint_cost_is_independent_of_db_size() {
    let dir = tempfile::tempdir().expect("tempdir");
    let small = dir.path().join("small.db");
    let large = dir.path().join("large.db");
    init_db(&small);
    init_db(&large);
    grow_db(&large, 32);

    let small_bytes = std::fs::metadata(&small).expect("stat").len();
    let large_bytes = std::fs::metadata(&large).expect("stat").len();
    assert!(
        large_bytes > small_bytes * 8,
        "规模夹具必须显著更大：{} vs {}",
        large_bytes,
        small_bytes
    );

    let measure = |path: &Path| -> f64 {
        let service = AuthorityService::new(path);
        for _ in 0..3 {
            let _ = service.governance_fingerprint().expect("warmup");
        }
        let mut samples = Vec::new();
        for _ in 0..ITERATIONS.min(40) {
            let started = Instant::now();
            let _ = service.governance_fingerprint().expect("fingerprint");
            samples.push(started.elapsed());
        }
        median_ms(samples)
    };

    let small_ms = measure(&small);
    let large_ms = measure(&large);
    let ratio = large_ms / small_ms.max(1e-3);
    // CP-17：库大 8 倍以上时指纹耗时不得随之放大（双重约束，避免抖动误报）
    assert!(
        ratio <= 3.0 || large_ms <= small_ms + 2.0,
        "指纹耗时随库大小增长：small={small_ms:.3}ms large={large_ms:.3}ms ratio={ratio:.2}"
    );
}

#[test]
fn cp18_fingerprint_distinguishes_governance_dbs() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut rng = Lcg::new(0xC918_0001);
    let mut seen: Vec<(String, String)> = Vec::new();

    for round in 0..ITERATIONS {
        let name = format!("gov-{round}-{}.db", rng.range(1_000_000));
        let path = dir.path().join(name);
        let hex = init_db(&path);
        let epoch = rng.range(3);
        let service = AuthorityService::new(&path);
        for _ in 0..epoch {
            service.on_restore_from_backup().expect("epoch++");
        }
        let final_hex = service.governance_fingerprint().expect("指纹").hex;

        // 指纹必须是 64 位小写 hex（Req 12.5）
        assert_eq!(hex.len(), 64);
        assert!(final_hex
            .chars()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));

        // 库内容与恢复轮次不同 → 指纹必须不同（路径 + db_uuid + epoch 三重区分）
        assert!(
            !seen.iter().any(|(_other_path, other_hex)| other_hex == &final_hex),
            "不同治理库不得共享指纹（round={round}）"
        );
        seen.push((path.to_string_lossy().to_string(), final_hex));
    }

    assert_eq!(seen.len(), ITERATIONS);
}

#[test]
fn cp18_same_db_same_fingerprint_across_repeated_reads() {
    let dir = tempfile::tempdir().expect("tempdir");
    let gov = dir.path().join("governance.db");
    init_db(&gov);
    let service = AuthorityService::new(&gov);
    let first = service.governance_fingerprint().expect("指纹").hex;
    for _ in 0..ITERATIONS {
        assert_eq!(
            service.governance_fingerprint().expect("指纹").hex,
            first,
            "同一库重复读取必须稳定"
        );
    }
}
