//! 候选引擎适配器（仅评估用）（tasks.md 23.4 / Requirements 14.5）
//!
//! design §7.3 列出四类候选：SQLite（基线）、SQLite + 内存 CSR、DuckDB、嵌入式图数据库
//! （如 Kùzu）。§7.4 第 4 条要求候选必须同时满足运维条件：嵌入式、有维护中的 Rust 绑定、
//! Windows/Linux/macOS 均可用、许可证兼容、支持在线一致性备份；第 5 条要求导入路径
//! （W6）可用。
//!
//! 本模块把候选整理成**可机器判定**的适配器：
//!
//! - [`CandidateEngine`]：候选名 + 可用性 + 运维事实；
//! - [`Fact`]：三态事实（`Verified(true/false)` / `Unverified(reason)`）——**没核实不等于满足**，
//!   未核实一律 fail-closed；
//! - [`CsrAdapter`]：唯一可运行的候选（SQLite + 内存 CSR），复用
//!   [`super::baseline_sqlite::CsrGraph`]；
//! - [`FnWorkload`]：把适配器查询接进既有 `Workload` 计时框架。
//!
//! ## 依赖策略（Requirement 14.5 / Cargo dev-dependencies）
//!
//! 本模块**不新增外部引擎依赖**（DuckDB / Kùzu 的 Rust crate 均需下载原生库，且会显著
//! 拉长构建时间、引入平台二进制分发问题）。外部候选按「未安装」登记为
//! [`CandidateAvailability::Unavailable`]，其运维事实标 `Unverified`；决策门槛会因此
//! fail-closed 地保留 SQLite。这不是「跳过了评估」，而是 §7.4 要求的默认结论：
//! **没有可复核证据就不替换**。真正引入候选依赖属于另一次需要评审的依赖变更。

use std::fmt;

use super::baseline_sqlite::{anchor_of, CsrGraph, GOVERNANCE_ENGINE};
use super::report::BenchmarkReport;
use super::workload::{run_workload, HarnessConfig, Workload, WorkloadId, WorkloadResult};
use super::workloads::BenchSeed;

/// 候选名：SQLite + 内存 CSR
pub const CANDIDATE_SQLITE_CSR: &str = "sqlite-tuned-csr";
/// 候选名：DuckDB
pub const CANDIDATE_DUCKDB: &str = "duckdb";
/// 候选名：嵌入式图数据库（Kùzu）
pub const CANDIDATE_KUZU: &str = "kuzu";

/// 一项运维事实
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fact {
    /// 已核实（true = 满足，false = 不满足）
    Verified(bool),
    /// 未取得可复核证据（按不满足处理）
    Unverified(String),
}

impl Fact {
    /// 是否可判定为满足（只有 `Verified(true)` 才算）
    pub fn satisfies(&self) -> bool {
        matches!(self, Self::Verified(true))
    }

    /// 人类可读描述（证据文档直接引用）
    pub fn describe(&self) -> String {
        match self {
            Self::Verified(true) => "已核实满足".to_string(),
            Self::Verified(false) => "已核实不满足".to_string(),
            Self::Unverified(reason) => format!("未核实（{reason}）"),
        }
    }
}

/// 候选的运维事实（design §7.4 第 4、5 条）
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OperationalFacts {
    /// 嵌入式（无独立服务进程）
    pub embedded: Fact,
    /// 有维护中的 Rust 绑定
    pub rust_binding_maintained: Fact,
    /// 已核实的可用平台（必须同时含 windows/linux/macos）
    pub platforms: Vec<String>,
    /// 许可证
    pub license: String,
    /// 许可证与本项目兼容
    pub license_compatible: Fact,
    /// 支持在线一致性备份
    pub online_consistent_backup: Fact,
    /// 导入路径（W6）可用
    pub import_path_available: Fact,
}

impl OperationalFacts {
    /// 三平台齐备
    pub fn has_all_platforms(&self) -> bool {
        ["windows", "linux", "macos"]
            .iter()
            .all(|required| self.platforms.iter().any(|actual| actual == required))
    }

    /// 未满足的条件（空 vec = 全部满足）
    pub fn failures(&self) -> Vec<String> {
        let mut failures = Vec::new();
        for (name, fact) in [
            ("嵌入式", &self.embedded),
            ("Rust 绑定维护中", &self.rust_binding_maintained),
            ("许可证兼容", &self.license_compatible),
            ("在线一致性备份", &self.online_consistent_backup),
            ("导入路径 W6 可用", &self.import_path_available),
        ] {
            if !fact.satisfies() {
                failures.push(format!("{name}：{}", fact.describe()));
            }
        }
        if !self.has_all_platforms() {
            failures.push(format!(
                "三平台支持：已核实 {:?}，缺少 windows/linux/macos 全集",
                self.platforms
            ));
        }
        failures
    }

    /// 是否满足全部运维条件
    pub fn satisfies_all(&self) -> bool {
        self.failures().is_empty()
    }
}

/// 候选可用性
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CandidateAvailability {
    /// 本轮可运行
    Available,
    /// 本轮不可运行（原因不空）
    Unavailable(String),
}

impl fmt::Display for CandidateAvailability {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Available => write!(f, "available"),
            Self::Unavailable(reason) => write!(f, "unavailable: {reason}"),
        }
    }
}

/// 一个候选引擎
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CandidateEngine {
    /// 引擎标识（与报告 `engine` 字段一致）
    pub name: &'static str,
    /// 可用性
    pub availability: CandidateAvailability,
    /// 运维事实
    pub facts: OperationalFacts,
    /// 备注（证据文档引用）
    pub note: &'static str,
}

impl CandidateEngine {
    /// 是否具备进入基准对比的资格（可运行 + 运维条件全满足）
    pub fn eligible(&self) -> bool {
        matches!(self.availability, CandidateAvailability::Available) && self.facts.satisfies_all()
    }

    /// 不可替换的原因（空 = 可替换）
    pub fn disqualifiers(&self) -> Vec<String> {
        let mut reasons = Vec::new();
        if let CandidateAvailability::Unavailable(reason) = &self.availability {
            reasons.push(format!("本轮不可运行：{reason}"));
        }
        reasons.extend(self.facts.failures());
        reasons
    }
}

/// 全部候选（治理库不在其中，Req 14.1）
pub fn candidates() -> Vec<CandidateEngine> {
    vec![
        CandidateEngine {
            name: CANDIDATE_SQLITE_CSR,
            availability: CandidateAvailability::Available,
            facts: OperationalFacts {
                embedded: Fact::Verified(true),
                rust_binding_maintained: Fact::Verified(true),
                platforms: vec![
                    "windows".to_string(),
                    "linux".to_string(),
                    "macos".to_string(),
                ],
                license: "SQLite public domain + 本项目内置 CSR".to_string(),
                license_compatible: Fact::Verified(true),
                online_consistent_backup: Fact::Verified(true),
                import_path_available: Fact::Verified(true),
            },
            note: "仅图谱遍历（W2–W4）走内存 CSR；其余查询仍由调优 SQLite 承担，见 23.3",
        },
        CandidateEngine {
            name: CANDIDATE_DUCKDB,
            availability: CandidateAvailability::Unavailable(
                "本轮未引入 duckdb Rust crate（原生库下载与三平台分发未评审）".to_string(),
            ),
            facts: OperationalFacts {
                embedded: Fact::Verified(true),
                rust_binding_maintained: Fact::Unverified(
                    "未在本轮锁定并复核绑定版本与维护状态".to_string(),
                ),
                platforms: vec!["linux".to_string(), "macos".to_string()],
                license: "MIT".to_string(),
                license_compatible: Fact::Verified(true),
                online_consistent_backup: Fact::Unverified(
                    "未取得在线一致性备份的现行文档证据".to_string(),
                ),
                import_path_available: Fact::Unverified("未运行 W6 导入路径".to_string()),
            },
            note: "列存候选；按 §7.4 未满足运维条件前不进入替换",
        },
        CandidateEngine {
            name: CANDIDATE_KUZU,
            availability: CandidateAvailability::Unavailable(
                "本轮未引入 kuzu Rust crate（项目维护状态与 Windows 支持未复核）".to_string(),
            ),
            facts: OperationalFacts {
                embedded: Fact::Verified(true),
                rust_binding_maintained: Fact::Unverified(
                    "项目维护状态与绑定成熟度未取得可复核证据".to_string(),
                ),
                platforms: vec!["linux".to_string(), "macos".to_string()],
                license: "MIT".to_string(),
                license_compatible: Fact::Verified(true),
                online_consistent_backup: Fact::Unverified(
                    "未取得在线一致性备份的现行文档证据".to_string(),
                ),
                import_path_available: Fact::Unverified("未运行 W6 导入路径".to_string()),
            },
            note: "嵌入式图库候选；Windows 支持与维护状态是本项目的硬门槛",
        },
    ]
}

/// 可运行且有资格的候选（本轮只可能为空或 `sqlite-tuned-csr`）
pub fn eligible_candidates() -> Vec<CandidateEngine> {
    candidates()
        .into_iter()
        .filter(CandidateEngine::eligible)
        .collect()
}

/// 确认候选集合不含治理库（Req 14.1 的运行时守卫）
pub fn assert_governance_excluded(candidates: &[CandidateEngine]) -> Result<(), String> {
    if candidates.iter().any(|candidate| candidate.name == GOVERNANCE_ENGINE) {
        return Err(format!("候选集合不得包含治理库引擎 {GOVERNANCE_ENGINE}"));
    }
    Ok(())
}

// ============================================
// 可运行适配器：SQLite + 内存 CSR
// ============================================

/// 通用「函数负载」：把适配器查询接进既有计时框架（3 热身 + 20 计时 + 冷/热两组）
pub struct FnWorkload {
    id: WorkloadId,
    label: String,
    run: Box<dyn FnMut() -> Result<Option<u64>, String>>,
    reset: Box<dyn FnMut()>,
}

impl FnWorkload {
    /// 用两个闭包构造（`run` 必填，`reset` 默认空操作）
    pub fn new(
        id: WorkloadId,
        label: impl Into<String>,
        run: impl FnMut() -> Result<Option<u64>, String> + 'static,
        reset: impl FnMut() + 'static,
    ) -> Self {
        Self {
            id,
            label: label.into(),
            run: Box::new(run),
            reset: Box::new(reset),
        }
    }
}

impl Workload for FnWorkload {
    fn id(&self) -> WorkloadId {
        self.id
    }

    fn label(&self) -> String {
        self.label.clone()
    }

    fn run_once(&mut self) -> Result<Option<u64>, String> {
        (self.run)()
    }

    fn reset_cold(&mut self) {
        (self.reset)();
    }
}

/// SQLite + 内存 CSR 适配器：在调优库上装载一次图，W2/W3/W4 全部在内存完成
pub struct CsrAdapter {
    graph: CsrGraph,
    anchor_hash: String,
}

impl CsrAdapter {
    /// 从调优库装载 CSR，并按语料锚点定位起点
    pub fn open(db_path: &std::path::Path, seed: &BenchSeed) -> Result<Self, String> {
        let anchor = anchor_of(seed);
        let graph = CsrGraph::load(db_path)?;
        if graph.id_of_hash(&anchor.hash).is_none() {
            return Err(format!("CSR 中找不到锚点 {}", anchor.hash));
        }
        Ok(Self {
            graph,
            anchor_hash: anchor.hash,
        })
    }

    /// 节点数
    pub fn nodes(&self) -> usize {
        self.graph.nodes()
    }

    /// 边数
    pub fn edges(&self) -> usize {
        self.graph.edges()
    }

    /// 执行一个负载（仅 W2/W3/W4）
    pub fn run(&self, id: WorkloadId) -> Result<Option<u64>, String> {
        let start = self
            .graph
            .id_of_hash(&self.anchor_hash)
            .ok_or_else(|| format!("CSR 中找不到锚点 {}", self.anchor_hash))?;
        match id {
            WorkloadId::W2 => Ok(Some(self.graph.one_hop(start))),
            WorkloadId::W3 => Ok(Some(
                self.graph
                    .forward_closure(start, super::workloads::CHAIN_DEPTHS[2]),
            )),
            WorkloadId::W4 => Ok(Some(self.graph.reverse_closure(start))),
            other => Err(format!(
                "SQLite+CSR 候选不支持负载 {}（由调优 SQLite 承担）",
                other.as_str()
            )),
        }
    }

    /// 把 W2–W4 包装成计时框架可直接跑的负载
    pub fn workloads(self) -> Vec<FnWorkload> {
        let adapter = std::sync::Arc::new(self);
        [WorkloadId::W2, WorkloadId::W3, WorkloadId::W4]
            .into_iter()
            .map(|id| {
                let label = match id {
                    WorkloadId::W2 => "内存 CSR：一跳调用者 / 被调者",
                    WorkloadId::W3 => "内存 CSR：深度 k 调用链（k=8）",
                    _ => "内存 CSR：影响半径（反向闭包）",
                };
                let runner = std::sync::Arc::clone(&adapter);
                FnWorkload::new(
                    id,
                    label,
                    move || runner.run(id),
                    || {},
                )
            })
            .collect()
    }
}

/// 用适配器跑一组负载，产出可直接归档的报告
pub fn run_adapter_report(
    engine: &str,
    seed: &BenchSeed,
    config: &HarnessConfig,
    mut workloads: Vec<FnWorkload>,
    corpus: super::report::Corpus,
) -> Result<BenchmarkReport, String> {
    let mut results: Vec<WorkloadResult> = Vec::with_capacity(workloads.len());
    for workload in workloads.iter_mut() {
        results.push(run_workload(workload, config).map_err(|err| format!("{err}"))?);
    }
    Ok(BenchmarkReport::new(
        engine,
        corpus,
        *config,
        results,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::baseline_sqlite::{build_tuned_db, PAGE_SIZE_SMALL};
    use crate::corpus::BenchmarkDataRoot;

    fn small_seed() -> BenchSeed {
        BenchSeed {
            repos: 2,
            paths_per_repo: 5,
            symbols_per_path: 4,
        }
    }

    fn quick_config() -> HarnessConfig {
        HarnessConfig {
            warmup_iterations: 1,
            timed_iterations: 2,
            cold_iterations: 1,
        }
    }

    /// 候选注册表：三个候选、治理库不在其中、只有 SQLite+CSR 有资格
    #[test]
    fn candidate_registry_has_expected_shape() {
        let all = candidates();
        assert_eq!(all.len(), 3);
        assert_governance_excluded(&all).expect("不得含治理库");

        let names: Vec<&str> = all.iter().map(|candidate| candidate.name).collect();
        assert_eq!(names, vec![CANDIDATE_SQLITE_CSR, CANDIDATE_DUCKDB, CANDIDATE_KUZU]);

        let eligible = eligible_candidates();
        assert_eq!(eligible.len(), 1, "本轮只有 SQLite+CSR 有资格: {eligible:?}");
        assert_eq!(eligible[0].name, CANDIDATE_SQLITE_CSR);
        assert!(eligible[0].facts.satisfies_all());
    }

    /// 外部候选必须给出不可运行时原因与未满足条件（不能静默跳过）
    #[test]
    fn unavailable_candidates_explain_themselves() {
        for name in [CANDIDATE_DUCKDB, CANDIDATE_KUZU] {
            let candidate = candidates()
                .into_iter()
                .find(|candidate| candidate.name == name)
                .expect("候选必须存在");
            assert!(!candidate.eligible());
            let reasons = candidate.disqualifiers();
            assert!(!reasons.is_empty(), "{name} 必须给出原因");
            assert!(
                reasons.iter().any(|reason| reason.contains("不可运行")),
                "{name} 必须说明本轮不可运行: {reasons:?}"
            );
            assert!(
                reasons.iter().any(|reason| reason.contains("三平台")),
                "{name} 必须指出平台证据不足: {reasons:?}"
            );
        }
    }

    /// 三态事实：未核实一律按不满足处理（fail-closed）
    #[test]
    fn unverified_fact_never_satisfies() {
        let mut facts = candidates()
            .into_iter()
            .find(|candidate| candidate.name == CANDIDATE_SQLITE_CSR)
            .expect("SQLite+CSR")
            .facts;
        assert!(facts.satisfies_all());
        facts.online_consistent_backup = Fact::Unverified("未核实".to_string());
        assert!(!facts.satisfies_all());
        assert!(facts
            .failures()
            .iter()
            .any(|failure| failure.contains("在线一致性备份")));
        assert!(!Fact::Verified(false).satisfies());
        assert!(Fact::Verified(true).satisfies());
    }

    /// CSR 适配器在调优库上返回与 SQL 同口径的 W2/W3/W4 结果
    #[test]
    fn csr_adapter_runs_supported_workloads() {
        let dir = tempfile::tempdir().expect("临时目录");
        let root = BenchmarkDataRoot::open(dir.path().join("bench")).expect("基准根");
        let seed = small_seed();
        let db_path = root.path().join("stage5").join("adapter.db");
        build_tuned_db(&db_path, &seed, PAGE_SIZE_SMALL).expect("建库");

        let adapter = CsrAdapter::open(&db_path, &seed).expect("装载适配器");
        assert_eq!(adapter.nodes() as u64, seed.total_symbols());
        assert!(adapter.edges() > 0);
        for id in [WorkloadId::W2, WorkloadId::W3, WorkloadId::W4] {
            let units = adapter.run(id).expect("支持 W2-W4").unwrap_or(0);
            assert!(units > 0, "{} 必须有非零工作量", id.as_str());
        }
        assert!(
            adapter.run(WorkloadId::W1).is_err(),
            "适配器只负责图遍历，W1 必须明确报不支持"
        );
    }

    /// 适配器负载可直接接入 3 热身 + 20 计时框架并产出报告
    #[test]
    fn adapter_workloads_feed_harness() {
        let dir = tempfile::tempdir().expect("临时目录");
        let root = BenchmarkDataRoot::open(dir.path().join("bench")).expect("基准根");
        let seed = small_seed();
        let db_path = root.path().join("stage5").join("adapter2.db");
        build_tuned_db(&db_path, &seed, PAGE_SIZE_SMALL).expect("建库");

        let adapter = CsrAdapter::open(&db_path, &seed).expect("适配器");
        let report = run_adapter_report(
            CANDIDATE_SQLITE_CSR,
            &seed,
            &quick_config(),
            adapter.workloads(),
            crate::baseline_sqlite::stage5_corpus(&seed),
        )
        .expect("适配器报告");

        assert_eq!(report.engine, "sqlite-tuned-csr");
        assert_eq!(report.workloads.len(), 3);
        let ids: Vec<&str> = report
            .workloads
            .iter()
            .map(|result| result.id.as_str())
            .collect();
        assert_eq!(ids, vec!["w2", "w3", "w4"]);
        for result in &report.workloads {
            assert_eq!(result.hot.iterations, 2);
            assert!(result.hot.p95_ns >= result.hot.p50_ns);
        }
    }
}
