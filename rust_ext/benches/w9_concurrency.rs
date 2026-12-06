//! W9 读写并发负载（design §7.1 / Requirements 14.5 条件 3）
//!
//! design §7.1：W9 = 「W6 进行中同时执行 W1–W3」，指标为 W1–W3 的 p95 **退化比例**；
//! §7.4 第 3 条要求候选在 W9 下的读退化不超过基线。
//!
//! 实现要点：
//!
//! 1. 静默态：先在无写入负载时测 W1–W3 的 p95；
//! 2. 并发态：起一个**真实导入线程**（循环执行 W6 的完整导入路径：schema + 语料 + 索引 +
//!    checkpoint，库文件在基准数据根的 `stage5/` 沙箱里反复建删），等它至少完成 1 次导入后，
//!    在同一时段测 W1–W3 的 p95；
//! 3. 退化比例 = 并发 p95 / 静默 p95。
//!
//! 两个引擎版本：
//!
//! - [`measure_w9_sqlite`]：W1–W3 全部走调优 SQLite 读路径（基线）；
//! - [`measure_w9_sqlite_csr`]：W1 走 SQLite、W2/W3 走内存 CSR（「SQLite + 内存 CSR」候选的
//!   真实组成——CSR 查询不碰库，因此写入负载下不应退化）。
//!
//! 所有库都在调用方传入的基准数据根内；**不写生产数据根**。

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use super::baseline_sqlite::{
    anchor_of, build_tuned_db, measure_read_p95, CsrGraph, PAGE_SIZE_SMALL,
};
use super::corpus::BenchmarkDataRoot;
use super::decision_gate::{ReadDegradation, W9Observation};
use super::workload::WorkloadId;
use super::workloads::BenchSeed;

/// W9 默认计时次数（与 design §7.2 的 20 次一致）
pub const W9_ITERATIONS: u32 = 20;
/// W9 覆盖的读负载
pub const W9_READ_WORKLOADS: [WorkloadId; 3] = [WorkloadId::W1, WorkloadId::W2, WorkloadId::W3];

/// 一次 W9 测量（静默态 + 并发态原始 p95，可复算退化比例）
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct W9Measurement {
    /// 引擎标识
    pub engine: String,
    /// 静默态 p95（负载, 纳秒）
    pub quiet: Vec<(WorkloadId, u64)>,
    /// 并发态 p95（负载, 纳秒）
    pub concurrent: Vec<(WorkloadId, u64)>,
    /// 并发期间完成的导入次数（>0 表示写入负载确实在跑）
    pub imports: u64,
}

/// 导入负载线程：循环跑完整 W6 导入路径，直到收到停止信号
struct ImportLoad {
    stop: Arc<AtomicBool>,
    imports: Arc<AtomicU64>,
    handle: Option<JoinHandle<()>>,
    sandbox: PathBuf,
}

impl ImportLoad {
    fn start(sandbox: PathBuf, seed: BenchSeed) -> Result<Self, String> {
        std::fs::create_dir_all(&sandbox)
            .map_err(|err| format!("创建 W9 导入沙箱 {}: {err}", sandbox.display()))?;
        let stop = Arc::new(AtomicBool::new(false));
        let imports = Arc::new(AtomicU64::new(0));
        let stop_thread = Arc::clone(&stop);
        let imports_thread = Arc::clone(&imports);
        let sandbox_thread = sandbox.clone();
        let handle = std::thread::spawn(move || {
            let mut sequence: u64 = 0;
            while !stop_thread.load(Ordering::SeqCst) {
                sequence += 1;
                let path = sandbox_thread.join(format!("w9-import-{sequence}.db"));
                if build_tuned_db(&path, &seed, PAGE_SIZE_SMALL).is_ok() {
                    imports_thread.fetch_add(1, Ordering::SeqCst);
                }
                let _ = std::fs::remove_file(&path);
                let _ = std::fs::remove_file(path.with_extension("db-wal"));
                let _ = std::fs::remove_file(path.with_extension("db-shm"));
            }
        });
        Ok(Self {
            stop,
            imports,
            handle: Some(handle),
            sandbox,
        })
    }

    /// 等写入负载至少完成 `min_imports` 次导入（确保并发测量期间写入确实在跑）
    fn wait_ready(&self, min_imports: u64) -> Result<(), String> {
        let deadline = Instant::now() + Duration::from_secs(60);
        while self.imports.load(Ordering::SeqCst) < min_imports {
            if Instant::now() > deadline {
                return Err(format!(
                    "W9 导入负载在 60s 内未完成 {min_imports} 次导入（沙箱 {}）",
                    self.sandbox.display()
                ));
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        Ok(())
    }

    /// 停止并回收（返回导入次数）
    fn finish(mut self) -> u64 {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
        self.imports.load(Ordering::SeqCst)
    }
}

/// 基线（调优 SQLite）：W1–W3 全部走 SQLite 读路径
pub fn measure_w9_sqlite(
    db_path: &Path,
    seed: &BenchSeed,
    sandbox: &Path,
    iterations: u32,
) -> Result<W9Measurement, String> {
    let mut quiet = Vec::with_capacity(W9_READ_WORKLOADS.len());
    for id in W9_READ_WORKLOADS {
        quiet.push((
            id,
            measure_read_p95(db_path, seed, id, iterations.max(2))?,
        ));
    }

    let load = ImportLoad::start(sandbox.to_path_buf(), *seed)?;
    if let Err(err) = load.wait_ready(1) {
        let _ = load.finish();
        return Err(err);
    }
    let mut concurrent = Vec::with_capacity(W9_READ_WORKLOADS.len());
    for id in W9_READ_WORKLOADS {
        concurrent.push((
            id,
            measure_read_p95(db_path, seed, id, iterations.max(2))?,
        ));
    }
    let imports = load.finish();

    Ok(W9Measurement {
        engine: format!("sqlite-tuned-p{PAGE_SIZE_SMALL}"),
        quiet,
        concurrent,
        imports,
    })
}

/// 候选（SQLite + 内存 CSR）：W1 走 SQLite，W2/W3 走内存 CSR
pub fn measure_w9_sqlite_csr(
    db_path: &Path,
    seed: &BenchSeed,
    sandbox: &Path,
    iterations: u32,
) -> Result<W9Measurement, String> {
    let iterations = iterations.max(2);
    let graph = CsrGraph::load(db_path)?;
    let anchor = anchor_of(seed);
    let start = graph
        .id_of_hash(&anchor.hash)
        .ok_or_else(|| format!("CSR 中找不到锚点 {}", anchor.hash))?;

    let w1_quiet = measure_read_p95(db_path, seed, WorkloadId::W1, iterations)?;
    let w2_quiet = csr_p95(&graph, start, WorkloadId::W2, iterations)?;
    let w3_quiet = csr_p95(&graph, start, WorkloadId::W3, iterations)?;
    let quiet = vec![
        (WorkloadId::W1, w1_quiet),
        (WorkloadId::W2, w2_quiet),
        (WorkloadId::W3, w3_quiet),
    ];

    let load = ImportLoad::start(sandbox.to_path_buf(), *seed)?;
    if let Err(err) = load.wait_ready(1) {
        let _ = load.finish();
        return Err(err);
    }
    let w1_concurrent = measure_read_p95(db_path, seed, WorkloadId::W1, iterations)?;
    let w2_concurrent = csr_p95(&graph, start, WorkloadId::W2, iterations)?;
    let w3_concurrent = csr_p95(&graph, start, WorkloadId::W3, iterations)?;
    let imports = load.finish();
    let concurrent = vec![
        (WorkloadId::W1, w1_concurrent),
        (WorkloadId::W2, w2_concurrent),
        (WorkloadId::W3, w3_concurrent),
    ];

    Ok(W9Measurement {
        engine: "sqlite-tuned-csr".to_string(),
        quiet,
        concurrent,
        imports,
    })
}

/// 把基线与候选的原始 p95 合并成门槛需要的 W9 观测
///
/// `baseline_ratio` = 基线并发/静默；`candidate_ratio` = 候选并发/静默。
/// 比例下限钳到 **1.0**：并发时测得更快只是测量噪声或缓存效应，不构成「退化」；
/// 退化幅度按非负量处理，避免 `0.71 vs 1.00` 这类噪声把候选判成退化。
pub fn combine(baseline: &W9Measurement, candidate: &W9Measurement) -> Result<W9Observation, String> {
    if baseline.quiet.is_empty() || candidate.quiet.is_empty() {
        return Err("W9 合并失败：两侧都必须有静默态测量".to_string());
    }
    let mut degradations = Vec::new();
    for (id, baseline_quiet) in &baseline.quiet {
        let baseline_concurrent = baseline
            .concurrent
            .iter()
            .find(|(candidate_id, _)| candidate_id == id)
            .map(|(_, value)| *value)
            .ok_or_else(|| format!("基线缺少 {} 的并发态测量", id.as_str()))?;
        let candidate_quiet = candidate
            .quiet
            .iter()
            .find(|(candidate_id, _)| candidate_id == id)
            .map(|(_, value)| *value)
            .ok_or_else(|| format!("候选缺少 {} 的静默态测量", id.as_str()))?;
        let candidate_concurrent = candidate
            .concurrent
            .iter()
            .find(|(candidate_id, _)| candidate_id == id)
            .map(|(_, value)| *value)
            .ok_or_else(|| format!("候选缺少 {} 的并发态测量", id.as_str()))?;
        degradations.push(ReadDegradation {
            workload: *id,
            baseline_ratio: (baseline_concurrent as f64 / (*baseline_quiet).max(1) as f64).max(1.0),
            candidate_ratio: (candidate_concurrent as f64 / candidate_quiet.max(1) as f64).max(1.0),
        });
    }
    Ok(W9Observation {
        degradations,
        note: format!(
            "W9 实测：基线 {}（导入 {} 次）/ 候选 {}（导入 {} 次）；比例 = max(1, 并发 p95 / 静默 p95)",
            baseline.engine, baseline.imports, candidate.engine, candidate.imports
        ),
    })
}

/// 内存 CSR 查询的 p95（1 次热身 + `iterations` 次计时）
fn csr_p95(graph: &CsrGraph, start: u32, id: WorkloadId, iterations: u32) -> Result<u64, String> {
    let run = |id: WorkloadId| -> Result<(), String> {
        let units = match id {
            WorkloadId::W2 => graph.one_hop(start),
            WorkloadId::W3 => graph.forward_closure(start, super::workloads::CHAIN_DEPTHS[2]),
            other => return Err(format!("CSR 不支持 {}", other.as_str())),
        };
        if units == 0 {
            return Err(format!("{} 结果为空，测量无意义", id.as_str()));
        }
        Ok(())
    };
    run(id)?;
    let mut samples = Vec::with_capacity(iterations as usize);
    for _ in 0..iterations {
        let started = Instant::now();
        run(id)?;
        samples.push(started.elapsed().as_nanos() as u64);
    }
    samples.sort_unstable();
    let index = ((samples.len() as f64 * 0.95).ceil() as usize)
        .saturating_sub(1)
        .min(samples.len() - 1);
    Ok(samples[index])
}

/// 阶段 5 W9 归档：测量基线 + 候选并落盘合并观测
///
/// ```text
/// $env:CW_ADR_STAGE5_EVIDENCE = "<证据目录>"
/// cargo test --test adr_harness -- --ignored --nocapture stage5_w9_archive
/// ```
pub fn archive_w9(
    evidence_dir: &Path,
    data_root: &BenchmarkDataRoot,
    seed: &BenchSeed,
    iterations: u32,
) -> Result<(W9Measurement, W9Measurement, W9Observation), String> {
    let stage5 = data_root.path().join("stage5");
    std::fs::create_dir_all(&stage5)
        .map_err(|err| format!("创建 stage5 目录 {}: {err}", stage5.display()))?;
    let db_path = stage5.join(format!("graph-p{PAGE_SIZE_SMALL}.db"));
    build_tuned_db(&db_path, seed, PAGE_SIZE_SMALL)?;

    let baseline = measure_w9_sqlite(&db_path, seed, &stage5, iterations)?;
    let candidate = measure_w9_sqlite_csr(&db_path, seed, &stage5, iterations)?;
    let combined = combine(&baseline, &candidate)?;

    std::fs::write(
        evidence_dir.join("stage5-w9-observation.json"),
        format!(
            "{}\n",
            serde_json::to_string_pretty(&combined).map_err(|err| format!("序列化: {err}"))?
        ),
    )
    .map_err(|err| format!("写 W9 观测: {err}"))?;
    Ok((baseline, candidate, combined))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn small_seed() -> BenchSeed {
        BenchSeed {
            repos: 2,
            paths_per_repo: 5,
            symbols_per_path: 4,
        }
    }

    fn bench_root() -> (tempfile::TempDir, BenchmarkDataRoot) {
        let dir = tempfile::tempdir().expect("临时目录");
        let root = BenchmarkDataRoot::open(dir.path().join("bench")).expect("基准根");
        (dir, root)
    }

    /// 基线 W9：三项读负载都有静默/并发测量，且导入线程确实完成了导入
    #[test]
    fn sqlite_w9_measures_all_read_workloads_under_import_load() {
        let (_dir, root) = bench_root();
        let seed = small_seed();
        let db_path = root.path().join("stage5").join("w9.db");
        build_tuned_db(&db_path, &seed, PAGE_SIZE_SMALL).expect("建库");

        let measurement =
            measure_w9_sqlite(&db_path, &seed, &root.path().join("stage5"), 5).expect("W9 测量");
        assert_eq!(measurement.quiet.len(), 3);
        assert_eq!(measurement.concurrent.len(), 3);
        assert!(measurement.imports >= 1, "导入负载必须至少完成一次导入");
        assert!(measurement.engine.starts_with("sqlite-tuned-p"));
        let ratios = combine(&measurement, &measurement).expect("自比较");
        for degradation in &ratios.degradations {
            assert!(
                degradation.baseline_ratio > 0.0 && degradation.candidate_ratio > 0.0,
                "{} 退化比例必须为正",
                degradation.workload.as_str()
            );
        }
    }

    /// 候选 W9：CSR 查询（W2/W3）在写入负载下不应出现数量级退化
    #[test]
    fn csr_w9_reads_are_not_degraded_by_imports() {
        let (_dir, root) = bench_root();
        let seed = small_seed();
        let db_path = root.path().join("stage5").join("w9-csr.db");
        build_tuned_db(&db_path, &seed, PAGE_SIZE_SMALL).expect("建库");

        let measurement =
            measure_w9_sqlite_csr(&db_path, &seed, &root.path().join("stage5"), 5)
                .expect("W9 候选测量");
        assert!(measurement.imports >= 1);
        let ratios = combine(&measurement, &measurement).expect("自比较");
        for degradation in &ratios.degradations {
            assert!(
                degradation.candidate_ratio < 10.0,
                "{} 不应出现数量级退化，实际 {:.2}x",
                degradation.workload.as_str(),
                degradation.candidate_ratio
            );
        }
    }

    /// 合并：基线/候选比例独立计算，缺失负载必须报错
    #[test]
    fn combine_computes_ratios_and_rejects_missing_workloads() {
        let baseline = W9Measurement {
            engine: "sqlite".to_string(),
            quiet: vec![(WorkloadId::W1, 100), (WorkloadId::W2, 100)],
            concurrent: vec![(WorkloadId::W1, 300), (WorkloadId::W2, 200)],
            imports: 4,
        };
        let candidate = W9Measurement {
            engine: "csr".to_string(),
            quiet: vec![(WorkloadId::W1, 100), (WorkloadId::W2, 100)],
            concurrent: vec![(WorkloadId::W1, 120), (WorkloadId::W2, 100)],
            imports: 3,
        };
        let combined = combine(&baseline, &candidate).expect("合并");
        assert_eq!(combined.degradations.len(), 2);
        assert!((combined.degradations[0].baseline_ratio - 3.0).abs() < 1e-9);
        assert!((combined.degradations[0].candidate_ratio - 1.2).abs() < 1e-9);
        assert!((combined.degradations[1].baseline_ratio - 2.0).abs() < 1e-9);
        assert!((combined.degradations[1].candidate_ratio - 1.0).abs() < 1e-9);
        assert!(combined.note.contains("导入 4 次"));

        // 并发时更快（比例 <1）钳到 1.0，不当作「负退化」
        let mut faster = candidate.clone();
        faster.concurrent = vec![(WorkloadId::W1, 10), (WorkloadId::W2, 10)];
        let clamped = combine(&baseline, &faster).expect("合并");
        assert!((clamped.degradations[0].candidate_ratio - 1.0).abs() < 1e-9);
        assert!((clamped.degradations[1].candidate_ratio - 1.0).abs() < 1e-9);

        let mut incomplete = candidate.clone();
        incomplete.concurrent.pop();
        assert!(combine(&baseline, &incomplete).is_err());
    }

    /// 写负载不能当作 W9 读负载（W6 没有「并发读退化」语义）
    #[test]
    fn write_workload_is_rejected_as_read() {
        let (_dir, root) = bench_root();
        let seed = small_seed();
        let db_path = root.path().join("stage5").join("w9-read.db");
        build_tuned_db(&db_path, &seed, PAGE_SIZE_SMALL).expect("建库");
        let err = measure_read_p95(&db_path, &seed, WorkloadId::W6, 2)
            .expect_err("W6 必须被拒绝");
        assert!(err.contains("不是只读负载"), "{err}");
    }

    /// 归档：写 `stage5-w9-observation.json`（需 `CW_ADR_STAGE5_EVIDENCE`）
    #[test]
    #[ignore = "阶段 5 W9 归档：需 CW_ADR_STAGE5_EVIDENCE 并 --ignored 运行"]
    fn stage5_w9_archive() {
        let evidence = std::env::var("CW_ADR_STAGE5_EVIDENCE")
            .expect("必须设置 CW_ADR_STAGE5_EVIDENCE");
        let evidence = PathBuf::from(evidence);
        let root = BenchmarkDataRoot::from_env().expect("基准数据根");
        let seed = super::super::workloads::seed_from_env();
        let (baseline, candidate, combined) =
            archive_w9(&evidence, &root, &seed, W9_ITERATIONS).expect("W9 归档");

        println!(
            "CW_ADR_STAGE5_W9 baseline_imports={} candidate_imports={}",
            baseline.imports, candidate.imports
        );
        for degradation in &combined.degradations {
            println!(
                "CW_ADR_STAGE5_W9 {} baseline_ratio={:.3} candidate_ratio={:.3}",
                degradation.workload.as_str(),
                degradation.baseline_ratio,
                degradation.candidate_ratio
            );
        }
        println!("CW_ADR_STAGE5_W9_WRITTEN {}", evidence.display());
    }
}
