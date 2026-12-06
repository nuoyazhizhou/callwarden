//! 引擎决策门槛（tasks.md 23.5 / Requirements 14.5、14.6）
//!
//! design §7.4 的五个条件**必须同时满足**才允许候选替换 SQLite：
//!
//! 1. 前三频繁负载中至少两项，候选 p95 ≤ 基线 p95 的 1/5（快 5 倍以上）；
//! 2. 其余负载的 p95 退化 ≤ 20%；
//! 3. W9（W6 进行中并发执行 W1–W3）下读负载 p95 退化不超过基线的退化幅度；
//! 4. 运维条件：嵌入式、三平台、许可证兼容、有维护中的 Rust 绑定、支持在线一致性备份；
//! 5. 迁移成本：导入路径（W6）可用。
//!
//! 任一条件失败 → 保留 SQLite（Requirement 14.6 的默认结论），并把失败原因逐条写入报告，
//! 供 ADR-006 附录引用。
//!
//! ## 缺失即失败（fail-closed）
//!
//! - 候选缺少某个负载 → 该负载视为不可证明，相关条件失败；
//! - W9 未测量 → 条件 3 失败（不会因为「没测」而通过）；
//! - 基线/候选报告 schema 或语料不一致 → 报告可比性条件失败。
//!
//! ## 频率来源
//!
//! design §7.1 要求「前三频繁负载」来自生产 daemon RPC 日志的一周统计。仓库内没有归档
//! RPC 日志，故默认取保守读路径组合 W1/W2/W5，并在报告的 `frequency_source` 中显式记录
//! 该事实（不冒充日志统计）。

use serde::{Deserialize, Serialize};

use super::baseline_sqlite::GOVERNANCE_ENGINE;
use super::candidates::OperationalFacts;
use super::report::BenchmarkReport;
use super::workload::WorkloadId;

/// 决策报告 schema 版本
pub const GATE_REPORT_SCHEMA_VERSION: u32 = 2;
/// 前三频繁负载的最低加速比（design §7.4 第 1 条）
pub const SPEEDUP_THRESHOLD: f64 = 5.0;
/// 其余负载允许的最大 p95 退化（design §7.4 第 2 条）
pub const MAX_REGRESSION: f64 = 0.20;
/// W9 退化比例比较容差（覆盖 20 样本 p95 的测量噪声；超过容差仍判失败）
pub const W9_TOLERANCE: f64 = 0.10;
/// 前三频繁负载中至少满足加速比的数量（design §7.4 第 1 条）
pub const MIN_TOP_SPEEDUP_HITS: usize = 2;

/// 门槛配置
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GateConfig {
    /// 前三频繁负载（按频率降序）
    pub top_workloads: Vec<WorkloadId>,
    /// 加速比门槛（5 倍）
    pub speedup_threshold: f64,
    /// 其余负载允许的退化比例（0.20）
    pub max_regression: f64,
    /// W9 退化比例比较容差（0.10）；只用于 W9，避免 20 样本 p95 噪声导致随机判定
    pub w9_tolerance: f64,
    /// 频率来源说明
    pub frequency_source: String,
}

impl Default for GateConfig {
    fn default() -> Self {
        Self {
            // 无归档 RPC 日志：取点查 + 一跳 + 文本搜索三种高频读路径作为保守默认
            top_workloads: vec![WorkloadId::W1, WorkloadId::W2, WorkloadId::W5],
            speedup_threshold: SPEEDUP_THRESHOLD,
            max_regression: MAX_REGRESSION,
            w9_tolerance: W9_TOLERANCE,
            frequency_source:
                "无归档 daemon RPC 日志；保守默认 W1 点查 + W2 一跳 + W5 文本搜索（均为读路径）"
                    .to_string(),
        }
    }
}

/// 单个负载的对比结论
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkloadVerdict {
    /// 负载编号
    pub id: WorkloadId,
    /// 是否属于前三频繁负载
    pub top_workload: bool,
    /// 基线 p95（纳秒）
    pub baseline_p95_ns: u64,
    /// 候选 p95（纳秒）；候选缺失时为 `None`
    pub candidate_p95_ns: Option<u64>,
    /// 加速比（基线 / 候选）；候选缺失或为 0 时为 `None`
    pub speedup: Option<f64>,
    /// 退化比例（候选比基线慢的比例）；声明为 `None` 表示未测量
    pub regression: Option<f64>,
}

/// W9（读写并发）下某个读负载的 p95 退化比例
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReadDegradation {
    /// 读负载（W1–W3）
    pub workload: WorkloadId,
    /// 基线退化比例（并发 p95 / 单线程 p95）
    pub baseline_ratio: f64,
    /// 候选退化比例
    pub candidate_ratio: f64,
}

/// W9 观测
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct W9Observation {
    /// 各读负载的退化比例
    pub degradations: Vec<ReadDegradation>,
    /// 说明（未测量原因 / 测量方法）
    pub note: String,
}

impl W9Observation {
    /// 未测量
    pub fn not_measured(reason: impl Into<String>) -> Self {
        Self {
            degradations: Vec::new(),
            note: reason.into(),
        }
    }
}

/// 单条门槛判定
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConditionResult {
    /// 条件名（对应 design §7.4 的编号）
    pub name: String,
    /// 是否满足
    pub satisfied: bool,
    /// 判定细节
    pub detail: String,
}

/// 决策
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GateDecision {
    /// 候选可替换 SQLite（全部条件满足）
    Replace,
    /// 保留 SQLite（至少一条失败）
    KeepSqlite,
}

/// 决策报告（可直接归档为证据）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GateReport {
    /// schema 版本
    pub schema_version: u32,
    /// 基线引擎
    pub baseline_engine: String,
    /// 候选引擎
    pub candidate_engine: String,
    /// 门槛配置
    pub config: GateConfig,
    /// 各负载对比
    pub workloads: Vec<WorkloadVerdict>,
    /// 前三频繁负载中达到加速门槛的数量
    pub top_speedup_hits: usize,
    /// W9 观测
    pub w9: W9Observation,
    /// 逐条门槛判定
    pub conditions: Vec<ConditionResult>,
    /// 失败条件摘要（空 = 可替换）
    pub failed_conditions: Vec<String>,
    /// 最终决策
    pub decision: GateDecision,
}

impl GateReport {
    /// 是否批准替换
    pub fn replacement_approved(&self) -> bool {
        self.decision == GateDecision::Replace
    }

    /// 序列化（证据落盘）
    pub fn to_json_pretty(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string_pretty(self)
    }
}

/// 按 design §7.4 评估候选是否可以替换基线。
pub fn evaluate(
    baseline: &BenchmarkReport,
    candidate: &BenchmarkReport,
    ops: &OperationalFacts,
    w9: &W9Observation,
    config: &GateConfig,
) -> GateReport {
    let mut conditions: Vec<ConditionResult> = Vec::new();
    let mut workloads: Vec<WorkloadVerdict> = Vec::new();

    // ---- 条件 0：报告可比（schema 与语料一致） ----
    let comparable = baseline.schema_version == candidate.schema_version
        && baseline.corpus == candidate.corpus
        && baseline.engine != candidate.engine;
    conditions.push(ConditionResult {
        name: "0. 报告可比性".to_string(),
        satisfied: comparable,
        detail: format!(
            "schema {} vs {}；语料 {}@{} vs {}@{}；引擎 {} vs {}",
            baseline.schema_version,
            candidate.schema_version,
            baseline.corpus.label,
            baseline.corpus.commit,
            candidate.corpus.label,
            candidate.corpus.commit,
            baseline.engine,
            candidate.engine
        ),
    });

    // ---- 逐负载对比 ----
    for baseline_result in &baseline.workloads {
        let top = config.top_workloads.contains(&baseline_result.id);
        let baseline_p95 = baseline_result.hot.p95_ns;
        let candidate_p95 = candidate
            .workload(baseline_result.id)
            .map(|result| result.hot.p95_ns);
        let speedup = match candidate_p95 {
            Some(value) if value > 0 && baseline_p95 > 0 => {
                Some(baseline_p95 as f64 / value as f64)
            }
            _ => None,
        };
        let regression = match candidate_p95 {
            Some(value) if value > baseline_p95 && baseline_p95 > 0 => {
                Some((value - baseline_p95) as f64 / baseline_p95 as f64)
            }
            _ => None,
        };
        workloads.push(WorkloadVerdict {
            id: baseline_result.id,
            top_workload: top,
            baseline_p95_ns: baseline_p95,
            candidate_p95_ns: candidate_p95,
            speedup,
            regression,
        });
    }

    // ---- 条件 1：前三频繁负载至少两项 ≥ 5 倍 ----
    let mut top_details: Vec<String> = Vec::new();
    let mut hits = 0usize;
    for id in &config.top_workloads {
        match workloads.iter().find(|verdict| verdict.id == *id) {
            None => top_details.push(format!("{} 基线未测量", id.as_str())),
            Some(verdict) => match verdict.speedup {
                Some(speedup) if speedup >= config.speedup_threshold => {
                    hits += 1;
                    top_details.push(format!("{} {speedup:.2}x ✓", id.as_str()));
                }
                Some(speedup) => top_details.push(format!(
                    "{} {speedup:.2}x < {:.0}x",
                    id.as_str(),
                    config.speedup_threshold
                )),
                None => top_details.push(format!(
                    "{} 候选缺失（{}）",
                    id.as_str(),
                    verdict
                        .candidate_p95_ns
                        .map(|value| format!("{value} ns"))
                        .unwrap_or_else(|| "未测量".to_string())
                )),
            },
        }
    }
    conditions.push(ConditionResult {
        name: format!(
            "1. 前三频繁负载至少 {MIN_TOP_SPEEDUP_HITS} 项 p95 ≤ 基线 1/{:.0}",
            config.speedup_threshold
        ),
        satisfied: hits >= MIN_TOP_SPEEDUP_HITS,
        detail: format!("命中 {hits} 项：{}", top_details.join("；")),
    });

    // ---- 条件 2：其余负载退化 ≤ 20% ----
    let mut regression_details: Vec<String> = Vec::new();
    let mut regression_ok = true;
    for verdict in workloads.iter().filter(|verdict| !verdict.top_workload) {
        match (verdict.candidate_p95_ns, verdict.regression) {
            (None, _) => {
                regression_ok = false;
                regression_details.push(format!("{} 候选缺失", verdict.id.as_str()));
            }
            (Some(_), Some(regression)) if regression > config.max_regression => {
                regression_ok = false;
                regression_details.push(format!(
                    "{} 退化 {:.1}% > {:.0}%",
                    verdict.id.as_str(),
                    regression * 100.0,
                    config.max_regression * 100.0
                ));
            }
            (Some(_), Some(regression)) => regression_details.push(format!(
                "{} 退化 {:.1}%",
                verdict.id.as_str(),
                regression * 100.0
            )),
            (Some(_), None) => {
                regression_details.push(format!("{} 无退化", verdict.id.as_str()))
            }
        }
    }
    conditions.push(ConditionResult {
        name: format!(
            "2. 其余负载 p95 退化 ≤ {:.0}%",
            config.max_regression * 100.0
        ),
        satisfied: regression_ok,
        detail: regression_details.join("；"),
    });

    // ---- 条件 3：W9 读负载退化不超过基线（含测量噪声容差） ----
    let mut w9_ok = !w9.degradations.is_empty();
    let mut w9_details: Vec<String> = Vec::new();
    for degradation in &w9.degradations {
        // 允许比例上限 = 基线退化 × (1 + 容差)
        let allowed = degradation.baseline_ratio * (1.0 + config.w9_tolerance);
        if degradation.candidate_ratio > allowed {
            w9_ok = false;
            w9_details.push(format!(
                "{} 候选退化 {:.2} > 基线 {:.2}（含 {:.0}% 容差上限 {:.2}）",
                degradation.workload.as_str(),
                degradation.candidate_ratio,
                degradation.baseline_ratio,
                config.w9_tolerance * 100.0,
                allowed
            ));
        } else {
            w9_details.push(format!(
                "{} 候选 {:.2} ≤ 基线 {:.2}（含 {:.0}% 容差）",
                degradation.workload.as_str(),
                degradation.candidate_ratio,
                degradation.baseline_ratio,
                config.w9_tolerance * 100.0
            ));
        }
    }
    if w9.degradations.is_empty() {
        w9_details.push(format!("未测量：{}", w9.note));
    }
    conditions.push(ConditionResult {
        name: "3. W9 读写并发下读负载退化不超过基线".to_string(),
        satisfied: w9_ok,
        detail: w9_details.join("；"),
    });

    // ---- 条件 4：运维条件 ----
    let ops_failures = ops.failures();
    conditions.push(ConditionResult {
        name: "4. 运维条件（嵌入式/三平台/许可证/绑定/在线备份）".to_string(),
        satisfied: ops_failures.is_empty(),
        detail: if ops_failures.is_empty() {
            format!("全部满足；许可证：{}", ops.license)
        } else {
            ops_failures.join("；")
        },
    });

    // ---- 条件 5：导入路径 W6 可用 ----
    let import_ok = candidate
        .workload(WorkloadId::W6)
        .map(|result| result.work_units.unwrap_or(0) > 0)
        .unwrap_or(false);
    conditions.push(ConditionResult {
        name: "5. 导入路径 W6 可用".to_string(),
        satisfied: import_ok,
        detail: match candidate.workload(WorkloadId::W6) {
            Some(result) => format!(
                "W6 work_units={:?}（>0 表示导入路径可用）",
                result.work_units
            ),
            None => "候选未测量 W6".to_string(),
        },
    });

    // ---- 治理库守卫（Req 14.1）：候选与基线都不得是治理库 ----
    let governance_ok =
        candidate.engine != GOVERNANCE_ENGINE && baseline.engine != GOVERNANCE_ENGINE;
    conditions.push(ConditionResult {
        name: "6. 治理库不参与评估".to_string(),
        satisfied: governance_ok,
        detail: format!(
            "基线 {} / 候选 {}（治理库固定 {GOVERNANCE_ENGINE}）",
            baseline.engine, candidate.engine
        ),
    });

    let failed_conditions: Vec<String> = conditions
        .iter()
        .filter(|condition| !condition.satisfied)
        .map(|condition| format!("{}：{}", condition.name, condition.detail))
        .collect();
    let decision = if failed_conditions.is_empty() {
        GateDecision::Replace
    } else {
        GateDecision::KeepSqlite
    };

    GateReport {
        schema_version: GATE_REPORT_SCHEMA_VERSION,
        baseline_engine: baseline.engine.clone(),
        candidate_engine: candidate.engine.clone(),
        config: config.clone(),
        workloads,
        top_speedup_hits: hits,
        w9: w9.clone(),
        conditions,
        failed_conditions,
        decision,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::baseline_sqlite::{stage5_corpus, GOVERNANCE_ENGINE};
    use crate::candidates::{candidates, CANDIDATE_SQLITE_CSR};
    use crate::report::Corpus;
    use crate::stats::WorkloadStats;
    use crate::workload::{HarnessConfig, WorkloadResult};
    use crate::workloads::BenchSeed;

    fn corpus() -> Corpus {
        stage5_corpus(&BenchSeed::default())
    }

    fn stats(p95_ns: u64) -> WorkloadStats {
        WorkloadStats {
            iterations: 20,
            min_ns: p95_ns / 2,
            max_ns: p95_ns,
            mean_ns: p95_ns * 3 / 4,
            p50_ns: p95_ns / 2,
            p95_ns,
        }
    }

    /// 构造报告：`values` 为 (负载, p95_ns, work_units)
    fn report(engine: &str, values: &[(WorkloadId, u64, u64)]) -> BenchmarkReport {
        let workloads = values
            .iter()
            .map(|(id, p95, units)| WorkloadResult {
                id: *id,
                label: format!("负载 {}", id.as_str()),
                cold: stats(*p95 * 2),
                hot: stats(*p95),
                warmup_iterations: 3,
                work_units: Some(*units),
            })
            .collect();
        BenchmarkReport::new(engine, corpus(), HarnessConfig::default(), workloads)
    }

    /// 基线 8 负载，全部 1000 ns / 100 单位
    fn baseline_report() -> BenchmarkReport {
        report(
            "sqlite-tuned-p4096",
            &[
                (WorkloadId::W1, 1_000, 100),
                (WorkloadId::W2, 1_000, 100),
                (WorkloadId::W3, 1_000, 100),
                (WorkloadId::W4, 1_000, 100),
                (WorkloadId::W5, 1_000, 100),
                (WorkloadId::W6, 1_000, 100),
                (WorkloadId::W7, 1_000, 100),
                (WorkloadId::W8, 1_000, 100),
            ],
        )
    }

    fn passing_candidate() -> BenchmarkReport {
        report(
            CANDIDATE_SQLITE_CSR,
            &[
                (WorkloadId::W1, 100, 100),  // 10x
                (WorkloadId::W2, 100, 100),  // 10x
                (WorkloadId::W3, 100, 100),
                (WorkloadId::W4, 100, 100),
                (WorkloadId::W5, 1_100, 100), // +10% 退化，允许
                (WorkloadId::W6, 1_000, 500),
                (WorkloadId::W7, 1_000, 100),
                (WorkloadId::W8, 1_000, 100),
            ],
        )
    }

    fn passing_ops() -> OperationalFacts {
        candidates()
            .into_iter()
            .find(|candidate| candidate.name == CANDIDATE_SQLITE_CSR)
            .expect("SQLite+CSR")
            .facts
    }

    fn passing_w9() -> W9Observation {
        W9Observation {
            degradations: vec![
                ReadDegradation {
                    workload: WorkloadId::W1,
                    baseline_ratio: 3.0,
                    candidate_ratio: 1.5,
                },
                ReadDegradation {
                    workload: WorkloadId::W2,
                    baseline_ratio: 2.0,
                    candidate_ratio: 1.1,
                },
            ],
            note: "合成观测（单测）".to_string(),
        }
    }

    /// 全条件满足 → 允许替换
    #[test]
    fn all_conditions_pass_allows_replacement() {
        let report = evaluate(
            &baseline_report(),
            &passing_candidate(),
            &passing_ops(),
            &passing_w9(),
            &GateConfig::default(),
        );
        assert!(report.failed_conditions.is_empty(), "{:?}", report.failed_conditions);
        assert_eq!(report.decision, GateDecision::Replace);
        assert!(report.replacement_approved());
        assert_eq!(report.top_speedup_hits, 2, "W1/W2 达到 10x");
        assert!(report
            .conditions
            .iter()
            .all(|condition| condition.satisfied));
        // 退化口径：W5 +10%
        let w5 = report
            .workloads
            .iter()
            .find(|verdict| verdict.id == WorkloadId::W5)
            .expect("W5");
        assert!((w5.regression.expect("W5 有退化") - 0.10).abs() < 1e-9);
    }

    /// 只有一项达到 5 倍 → 保留 SQLite（条件 1）
    #[test]
    fn single_speedup_hit_keeps_sqlite() {
        let candidate = report(
            CANDIDATE_SQLITE_CSR,
            &[
                (WorkloadId::W1, 100, 100),
                (WorkloadId::W2, 900, 100),
                (WorkloadId::W3, 1_000, 100),
                (WorkloadId::W4, 1_000, 100),
                (WorkloadId::W5, 1_000, 100),
                (WorkloadId::W6, 1_000, 500),
                (WorkloadId::W7, 1_000, 100),
                (WorkloadId::W8, 1_000, 100),
            ],
        );
        let report = evaluate(
            &baseline_report(),
            &candidate,
            &passing_ops(),
            &passing_w9(),
            &GateConfig::default(),
        );
        assert_eq!(report.decision, GateDecision::KeepSqlite);
        assert_eq!(report.top_speedup_hits, 1);
        assert!(report
            .failed_conditions
            .iter()
            .any(|condition| condition.starts_with("1.")));
    }

    /// 其余负载退化超过 20% → 保留 SQLite（条件 2）
    #[test]
    fn regression_over_threshold_keeps_sqlite() {
        let values = vec![
            (WorkloadId::W1, 100, 100),
            (WorkloadId::W2, 100, 100),
            (WorkloadId::W3, 1_000, 100),
            (WorkloadId::W4, 1_201, 100), // 非前三负载，退化 20.1%
            (WorkloadId::W5, 1_000, 100),
            (WorkloadId::W6, 1_000, 500),
            (WorkloadId::W7, 1_000, 100),
            (WorkloadId::W8, 1_000, 100),
        ];
        let report = evaluate(
            &baseline_report(),
            &report(CANDIDATE_SQLITE_CSR, &values),
            &passing_ops(),
            &passing_w9(),
            &GateConfig::default(),
        );
        assert_eq!(report.decision, GateDecision::KeepSqlite);
        assert!(
            report
                .failed_conditions
                .iter()
                .any(|condition| condition.starts_with("2.") && condition.contains("20.1%")),
            "{:?}",
            report.failed_conditions
        );
    }

    /// 其余负载候选缺失 → 不可证明，保留 SQLite（条件 2）
    #[test]
    fn missing_non_top_workload_keeps_sqlite() {
        let candidate = report(
            CANDIDATE_SQLITE_CSR,
            &[
                (WorkloadId::W1, 100, 100),
                (WorkloadId::W2, 100, 100),
                (WorkloadId::W3, 1_000, 100),
                (WorkloadId::W4, 1_000, 100),
                (WorkloadId::W5, 1_000, 100),
                (WorkloadId::W6, 1_000, 500),
                (WorkloadId::W7, 1_000, 100),
            ],
        );
        let report = evaluate(
            &baseline_report(),
            &candidate,
            &passing_ops(),
            &passing_w9(),
            &GateConfig::default(),
        );
        assert_eq!(report.decision, GateDecision::KeepSqlite);
        assert!(report
            .failed_conditions
            .iter()
            .any(|condition| condition.contains("w8 候选缺失")));
    }

    /// W9 未测量 → 保留 SQLite（条件 3，不允许「没测就算过」）
    #[test]
    fn unmeasured_w9_keeps_sqlite() {
        let report = evaluate(
            &baseline_report(),
            &passing_candidate(),
            &passing_ops(),
            &W9Observation::not_measured("本轮未实现 W9 并发负载"),
            &GateConfig::default(),
        );
        assert_eq!(report.decision, GateDecision::KeepSqlite);
        assert!(report
            .failed_conditions
            .iter()
            .any(|condition| condition.starts_with("3.") && condition.contains("未测量")));
    }

    /// W9 在测量噪声容差内（基线 2.0，候选 2.1 ≤ 2.2）→ 条件 3 通过
    #[test]
    fn w9_within_tolerance_passes() {
        let w9 = W9Observation {
            degradations: vec![ReadDegradation {
                workload: WorkloadId::W1,
                baseline_ratio: 2.0,
                candidate_ratio: 2.1,
            }],
            note: "合成观测".to_string(),
        };
        let report = evaluate(
            &baseline_report(),
            &passing_candidate(),
            &passing_ops(),
            &w9,
            &GateConfig::default(),
        );
        assert!(report
            .conditions
            .iter()
            .find(|condition| condition.name.starts_with("3."))
            .expect("条件 3")
            .satisfied);
        assert!(report.failed_conditions.is_empty(), "{:?}", report.failed_conditions);
    }

    /// W9 候选退化更大 → 保留 SQLite
    #[test]
    fn worse_w9_degradation_keeps_sqlite() {
        let w9 = W9Observation {
            degradations: vec![ReadDegradation {
                workload: WorkloadId::W1,
                baseline_ratio: 2.0,
                candidate_ratio: 2.5,
            }],
            note: "合成观测".to_string(),
        };
        let report = evaluate(
            &baseline_report(),
            &passing_candidate(),
            &passing_ops(),
            &w9,
            &GateConfig::default(),
        );
        assert_eq!(report.decision, GateDecision::KeepSqlite);
        assert!(report
            .failed_conditions
            .iter()
            .any(|condition| condition.contains("候选退化 2.50 > 基线 2.00")));
    }

    /// 运维事实未核实 → 保留 SQLite（条件 4）
    #[test]
    fn unverified_ops_keep_sqlite() {
        let mut ops = passing_ops();
        ops.online_consistent_backup =
            crate::candidates::Fact::Unverified("未核实".to_string());
        let report = evaluate(
            &baseline_report(),
            &passing_candidate(),
            &ops,
            &passing_w9(),
            &GateConfig::default(),
        );
        assert_eq!(report.decision, GateDecision::KeepSqlite);
        assert!(report
            .failed_conditions
            .iter()
            .any(|condition| condition.contains("在线一致性备份")));
    }

    /// 候选未测 W6 → 导入路径不可用，保留 SQLite（条件 5）
    #[test]
    fn missing_import_path_keeps_sqlite() {
        let candidate = report(
            CANDIDATE_SQLITE_CSR,
            &[
                (WorkloadId::W1, 100, 100),
                (WorkloadId::W2, 100, 100),
                (WorkloadId::W3, 1_000, 100),
                (WorkloadId::W4, 1_000, 100),
                (WorkloadId::W5, 1_000, 100),
                (WorkloadId::W7, 1_000, 100),
                (WorkloadId::W8, 1_000, 100),
            ],
        );
        let report = evaluate(
            &baseline_report(),
            &candidate,
            &passing_ops(),
            &passing_w9(),
            &GateConfig::default(),
        );
        assert!(report
            .failed_conditions
            .iter()
            .any(|condition| condition.starts_with("5.")));
    }

    /// 治理库不得出现在评估报告里（Req 14.1，条件 6）
    #[test]
    fn governance_engine_is_rejected() {
        let mut candidate = passing_candidate();
        candidate.engine = GOVERNANCE_ENGINE.to_string();
        let report = evaluate(
            &baseline_report(),
            &candidate,
            &passing_ops(),
            &passing_w9(),
            &GateConfig::default(),
        );
        assert_eq!(report.decision, GateDecision::KeepSqlite);
        assert!(report
            .failed_conditions
            .iter()
            .any(|condition| condition.starts_with("6.")));
    }

    /// 决策报告 JSON 可归档并可无损解析
    #[test]
    fn gate_report_json_round_trips() {
        let report = evaluate(
            &baseline_report(),
            &passing_candidate(),
            &passing_ops(),
            &passing_w9(),
            &GateConfig::default(),
        );
        let json = report.to_json_pretty().expect("序列化");
        assert!(json.contains("\"decision\": \"replace\""));
        assert!(json.contains("\"frequency_source\""));
        let parsed: GateReport = serde_json::from_str(&json).expect("解析");
        // 浮点尾数在 JSON 往返后可能差最后一位，按语义字段比对
        assert_eq!(parsed.decision, report.decision);
        assert_eq!(parsed.baseline_engine, report.baseline_engine);
        assert_eq!(parsed.candidate_engine, report.candidate_engine);
        assert_eq!(parsed.config, report.config);
        assert_eq!(parsed.conditions, report.conditions);
        assert_eq!(parsed.failed_conditions, report.failed_conditions);
        assert_eq!(parsed.workloads.len(), report.workloads.len());
        assert_eq!(parsed.top_speedup_hits, report.top_speedup_hits);
    }

    /// 归档：读取 `CW_ADR_STAGE5_EVIDENCE` 下的阶段 5 报告并落盘决策 JSON
    ///
    /// ```text
    /// $env:CW_ADR_STAGE5_EVIDENCE = "<证据目录>"
    /// cargo test --test adr_harness -- --ignored --nocapture stage5_decision_gate
    /// ```
    #[test]
    #[ignore = "阶段 5 归档：需 CW_ADR_STAGE5_EVIDENCE 并 --ignored 运行"]
    fn stage5_decision_gate() {
        let dir = std::env::var("CW_ADR_STAGE5_EVIDENCE")
            .expect("必须设置 CW_ADR_STAGE5_EVIDENCE");
        let dir = std::path::PathBuf::from(dir);
        let load = |name: &str| -> BenchmarkReport {
            let raw = std::fs::read_to_string(dir.join(name))
                .unwrap_or_else(|err| panic!("读取 {name}: {err}"));
            serde_json::from_str(&raw).unwrap_or_else(|err| panic!("解析 {name}: {err}"))
        };
        let baseline = load("stage5-baseline-sqlite-p4096.json");
        let candidate = load("stage5-candidate-sqlite-csr.json");

        let ops = candidates()
            .into_iter()
            .find(|candidate| candidate.name == CANDIDATE_SQLITE_CSR)
            .expect("SQLite+CSR")
            .facts;
        // W9 观测：优先读 `stage5_w9_archive` 的实测结果；缺失时 fail-closed
        let w9_path = dir.join("stage5-w9-observation.json");
        let w9 = match std::fs::read_to_string(&w9_path) {
            Ok(raw) => serde_json::from_str(&raw)
                .unwrap_or_else(|err| panic!("解析 {}: {err}", w9_path.display())),
            Err(err) => W9Observation::not_measured(format!(
                "未找到 {}（{err}）；先运行 stage5_w9_archive",
                w9_path.display()
            )),
        };
        let report = evaluate(&baseline, &candidate, &ops, &w9, &GateConfig::default());
        let json = report.to_json_pretty().expect("序列化");
        std::fs::write(dir.join("stage5-decision-gate.json"), format!("{json}\n"))
            .expect("写决策报告");

        println!(
            "CW_ADR_STAGE5_GATE decision={:?} hits={} failed={:?}",
            report.decision, report.top_speedup_hits, report.failed_conditions
        );
        for verdict in &report.workloads {
            println!(
                "CW_ADR_STAGE5_GATE {} speedup={:?} regression={:?}",
                verdict.id.as_str(),
                verdict.speedup,
                verdict.regression
            );
        }
    }
}
