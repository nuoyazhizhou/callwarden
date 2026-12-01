//! 样本统计：nearest-rank 百分位与基础汇总（design §7.1 的 p50 / p95 指标）
//!
//! 采用 nearest-rank 定义：`p` 分位 = 升序样本中第 `ceil(p/100 * n)` 个（1 基），
//! 与 Prometheus / HdrHistogram 的常用口径一致，取值必然落在真实样本上，便于人工复核。

use std::time::Duration;

use serde::{Deserialize, Serialize};

/// 单组样本的统计结果（冷缓存组或热缓存组各一份）
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkloadStats {
    /// 样本数
    pub iterations: u32,
    /// 最小值（纳秒）
    pub min_ns: u64,
    /// 最大值（纳秒）
    pub max_ns: u64,
    /// 平均值（纳秒，向下取整）
    pub mean_ns: u64,
    /// p50（纳秒）
    pub p50_ns: u64,
    /// p95（纳秒）
    pub p95_ns: u64,
}

impl WorkloadStats {
    /// 空样本的统计（`iterations = 0`，其余为 0，不做除零）
    pub fn empty() -> Self {
        Self {
            iterations: 0,
            min_ns: 0,
            max_ns: 0,
            mean_ns: 0,
            p50_ns: 0,
            p95_ns: 0,
        }
    }

    /// 由样本计算统计量
    ///
    /// 会复制并按升序排序，不修改调用方数据。
    pub fn from_samples(samples: &[Duration]) -> Self {
        if samples.is_empty() {
            return Self::empty();
        }
        let mut nanos: Vec<u64> = samples.iter().map(Duration::as_nanos).map(|n| n as u64).collect();
        nanos.sort_unstable();
        let total: u128 = nanos.iter().map(|n| *n as u128).sum();
        Self {
            iterations: nanos.len() as u32,
            min_ns: nanos[0],
            max_ns: nanos[nanos.len() - 1],
            mean_ns: (total / nanos.len() as u128) as u64,
            p50_ns: percentile_ns(&nanos, 50.0),
            p95_ns: percentile_ns(&nanos, 95.0),
        }
    }
}

/// nearest-rank 百分位；`sorted` 必须已升序且非空，`percentile ∈ (0, 100]`
pub fn percentile_ns(sorted: &[u64], percentile: f64) -> u64 {
    if sorted.is_empty() {
        return 0;
    }
    let rank = (percentile / 100.0 * sorted.len() as f64).ceil() as usize;
    let index = rank.saturating_sub(1).min(sorted.len() - 1);
    sorted[index]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn millis(values: &[u64]) -> Vec<Duration> {
        values.iter().map(|v| Duration::from_millis(*v)).collect()
    }

    /// 20 个样本：p50 = 第 10 个，p95 = 第 19 个（nearest-rank）
    #[test]
    fn percentile_uses_nearest_rank() {
        let samples = millis(&[
            1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20,
        ]);
        let stats = WorkloadStats::from_samples(&samples);
        assert_eq!(stats.iterations, 20);
        assert_eq!(stats.min_ns, 1_000_000);
        assert_eq!(stats.max_ns, 20_000_000);
        assert_eq!(stats.p50_ns, 10_000_000, "p50 必须是第 10 个样本");
        assert_eq!(stats.p95_ns, 19_000_000, "p95 必须是第 19 个样本");
        assert_eq!(stats.mean_ns, 10_500_000);
    }

    /// 升序输入无需再排序，乱序也必须得到同样结果
    #[test]
    fn percentile_sorts_unsorted_samples() {
        let stats = WorkloadStats::from_samples(&millis(&[5, 1, 3, 2, 4]));
        assert_eq!(stats.min_ns, 1_000_000);
        assert_eq!(stats.max_ns, 5_000_000);
        assert_eq!(stats.p50_ns, 3_000_000);
        assert_eq!(stats.p95_ns, 5_000_000);
    }

    /// 单样本：所有统计量都等于该样本
    #[test]
    fn single_sample_repeats_everywhere() {
        let stats = WorkloadStats::from_samples(&millis(&[7]));
        assert_eq!(stats.iterations, 1);
        assert_eq!(stats.min_ns, 7_000_000);
        assert_eq!(stats.max_ns, 7_000_000);
        assert_eq!(stats.mean_ns, 7_000_000);
        assert_eq!(stats.p50_ns, 7_000_000);
        assert_eq!(stats.p95_ns, 7_000_000);
    }

    /// 空样本：全 0，不 panic、不除零
    #[test]
    fn empty_samples_are_zeroed() {
        let stats = WorkloadStats::from_samples(&[]);
        assert_eq!(stats, WorkloadStats::empty());
        assert_eq!(percentile_ns(&[], 95.0), 0);
    }

    /// 百分位边界：p100 取最大值，极小百分位取最小值
    #[test]
    fn percentile_boundaries_are_clamped() {
        let sorted = [3u64, 9, 27];
        assert_eq!(percentile_ns(&sorted, 100.0), 27);
        assert_eq!(percentile_ns(&sorted, 1.0), 3);
    }
}
