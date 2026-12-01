//! 负载接口与测量循环（design §7.1 的 W1–W9、§7.2 的 3 热身 + 20 计时 + 冷/热两组）

use std::str::FromStr;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::stats::WorkloadStats;

/// 负载编号（design §7.1）
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WorkloadId {
    /// W1 符号点查
    W1,
    /// W2 一跳调用者/被调者
    W2,
    /// W3 深度 k 调用链
    W3,
    /// W4 影响半径
    W4,
    /// W5 带符号上下文的文本搜索
    W5,
    /// W6 批量导入一个 repo
    W6,
    /// W7 增量刷新
    W7,
    /// W8 统计与聚合
    W8,
    /// W9 读写并发
    W9,
}

impl WorkloadId {
    /// 全部 9 个负载，顺序即 §7.1 表格顺序
    pub const ALL: [WorkloadId; 9] = [
        Self::W1,
        Self::W2,
        Self::W3,
        Self::W4,
        Self::W5,
        Self::W6,
        Self::W7,
        Self::W8,
        Self::W9,
    ];

    /// 报告里的稳定取值（`w1`…`w9`）
    pub fn as_str(self) -> &'static str {
        match self {
            Self::W1 => "w1",
            Self::W2 => "w2",
            Self::W3 => "w3",
            Self::W4 => "w4",
            Self::W5 => "w5",
            Self::W6 => "w6",
            Self::W7 => "w7",
            Self::W8 => "w8",
            Self::W9 => "w9",
        }
    }

    /// design §7.1 的指标列
    pub fn metric(self) -> &'static str {
        match self {
            Self::W1 => "p50 / p95 延迟",
            Self::W2 => "p50 / p95",
            Self::W3 => "p95，结果集规模",
            Self::W4 => "p95",
            Self::W5 => "p95，扫描字节数",
            Self::W6 => "总耗时、峰值内存、写放大",
            Self::W7 => "p95",
            Self::W8 => "耗时",
            Self::W9 => "W1–W3 的 p95 退化比例",
        }
    }
}

impl FromStr for WorkloadId {
    type Err = HarnessError;

    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "w1" => Ok(Self::W1),
            "w2" => Ok(Self::W2),
            "w3" => Ok(Self::W3),
            "w4" => Ok(Self::W4),
            "w5" => Ok(Self::W5),
            "w6" => Ok(Self::W6),
            "w7" => Ok(Self::W7),
            "w8" => Ok(Self::W8),
            "w9" => Ok(Self::W9),
            other => Err(HarnessError::UnknownWorkload(other.to_string())),
        }
    }
}

/// 一个可测负载；引擎绑定由调用方实现，框架只负责计时与统计
pub trait Workload {
    /// 负载编号
    fn id(&self) -> WorkloadId;
    /// 人类可读名（报告里原样保留）
    fn label(&self) -> String;
    /// 执行一次；返回「工作量」计数（W3 结果集规模、W5 扫描字节数等），可为 `None`
    fn run_once(&mut self) -> Result<Option<u64>, String>;
    /// 冷缓存组之前的重置（重启 daemon、丢弃连接、清 page cache）；默认空操作
    fn reset_cold(&mut self) {}
}

/// 测量配置（design §7.2 的默认值）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct HarnessConfig {
    /// 热身次数（不计时）
    pub warmup_iterations: u32,
    /// 热缓存组计时次数
    pub timed_iterations: u32,
    /// 冷缓存组样本数（重启后首次）
    pub cold_iterations: u32,
}

impl Default for HarnessConfig {
    fn default() -> Self {
        // design §7.2：3 次热身 + 20 次计时；冷缓存是「重启后首次」，默认 1 个样本
        Self {
            warmup_iterations: 3,
            timed_iterations: 20,
            cold_iterations: 1,
        }
    }
}

impl HarnessConfig {
    /// 校验配置；`timed_iterations = 0` 会让 p95 无意义，直接拒绝
    pub fn validate(&self) -> Result<(), HarnessError> {
        if self.timed_iterations == 0 {
            return Err(HarnessError::InvalidConfig(
                "timed_iterations 必须至少为 1".to_string(),
            ));
        }
        if self.cold_iterations == 0 {
            return Err(HarnessError::InvalidConfig(
                "cold_iterations 必须至少为 1".to_string(),
            ));
        }
        Ok(())
    }
}

/// 测量错误
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum HarnessError {
    /// 配置非法
    #[error("测量配置非法: {0}")]
    InvalidConfig(String),
    /// 负载执行失败
    #[error("负载 {id:?} 执行失败: {message}")]
    WorkloadFailed {
        /// 负载编号
        id: WorkloadId,
        /// 负载返回的错误信息
        message: String,
    },
    /// 未知负载编号
    #[error("未知负载编号: {0}")]
    UnknownWorkload(String),
}

/// 单个负载的测量结果（冷/热两组 + 工作量）
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkloadResult {
    /// 负载编号
    pub id: WorkloadId,
    /// 负载名
    pub label: String,
    /// 冷缓存组（重置后首次执行）
    pub cold: WorkloadStats,
    /// 热缓存组（3 次热身之后的 20 次计时）
    pub hot: WorkloadStats,
    /// 热身次数（不计时）
    pub warmup_iterations: u32,
    /// 最后一次非空的工作量计数（结果集规模 / 扫描字节数等）
    pub work_units: Option<u64>,
}

/// 执行一个负载的完整测量序列
///
/// 顺序固定为：`reset_cold()` → 冷缓存组 → 热身（不计时）→ 热缓存组。
pub fn run_workload<W: Workload>(
    workload: &mut W,
    config: &HarnessConfig,
) -> Result<WorkloadResult, HarnessError> {
    config.validate()?;
    let id = workload.id();
    let mut work_units: Option<u64> = None;

    // 1. 冷缓存组：重置后首次执行
    workload.reset_cold();
    let mut cold_samples: Vec<Duration> = Vec::with_capacity(config.cold_iterations as usize);
    for _ in 0..config.cold_iterations {
        let (duration, units) = timed_once(workload, id)?;
        cold_samples.push(duration);
        work_units = units.or(work_units);
    }

    // 2. 热身：不计时
    for _ in 0..config.warmup_iterations {
        let units = workload
            .run_once()
            .map_err(|message| HarnessError::WorkloadFailed { id, message })?;
        work_units = units.or(work_units);
    }

    // 3. 热缓存组：计时
    let mut hot_samples: Vec<Duration> = Vec::with_capacity(config.timed_iterations as usize);
    for _ in 0..config.timed_iterations {
        let (duration, units) = timed_once(workload, id)?;
        hot_samples.push(duration);
        work_units = units.or(work_units);
    }

    Ok(WorkloadResult {
        id,
        label: workload.label(),
        cold: WorkloadStats::from_samples(&cold_samples),
        hot: WorkloadStats::from_samples(&hot_samples),
        warmup_iterations: config.warmup_iterations,
        work_units,
    })
}

/// 执行一次并计时
fn timed_once<W: Workload>(
    workload: &mut W,
    id: WorkloadId,
) -> Result<(Duration, Option<u64>), HarnessError> {
    let start = Instant::now();
    let units = workload
        .run_once()
        .map_err(|message| HarnessError::WorkloadFailed { id, message })?;
    Ok((start.elapsed(), units))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 计数型假负载：记录调用次数与 reset 次数，并可让第 N 次调用失败
    struct CountingWorkload {
        id: WorkloadId,
        calls: u32,
        resets: u32,
        fail_on_call: Option<u32>,
    }

    impl CountingWorkload {
        fn new(id: WorkloadId) -> Self {
            Self {
                id,
                calls: 0,
                resets: 0,
                fail_on_call: None,
            }
        }
    }

    impl Workload for CountingWorkload {
        fn id(&self) -> WorkloadId {
            self.id
        }
        fn label(&self) -> String {
            "计数负载".to_string()
        }
        fn run_once(&mut self) -> Result<Option<u64>, String> {
            self.calls += 1;
            if Some(self.calls) == self.fail_on_call {
                return Err("注入失败".to_string());
            }
            Ok(Some(u64::from(self.calls)))
        }
        fn reset_cold(&mut self) {
            self.resets += 1;
        }
    }

    /// 默认配置就是 design §7.2 的 3 热身 + 20 计时
    #[test]
    fn default_config_matches_design() {
        let config = HarnessConfig::default();
        assert_eq!(config.warmup_iterations, 3);
        assert_eq!(config.timed_iterations, 20);
        assert_eq!(config.cold_iterations, 1);
        assert!(config.validate().is_ok());
    }

    /// 非零校验：计时次数与冷组样本数不得为 0
    #[test]
    fn invalid_config_is_rejected() {
        let no_timed = HarnessConfig {
            timed_iterations: 0,
            ..HarnessConfig::default()
        };
        assert!(matches!(
            no_timed.validate(),
            Err(HarnessError::InvalidConfig(_))
        ));

        let no_cold = HarnessConfig {
            cold_iterations: 0,
            ..HarnessConfig::default()
        };
        assert!(matches!(
            no_cold.validate(),
            Err(HarnessError::InvalidConfig(_))
        ));
    }

    /// 调用序列：reset 1 次 → 冷 1 次 → 热身 3 次 → 计时 20 次，共 24 次执行
    #[test]
    fn run_sequence_is_cold_then_warmup_then_timed() {
        let mut workload = CountingWorkload::new(WorkloadId::W3);
        let result = run_workload(&mut workload, &HarnessConfig::default()).expect("测量必须成功");

        assert_eq!(workload.resets, 1, "冷缓存重置必须恰好一次");
        assert_eq!(workload.calls, 1 + 3 + 20, "冷 1 + 热身 3 + 计时 20");
        assert_eq!(result.id, WorkloadId::W3);
        assert_eq!(result.label, "计数负载");
        assert_eq!(result.warmup_iterations, 3);
        assert_eq!(result.cold.iterations, 1);
        assert_eq!(result.hot.iterations, 20);
        assert_eq!(result.work_units, Some(24), "工作量取最后一次非空值");
    }

    /// 负载失败时把负载编号与原因带回，不吞错
    #[test]
    fn workload_failure_is_reported_with_id() {
        let mut workload = CountingWorkload::new(WorkloadId::W6);
        workload.fail_on_call = Some(2);
        match run_workload(&mut workload, &HarnessConfig::default()) {
            Err(HarnessError::WorkloadFailed { id, message }) => {
                assert_eq!(id, WorkloadId::W6);
                assert_eq!(message, "注入失败");
            }
            other => panic!("期望 WorkloadFailed，实际 {other:?}"),
        }
    }

    /// 自定义迭代次数生效（含 0 热身）
    #[test]
    fn custom_iterations_are_honoured() {
        let mut workload = CountingWorkload::new(WorkloadId::W1);
        let config = HarnessConfig {
            warmup_iterations: 0,
            timed_iterations: 5,
            cold_iterations: 2,
        };
        let result = run_workload(&mut workload, &config).expect("测量必须成功");
        assert_eq!(workload.calls, 2 + 0 + 5);
        assert_eq!(result.cold.iterations, 2);
        assert_eq!(result.hot.iterations, 5);
    }

    /// 9 个负载编号：唯一、序列化名稳定、可解析、指标文本非空
    #[test]
    fn workload_ids_are_stable() {
        assert_eq!(WorkloadId::ALL.len(), 9);
        let names: Vec<&str> = WorkloadId::ALL.iter().map(|id| id.as_str()).collect();
        assert_eq!(
            names,
            vec!["w1", "w2", "w3", "w4", "w5", "w6", "w7", "w8", "w9"]
        );
        for id in WorkloadId::ALL {
            assert_eq!(id.as_str().parse::<WorkloadId>(), Ok(id));
            assert!(!id.metric().is_empty(), "指标文本不得为空");
            assert_eq!(
                serde_json::to_string(&id).expect("序列化"),
                format!("\"{}\"", id.as_str())
            );
        }
        assert!(matches!(
            "w10".parse::<WorkloadId>(),
            Err(HarnessError::UnknownWorkload(_))
        ));
    }
}
