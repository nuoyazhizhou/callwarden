//! 基准报告：稳定的 JSON 结构，供阶段 0 归档与阶段 3 数值对比（design §7.2）

use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use super::workload::{HarnessConfig, WorkloadId, WorkloadResult};

/// 报告 schema 版本；字段变更时必须递增，阶段 3 的对比脚本据此拒绝异构报告
pub const REPORT_SCHEMA_VERSION: u32 = 1;

/// 基准语料（design §7.2：语料固定在 commit 上，只在基准数据根索引）
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Corpus {
    /// 语料名（如 `callwarden`、`hermes-agent`）
    pub label: String,
    /// 固定 commit（10 位以上，便于人工核对）
    pub commit: String,
    /// 参与的 repo 列表（多 repo 固件 project 在此展开）
    pub repos: Vec<String>,
}

/// 一次基准运行报告
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BenchmarkReport {
    /// schema 版本
    pub schema_version: u32,
    /// 生成时间（Unix 秒）
    pub generated_at_unix: u64,
    /// 被测引擎标识（如 `sqlite-1.6gb`、`sqlite-csr`、`duckdb`）
    pub engine: String,
    /// 语料
    pub corpus: Corpus,
    /// 测量配置（3 热身 + 20 计时等）
    pub config: HarnessConfig,
    /// 各负载结果（冷缓存组与热缓存组各一份）
    pub workloads: Vec<WorkloadResult>,
}

impl BenchmarkReport {
    /// 组装报告；时间戳在此刻取
    pub fn new(
        engine: impl Into<String>,
        corpus: Corpus,
        config: HarnessConfig,
        workloads: Vec<WorkloadResult>,
    ) -> Self {
        Self {
            schema_version: REPORT_SCHEMA_VERSION,
            generated_at_unix: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|elapsed| elapsed.as_secs())
                .unwrap_or(0),
            engine: engine.into(),
            corpus,
            config,
            workloads,
        }
    }

    /// 序列化为缩进 JSON（日志与证据文件直接落盘）
    pub fn to_json_pretty(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string_pretty(self)
    }

    /// 按编号取负载结果
    pub fn workload(&self, id: WorkloadId) -> Option<&WorkloadResult> {
        self.workloads.iter().find(|result| result.id == id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stats::WorkloadStats;

    fn sample_result(id: WorkloadId) -> WorkloadResult {
        WorkloadResult {
            id,
            label: format!("负载 {}", id.as_str()),
            cold: WorkloadStats {
                iterations: 1,
                min_ns: 2_000,
                max_ns: 2_000,
                mean_ns: 2_000,
                p50_ns: 2_000,
                p95_ns: 2_000,
            },
            hot: WorkloadStats {
                iterations: 20,
                min_ns: 100,
                max_ns: 300,
                mean_ns: 150,
                p50_ns: 140,
                p95_ns: 280,
            },
            warmup_iterations: 3,
            work_units: Some(42),
        }
    }

    /// JSON 字段稳定：schema 版本、引擎、语料、冷/热两组与 p95 都在
    #[test]
    fn json_shape_is_stable() {
        let report = BenchmarkReport::new(
            "sqlite-1.6gb",
            Corpus {
                label: "callwarden".to_string(),
                commit: "3788febb".to_string(),
                repos: vec!["callwarden".to_string()],
            },
            HarnessConfig::default(),
            vec![sample_result(WorkloadId::W1)],
        );
        let json = report.to_json_pretty().expect("序列化必须成功");
        for key in [
            "\"schema_version\": 1",
            "\"engine\": \"sqlite-1.6gb\"",
            "\"corpus\"",
            "\"config\"",
            "\"warmup_iterations\": 3",
            "\"timed_iterations\": 20",
            "\"cold\"",
            "\"hot\"",
            "\"p95_ns\"",
            "\"work_units\": 42",
        ] {
            assert!(json.contains(key), "报告缺少字段 {key}: {json}");
        }
    }

    /// 序列化后可无损解析，且可按编号定位负载
    #[test]
    fn json_round_trips_and_lookup_works() {
        let report = BenchmarkReport::new(
            "sqlite-csr",
            Corpus {
                label: "oracle".to_string(),
                commit: "abc1234def".to_string(),
                repos: vec!["a".to_string(), "b".to_string()],
            },
            HarnessConfig::default(),
            vec![sample_result(WorkloadId::W2), sample_result(WorkloadId::W9)],
        );
        let json = report.to_json_pretty().expect("序列化");
        let parsed: BenchmarkReport = serde_json::from_str(&json).expect("解析");
        assert_eq!(parsed, report);
        assert_eq!(
            parsed.workload(WorkloadId::W9).map(|result| result.hot.p95_ns),
            Some(280)
        );
        assert!(parsed.workload(WorkloadId::W5).is_none());
    }

    /// 空负载列表也能序列化（阶段 0 采集前的脚手架自检）
    #[test]
    fn empty_report_is_serializable() {
        let report = BenchmarkReport::new(
            "noop",
            Corpus {
                label: "none".to_string(),
                commit: "0".to_string(),
                repos: Vec::new(),
            },
            HarnessConfig::default(),
            Vec::new(),
        );
        let json = report.to_json_pretty().expect("序列化");
        assert!(json.contains("\"workloads\": []"));
    }
}
