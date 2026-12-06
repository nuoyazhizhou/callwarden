//! Benchmark_Harness 基础框架（tasks.md 1.8 / design §7）
//!
//! 设计基线：`.kiro/specs/architecture-adr-convergence/design.md` §7
//! 「存储引擎评估方法」——§7.1 的 W1–W9 负载定义、§7.2 的「每个负载跑 3 次热身 +
//! 20 次计时，记录冷缓存（重启后首次）与热缓存两组」；Requirements 14.2、14.3、15.5。
//!
//! 本目录是测试目标 `adr_harness` 的 crate 根（`Cargo.toml` 的 `[[test]]`
//! `path = "benches/harness/mod.rs"`），**只在测试构建中编译**，不进入发布产物。
//! 阶段 0 用它采集基线，阶段 3 用同一套接口对比 W1–W8；框架本身不绑定任何引擎，
//! 具体负载由调用方实现 [`Workload`] 注入。
//!
//! 一次测量的固定顺序（design §7.2）：
//!
//! 1. `reset_cold()`（重启 daemon / 丢弃连接 / 清 page cache）后**首次**执行 → 冷缓存组；
//! 2. 3 次热身，不计时；
//! 3. 20 次计时 → 热缓存组。
//!
//! 报告是纯 JSON（[`BenchmarkReport::to_json_pretty`]），字段稳定，便于阶段 3 直接做
//! 数值对比与归档。

#[path = "../baseline_sqlite.rs"]
pub mod baseline_sqlite;
#[path = "../candidates/mod.rs"]
pub mod candidates;
#[path = "../corpus/mod.rs"]
pub mod corpus;
#[path = "../decision_gate.rs"]
pub mod decision_gate;
#[path = "../w9_concurrency.rs"]
pub mod w9_concurrency;
mod preconditions;
mod report;
mod stats;
mod workload;
mod workloads;

pub use preconditions::{
    default_workspace_root, verify as verify_preconditions, PreconditionError, PreconditionReport,
    STAGE5_PREREQ_ERROR,
};
pub use report::{BenchmarkReport, Corpus, REPORT_SCHEMA_VERSION};
pub use stats::WorkloadStats;
pub use workload::{
    run_workload, HarnessConfig, HarnessError, Workload, WorkloadId, WorkloadResult,
};
pub use workloads::{
    run_baseline_suite, seed_from_env, seed_graph_db, summarize, BenchSeed, BenchWorkload,
    SeedStats, BASELINE_ENGINE, CHAIN_DEPTHS,
};

// ============================================
// 单元测试（测试目标自身的自检）
// ============================================

#[cfg(test)]
mod tests {
    use super::*;

    /// 端到端：3 热身 + 20 计时 + 冷组，产出可解析的 JSON 报告
    #[test]
    fn harness_produces_json_report_end_to_end() {
        struct Noop;

        impl Workload for Noop {
            fn id(&self) -> WorkloadId {
                WorkloadId::W1
            }
            fn label(&self) -> String {
                "符号点查".to_string()
            }
            fn run_once(&mut self) -> Result<Option<u64>, String> {
                Ok(Some(1))
            }
        }

        let config = HarnessConfig::default();
        let result = run_workload(&mut Noop, &config).expect("测量必须成功");
        let report = BenchmarkReport::new(
            "sqlite-1.6gb",
            Corpus {
                label: "callwarden".to_string(),
                commit: "3788feb".to_string(),
                repos: vec!["callwarden".to_string()],
            },
            config,
            vec![result],
        );

        let json = report.to_json_pretty().expect("序列化必须成功");
        assert!(json.contains("\"schema_version\""));
        assert!(json.contains("\"w1\""), "负载编号必须出现在报告里: {json}");
        assert!(json.contains("\"cold\""));
        assert!(json.contains("\"hot\""));
        assert!(json.contains("\"p95_ns\""));

        let parsed: BenchmarkReport = serde_json::from_str(&json).expect("报告必须可解析");
        assert_eq!(parsed.workloads.len(), 1);
        assert_eq!(parsed.workloads[0].hot.iterations, 20);
        assert_eq!(parsed.workloads[0].cold.iterations, 1);
        assert_eq!(parsed.workloads[0].warmup_iterations, 3);
    }
}
