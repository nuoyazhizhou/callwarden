//! workspace 分布与重复度测量（tasks.md 1.5 / design §3.3）
//!
//! 设计基线：`.kiro/specs/architecture-adr-convergence/design.md` §3.3
//! 「workspace 分布与重复度测量」、§6.1「路径规范化」；
//! Requirements 13.6（产出 §3.3 分布表与三项指标：路径别名率、内容重复率、越界收录率）。
//!
//! ## 测量口径
//!
//! 分布表分两个来源（`source`）：
//!
//! - `registry`：daemon 注册表 `daemon_workspaces`，每行一个 `workspace_instance_id`；
//!   `workspace_key` 为 instance id，`raw_root` 取 `host_real_root`（为空时回退
//!   `client_view_root`）。
//! - `main_db`：主库 `workspaces` 表，`workspace_key` 为 `workspaces.id`。
//!
//! 图谱计数（`files` / `symbols` / `calls` / `distinct_content_hashes` /
//! `shared_content_with_other_ws` / `abs_path_rel_rows`）只存在于主库，因此注册表行
//! 按「规范化 root 相等」attribution 到主库 workspace；匹配不到时全部计数为 0。这正是
//! M-07 里 Temp 目录残留「每个只有 2 个文件」的成因，不做任何补全或猜测。
//!
//! 三项指标：
//!
//! - 路径别名率 = `1 - 不同 canonical_root 数 / 注册行数`（只看 registry，对齐 M-07 的
//!   `1 - 239/250`）。
//! - 内容重复率 = `1 - 不同 current_content_hash 数 / file_instances 行数`（对齐 M-05；
//!   口径按设计原样，空哈希 `''` 也计入一个不同值）。
//! - 越界收录率 = `category ∈ {testcode, temp_dir, test_ws, foreign_install}` 的符号数 /
//!   总符号数（只看 main_db 行，避免注册表行重复计数）。
//!
//! ## 只读约束
//!
//! 主库与注册表都可以用 [`super::db_stats::open_readonly`] 打开（`mode=ro` +
//! `PRAGMA query_only=1`），本模块自身不执行任何写语句。统计按「每项一条 GROUP BY」
//! 展开，语句之间检查 30 秒预算（design §3.2）。
//!
//! ## 已知缺口（登记，未越界实施）
//!
//! - §6.1 的 Unicode NFC 归一化需要 `unicode-normalization` 依赖，`Cargo.toml` 不在本
//!   step 冻结白名单，因此当前只做大小写/分隔符/尾斜杠规范化，不做 NFC。
//! - 目录不存在时 `os_realpath` 必然失败；诊断不能因此丢掉整行，所以
//!   [`canonicalize_root`] 在 realpath 失败时退化为词法规范化（见函数文档），
//!   这与 §6.1「登记时返回 E_PATH_NOT_FOUND」是两套语义，前者用于迁移写入，后者用于
//!   事后诊断。

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use super::db_stats::{open_readonly, DbStatsError, STATS_QUERY_BUDGET};

// ============================================
// 错误类型
// ============================================

/// workspace 分布测量错误
#[derive(Debug, thiserror::Error)]
pub enum WorkspaceDistributionError {
    /// 底层 SQLite 错误
    #[error("sqlite 错误: {0}")]
    Sqlite(#[from] rusqlite::Error),
    /// 只读连接错误（复用 db_stats 的只读打开逻辑）
    #[error("只读连接错误: {0}")]
    Stats(#[from] DbStatsError),
    /// 统计预算耗尽（`op` 为超时的操作名）
    #[error("统计预算超时（操作 {op}，预算 {budget:?}）")]
    BudgetExceeded {
        /// 操作名
        op: String,
        /// 预算时长
        budget: Duration,
    },
}

// ============================================
// 数据模型（design §3.3）
// ============================================

/// 分布行来源
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkspaceSource {
    /// daemon 注册表 `daemon_workspaces`
    Registry,
    /// 主库 `workspaces`
    MainDb,
}

/// workspace 路径分类（design §3.3 的 ENUM）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkspaceCategory {
    /// callwarden 自身仓库
    SelfRepo,
    /// 已登记 root 的嵌套子目录
    NestedInRegistered,
    /// git worktree
    Worktree,
    /// `testcode/` 下的第三方仓库
    Testcode,
    /// 系统临时目录
    TempDir,
    /// `*_ws` 形态的测试目录
    TestWs,
    /// 无关的已安装程序目录
    ForeignInstall,
    /// 其它
    Other,
}

impl WorkspaceCategory {
    /// 序列化名（与 design §3.3 的枚举取值一致）
    pub fn as_str(self) -> &'static str {
        match self {
            Self::SelfRepo => "self_repo",
            Self::NestedInRegistered => "nested_in_registered",
            Self::Worktree => "worktree",
            Self::Testcode => "testcode",
            Self::TempDir => "temp_dir",
            Self::TestWs => "test_ws",
            Self::ForeignInstall => "foreign_install",
            Self::Other => "other",
        }
    }

    /// 是否属于「越界收录」集合（design §3.3 第三个指标）
    pub fn is_out_of_bound(self) -> bool {
        matches!(
            self,
            Self::Testcode | Self::TempDir | Self::TestWs | Self::ForeignInstall
        )
    }
}

/// 分布表的一行（字段顺序与 design §3.3 一致）
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceDistributionRow {
    /// 来源
    pub source: WorkspaceSource,
    /// registry：instance id；main_db：`workspaces.id`
    pub workspace_key: String,
    /// 原始 root（未规范化）
    pub raw_root: String,
    /// 按 §6.1 规范化的 root（目录不存在时为词法规范化结果）
    pub canonical_root: String,
    /// 路径分类
    pub category: WorkspaceCategory,
    /// `git rev-parse --git-common-dir`；目录不存在或非 git 目录为 `None`
    pub repo_common_dir: Option<String>,
    /// `file_instances` 行数
    pub files: u64,
    /// `symbols` 行数
    pub symbols: u64,
    /// `calls` 行数（按 caller 归属 workspace）
    pub calls: u64,
    /// 不同 `current_content_hash` 数（排除空哈希）
    pub distinct_content_hashes: u64,
    /// 与其它 workspace 共享的内容哈希数
    pub shared_content_with_other_ws: u64,
    /// `rel_path` 为绝对路径的行数（M-06）
    pub abs_path_rel_rows: u64,
    /// 治理表中引用该 workspace 的行数
    pub governance_refs: u64,
}

/// 三项指标与它们的分子分母（便于在报告里复核口径）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DistributionMetrics {
    /// 注册表行数
    pub registry_rows: u64,
    /// 注册表行中不同 canonical_root 数
    pub distinct_canonical_roots: u64,
    /// 路径别名率 = 1 - distinct_canonical_roots / registry_rows
    pub path_alias_rate: f64,
    /// `file_instances` 总行数
    pub file_instances_rows: u64,
    /// 不同 `current_content_hash` 数
    pub distinct_content_hashes: u64,
    /// 内容重复率 = 1 - distinct_content_hashes / file_instances_rows
    pub content_duplication_rate: f64,
    /// 主库 workspace 的总符号数
    pub total_symbols: u64,
    /// 越界分类 workspace 的符号数
    pub out_of_bound_symbols: u64,
    /// 越界收录率 = out_of_bound_symbols / total_symbols
    pub out_of_bound_symbol_rate: f64,
}

/// 测量报告
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceDistributionReport {
    /// 分布表：registry 行在前，main_db 行在后
    pub rows: Vec<WorkspaceDistributionRow>,
    /// 三项指标
    pub metrics: DistributionMetrics,
}

// ============================================
// 路径规范化（design §6.1）
// ============================================

/// 词法规范化 root；相对路径返回 `None`（§6.1 的 `E_PATH_NOT_ABSOLUTE`）
///
/// 依次执行：去 verbatim 前缀 → `\` 换 `/` → 折叠重复斜杠 → Windows 小写 →
/// 去尾斜杠（保留根）。不做 NFC（见模块级已知缺口）。
pub fn normalize_root(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || !Path::new(trimmed).is_absolute() {
        return None;
    }
    let mut s = trimmed.to_string();
    // R3：去掉 Windows verbatim 前缀（`\\?\C:\a` → `C:\a`，`\\?\UNC\s\share` → `//s/share`）
    if let Some(rest) = trimmed.strip_prefix(r"\\?\UNC\") {
        s = format!("//{rest}");
    } else if let Some(rest) = trimmed.strip_prefix(r"\\?\") {
        s = rest.to_string();
    }
    // R4：统一分隔符 + 折叠重复斜杠
    s = collapse_slashes(&s.replace('\\', "/"));
    // R5：Windows 路径大小写不敏感
    if cfg!(windows) {
        s = s.to_lowercase();
    }
    // R6：去尾斜杠，但保留根（`c:/`、`/`）
    while s.len() > 1 && s.ends_with('/') && !(s.len() == 3 && s.as_bytes()[1] == b':') {
        s.pop();
    }
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

/// 折叠重复斜杠；保留 UNC 前缀的 `//`
fn collapse_slashes(s: &str) -> String {
    let unc = s.starts_with("//");
    let mut out = String::with_capacity(s.len());
    let mut prev_slash = false;
    for (idx, ch) in s.char_indices() {
        if ch == '/' {
            if prev_slash {
                // UNC：开头两个斜杠必须保留
                if unc && idx == 1 {
                    out.push('/');
                }
                continue;
            }
            prev_slash = true;
            out.push('/');
        } else {
            prev_slash = false;
            out.push(ch);
        }
    }
    out
}

/// 规范化 root：优先 realpath，目录不存在时退化为词法规范化
///
/// `canonicalize_root(结果) == 结果`（幂等）。相对路径返回 `None`——注意不能先交给
/// `std::fs::canonicalize`，否则 `.` 会被解析成当前工作目录，把 M-07 里 id 908 那种
/// 相对 root 的历史脏数据静默「修好」，诊断就看不到缺陷了。
pub fn canonicalize_root(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || !Path::new(trimmed).is_absolute() {
        return None;
    }
    if let Ok(real) = std::fs::canonicalize(trimmed) {
        if let Some(normalized) = normalize_root(&real.to_string_lossy()) {
            return Some(normalized);
        }
    }
    normalize_root(trimmed)
}

/// `child` 是否为 `parent` 的严格后代（两侧都已规范化）
pub fn is_under(child: &str, parent: &str) -> bool {
    if child == parent {
        return false;
    }
    let p = parent.trim_end_matches('/');
    if p.is_empty() {
        return child.starts_with('/');
    }
    child.len() > p.len()
        && child.starts_with(p)
        && child.as_bytes().get(p.len()) == Some(&b'/')
}

// ============================================
// git 探测与分类
// ============================================

/// `git rev-parse` 探测结果（design §6.2 的 GitProbe 子集）
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoProbe {
    /// 仓库顶层目录（`--show-toplevel`）
    pub toplevel: Option<String>,
    /// 公共 git 目录（`--git-common-dir`）
    pub common_dir: Option<String>,
}

/// 探测 git 顶层目录与公共目录；目录不存在或非 git 目录返回全 `None`
pub fn probe_repo(canonical_root: &str) -> RepoProbe {
    let dir = Path::new(canonical_root);
    if !dir.is_dir() {
        return RepoProbe::default();
    }
    let output = match crate::daemon::subprocess::git()
        .arg("-C")
        .arg(dir)
        .arg("rev-parse")
        .arg("--show-toplevel")
        .arg("--git-common-dir")
        .output()
    {
        Ok(out) if out.status.success() => out,
        _ => return RepoProbe::default(),
    };
    let text = String::from_utf8_lossy(&output.stdout);
    let mut lines = text.lines();
    let toplevel = lines.next().and_then(|line| canonical_join(dir, line));
    let common_dir = lines.next().and_then(|line| canonical_join(dir, line));
    RepoProbe {
        toplevel,
        common_dir,
    }
}

/// 把 git 输出的相对路径按 root 拼成绝对路径再规范化
fn canonical_join(base: &Path, raw: &str) -> Option<String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    let path = Path::new(raw);
    let joined: PathBuf = if path.is_absolute() {
        path.to_path_buf()
    } else {
        base.join(path)
    };
    canonicalize_root(&joined.to_string_lossy())
}

/// 分类上下文（已规范化字符串）
///
/// 默认值为空集合，便于单测注入确定的环境；生产路径用
/// [`CategoryContext::from_environment`] 从进程环境推导。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CategoryContext {
    /// callwarden 自身仓库 root（`self_repo` 判定）
    pub self_repo_root: Option<String>,
    /// 其它已登记 root（`nested_in_registered` 判定）
    pub registered_roots: Vec<String>,
    /// 系统临时目录集合（`temp_dir` 判定）
    pub temp_dirs: Vec<String>,
    /// 已安装程序目录集合（`foreign_install` 判定）
    pub program_dirs: Vec<String>,
}

impl CategoryContext {
    /// 从进程环境推导临时目录与程序目录，并写入已规范化的 root 集合
    pub fn from_environment(self_repo_root: Option<&Path>, registered_roots: &[String]) -> Self {
        Self {
            self_repo_root: self_repo_root.and_then(|p| canonicalize_root(&p.to_string_lossy())),
            registered_roots: registered_roots.to_vec(),
            temp_dirs: system_temp_dirs(),
            program_dirs: system_program_dirs(),
        }
    }
}

/// 系统临时目录集合
fn system_temp_dirs() -> Vec<String> {
    let mut dirs = Vec::new();
    let mut push = |p: &Path| {
        if let Some(canonical) = canonicalize_root(&p.to_string_lossy()) {
            dirs.push(canonical);
        }
    };
    push(&std::env::temp_dir());
    if let Ok(tmpdir) = std::env::var("TMPDIR") {
        if !tmpdir.trim().is_empty() {
            push(Path::new(tmpdir.trim()));
        }
    }
    if cfg!(not(windows)) {
        push(Path::new("/tmp"));
    }
    dirs
}

/// 已安装程序目录集合（Windows 专用环境变量，其它平台为空）
fn system_program_dirs() -> Vec<String> {
    let mut dirs = Vec::new();
    for key in ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"] {
        if let Ok(value) = std::env::var(key) {
            if !value.trim().is_empty() {
                if let Some(canonical) = canonicalize_root(value.trim()) {
                    dirs.push(canonical);
                }
            }
        }
    }
    if let Ok(local_appdata) = std::env::var("LOCALAPPDATA") {
        if !local_appdata.trim().is_empty() {
            let programs = Path::new(local_appdata.trim()).join("Programs");
            if let Some(canonical) = canonicalize_root(&programs.to_string_lossy()) {
                dirs.push(canonical);
            }
        }
    }
    dirs
}

/// 按 design §3.3 的枚举为规范化 root 分类
///
/// 判定顺序（前面的优先）：`self_repo` → `foreign_install` → `temp_dir` →
/// `test_ws` → `testcode` → `worktree` → `nested_in_registered` → `other`。
/// 顺序依据 M-07 的分类口径：Temp 残留即使名字像 `*_ws` 也先归 `temp_dir`。
pub fn classify_root(
    canonical: &str,
    probe: &RepoProbe,
    ctx: &CategoryContext,
) -> WorkspaceCategory {
    if let Some(self_root) = &ctx.self_repo_root {
        if canonical == self_root {
            return WorkspaceCategory::SelfRepo;
        }
    }
    if ctx.program_dirs.iter().any(|dir| is_under(canonical, dir)) {
        return WorkspaceCategory::ForeignInstall;
    }
    if ctx.temp_dirs.iter().any(|dir| is_under(canonical, dir)) {
        return WorkspaceCategory::TempDir;
    }
    let base = canonical.rsplit('/').next().unwrap_or(canonical);
    if base.len() > 3 && base.ends_with("_ws") {
        return WorkspaceCategory::TestWs;
    }
    if canonical.split('/').any(|seg| seg == "testcode") {
        return WorkspaceCategory::Testcode;
    }
    if is_git_worktree(canonical, probe) {
        return WorkspaceCategory::Worktree;
    }
    let nested = ctx
        .registered_roots
        .iter()
        .any(|root| is_under(canonical, root))
        || matches!(
            ctx.self_repo_root.as_deref(),
            Some(root) if is_under(canonical, root)
        );
    if nested {
        return WorkspaceCategory::NestedInRegistered;
    }
    WorkspaceCategory::Other
}

/// git worktree 判定：顶层目录就是 root，但公共目录不是 `<root>/.git`
fn is_git_worktree(canonical: &str, probe: &RepoProbe) -> bool {
    match (&probe.toplevel, &probe.common_dir) {
        (Some(toplevel), Some(common)) => {
            toplevel == canonical && common.as_str() != format!("{canonical}/.git")
        }
        _ => false,
    }
}

// ============================================
// 测量
// ============================================

/// 治理表中引用 workspace 的候选表清单（design §5 中带 `workspace_id` 的治理表）
///
/// 逐表做存在性 + 列存在性检查后统计，缺表/缺列跳过——分布测量要能在历史库上跑，
/// 不能因为某个治理表尚未落地就整表失败。
pub const GOVERNANCE_WORKSPACE_TABLES: &[&str] = &[
    "task_workspace_bindings",
    "workspace_authority_captures",
    "task_operation_ledger",
    "task_assignments",
    "task_leases",
    "task_lease_events",
    "task_verdict_events",
    "task_evidence_events",
    "task_gate_decisions",
    "task_contract_revisions",
    "task_role_view_events",
    "task_dependencies",
    "artifact_identities",
    "interface_identities",
    "interface_provider_selections",
    "dependency_edges",
    "action_identities",
    "attestation_records",
    "attestation_revocation_records",
    "task_symbol_changes",
    "task_quality_findings",
    "task_supersede_relations",
    "task_supersede_events",
    "role_contract_lineages",
    "task_step_role_contract_bindings",
    "task_loop_capability_promotion_events",
];

/// 测量选项
#[derive(Debug, Clone)]
pub struct DistributionOptions {
    /// callwarden 自身仓库 root（`self_repo` 判定）
    pub self_repo_root: Option<PathBuf>,
    /// 显式分类上下文；给出时优先于 `self_repo_root` + 环境推导
    pub category_context: Option<CategoryContext>,
    /// 是否调用 git 探测 `repo_common_dir`（单测关掉可避免子进程）
    pub probe_git: bool,
    /// 统计预算（design §3.2：30 秒）
    pub budget: Duration,
}

impl Default for DistributionOptions {
    fn default() -> Self {
        Self {
            self_repo_root: None,
            category_context: None,
            probe_git: true,
            budget: STATS_QUERY_BUDGET,
        }
    }
}

/// 主库单个 workspace 的图谱计数
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct MainWorkspaceStats {
    files: u64,
    symbols: u64,
    calls: u64,
    distinct_content_hashes: u64,
    shared_content_with_other_ws: u64,
    abs_path_rel_rows: u64,
    governance_refs: u64,
}

/// 打开主库与（可选）注册表并测量
pub fn collect(
    main_db_path: &Path,
    registry_path: Option<&Path>,
    opts: &DistributionOptions,
) -> Result<WorkspaceDistributionReport, WorkspaceDistributionError> {
    let main = open_readonly(main_db_path)?;
    let registry = match registry_path {
        Some(path) => Some(open_readonly(path)?),
        None => None,
    };
    collect_from(&main, registry.as_ref(), opts)
}

/// 在已打开的只读连接上测量（主库必选，注册表可选）
pub fn collect_from(
    main_db: &Connection,
    registry: Option<&Connection>,
    opts: &DistributionOptions,
) -> Result<WorkspaceDistributionReport, WorkspaceDistributionError> {
    let start = Instant::now();
    let budget = opts.budget;

    // 1. 主库 workspace 行
    check_budget(start, budget, "workspaces")?;
    let main_workspaces = {
        let mut stmt = main_db.prepare("SELECT id, root_path FROM workspaces ORDER BY id")?;
        let rows = stmt
            .query_map([], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?)))?
            .collect::<Result<Vec<_>, _>>()?;
        rows
    };

    // 2. 图谱计数：每项一条 GROUP BY 语句
    check_budget(start, budget, "file_instances")?;
    let files = per_workspace_counts(
        main_db,
        "SELECT workspace_id, COUNT(*) FROM file_instances GROUP BY workspace_id",
    )?;
    check_budget(start, budget, "distinct_content_hash")?;
    let distinct_hashes = per_workspace_counts(
        main_db,
        "SELECT workspace_id, COUNT(DISTINCT current_content_hash) FROM file_instances \
         WHERE current_content_hash <> '' GROUP BY workspace_id",
    )?;
    check_budget(start, budget, "abs_path_rel_rows")?;
    let abs_path_rows = per_workspace_counts(
        main_db,
        "SELECT workspace_id, COUNT(*) FROM file_instances \
         WHERE rel_path GLOB '/**' OR rel_path GLOB '[A-Za-z]:*' OR rel_path GLOB '\\*' \
         GROUP BY workspace_id",
    )?;
    check_budget(start, budget, "shared_content")?;
    let shared_hashes = per_workspace_counts(
        main_db,
        "SELECT a.workspace_id, COUNT(*) FROM ( \
             SELECT DISTINCT workspace_id, current_content_hash FROM file_instances \
             WHERE current_content_hash <> '' \
         ) a JOIN ( \
             SELECT current_content_hash FROM file_instances \
             WHERE current_content_hash <> '' \
             GROUP BY current_content_hash HAVING COUNT(DISTINCT workspace_id) > 1 \
         ) b ON b.current_content_hash = a.current_content_hash \
         GROUP BY a.workspace_id",
    )?;
    check_budget(start, budget, "symbols")?;
    let symbols = per_workspace_counts(
        main_db,
        "SELECT fi.workspace_id, COUNT(*) FROM symbols s \
         JOIN file_instances fi ON fi.id = s.file_instance_id GROUP BY fi.workspace_id",
    )?;
    check_budget(start, budget, "calls")?;
    let calls = per_workspace_counts(
        main_db,
        "SELECT fi.workspace_id, COUNT(*) FROM calls c \
         JOIN symbols s ON s.id = c.caller_id \
         JOIN file_instances fi ON fi.id = s.file_instance_id GROUP BY fi.workspace_id",
    )?;
    check_budget(start, budget, "governance_refs")?;
    let governance = governance_ref_counts(main_db)?;

    // 3. 组装主库统计并建立 canonical root 索引
    let mut stats_by_ws: HashMap<i64, MainWorkspaceStats> = HashMap::new();
    let mut index: HashMap<String, MainWorkspaceStats> = HashMap::new();
    let mut canonical_by_id: HashMap<i64, String> = HashMap::new();
    let mut registered_roots: Vec<String> = Vec::new();
    for (id, root_path) in &main_workspaces {
        let stats = MainWorkspaceStats {
            files: count_of(&files, *id),
            symbols: count_of(&symbols, *id),
            calls: count_of(&calls, *id),
            distinct_content_hashes: count_of(&distinct_hashes, *id),
            shared_content_with_other_ws: count_of(&shared_hashes, *id),
            abs_path_rel_rows: count_of(&abs_path_rows, *id),
            governance_refs: count_of(&governance, *id),
        };
        // 非绝对 root（M-07 中 id 908 的 `.`）原样保留，正是要暴露的缺陷
        let canonical = canonicalize_root(root_path).unwrap_or_else(|| root_path.clone());
        canonical_by_id.insert(*id, canonical.clone());
        registered_roots.push(canonical.clone());
        // 同一 canonical root 多行时保留文件数最多的一行，避免后写覆盖真实数据
        match index.get(&canonical) {
            Some(existing) if existing.files >= stats.files => {}
            _ => {
                index.insert(canonical, stats.clone());
            }
        }
        stats_by_ws.insert(*id, stats);
    }

    let ctx = match &opts.category_context {
        Some(context) => context.clone(),
        None => CategoryContext::from_environment(opts.self_repo_root.as_deref(), &registered_roots),
    };

    let mut rows: Vec<WorkspaceDistributionRow> = Vec::new();

    // 4. 主库行
    for (id, root_path) in &main_workspaces {
        let canonical = canonical_by_id
            .get(id)
            .cloned()
            .unwrap_or_else(|| root_path.clone());
        let probe = if opts.probe_git {
            probe_repo(&canonical)
        } else {
            RepoProbe::default()
        };
        let stats = stats_by_ws.get(id).cloned().unwrap_or_default();
        rows.push(WorkspaceDistributionRow {
            source: WorkspaceSource::MainDb,
            workspace_key: id.to_string(),
            raw_root: root_path.clone(),
            category: classify_root(&canonical, &probe, &ctx),
            repo_common_dir: probe.common_dir.clone(),
            canonical_root: canonical,
            files: stats.files,
            symbols: stats.symbols,
            calls: stats.calls,
            distinct_content_hashes: stats.distinct_content_hashes,
            shared_content_with_other_ws: stats.shared_content_with_other_ws,
            abs_path_rel_rows: stats.abs_path_rel_rows,
            governance_refs: stats.governance_refs,
        });
    }

    // 5. 注册表行（插到主库行之前，保持「registry 在前」的输出顺序）
    let mut registry_rows: Vec<WorkspaceDistributionRow> = Vec::new();
    if let Some(registry) = registry {
        check_budget(start, budget, "daemon_workspaces")?;
        let entries = {
            let mut stmt = registry.prepare(
                "SELECT workspace_instance_id, client_view_root, host_real_root \
                 FROM daemon_workspaces ORDER BY workspace_id",
            )?;
            let rows = stmt
                .query_map([], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                    ))
                })?
                .collect::<Result<Vec<_>, _>>()?;
            rows
        };
        for (instance_id, client_view_root, host_real_root) in entries {
            let raw_root = if host_real_root.trim().is_empty() {
                client_view_root
            } else {
                host_real_root
            };
            let canonical = canonicalize_root(&raw_root).unwrap_or_else(|| raw_root.clone());
            let probe = if opts.probe_git {
                probe_repo(&canonical)
            } else {
                RepoProbe::default()
            };
            // 注册表行按 canonical root attribution 主库图谱计数；匹配不到即全 0
            let stats = index.get(&canonical).cloned().unwrap_or_default();
            registry_rows.push(WorkspaceDistributionRow {
                source: WorkspaceSource::Registry,
                workspace_key: instance_id,
                raw_root,
                category: classify_root(&canonical, &probe, &ctx),
                repo_common_dir: probe.common_dir.clone(),
                canonical_root: canonical,
                files: stats.files,
                symbols: stats.symbols,
                calls: stats.calls,
                distinct_content_hashes: stats.distinct_content_hashes,
                shared_content_with_other_ws: stats.shared_content_with_other_ws,
                abs_path_rel_rows: stats.abs_path_rel_rows,
                governance_refs: stats.governance_refs,
            });
        }
    }
    registry_rows.extend(rows);

    // 6. 三项指标
    check_budget(start, budget, "metrics")?;
    let (file_instances_rows, distinct_content_hashes): (i64, i64) = main_db.query_row(
        "SELECT COUNT(*), COUNT(DISTINCT current_content_hash) FROM file_instances",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let metrics = compute_metrics(
        &registry_rows,
        file_instances_rows.max(0) as u64,
        distinct_content_hashes.max(0) as u64,
    );
    check_budget(start, budget, "metrics")?;

    Ok(WorkspaceDistributionReport {
        rows: registry_rows,
        metrics,
    })
}

/// 由分布行与全局 file_instances 计数计算三项指标
pub fn compute_metrics(
    rows: &[WorkspaceDistributionRow],
    file_instances_rows: u64,
    distinct_content_hashes: u64,
) -> DistributionMetrics {
    let registry: Vec<&WorkspaceDistributionRow> = rows
        .iter()
        .filter(|row| row.source == WorkspaceSource::Registry)
        .collect();
    let registry_rows = registry.len() as u64;
    let distinct_roots = registry
        .iter()
        .map(|row| row.canonical_root.as_str())
        .collect::<BTreeSet<_>>()
        .len() as u64;

    let total_symbols: u64 = rows
        .iter()
        .filter(|row| row.source == WorkspaceSource::MainDb)
        .map(|row| row.symbols)
        .sum();
    let out_of_bound_symbols: u64 = rows
        .iter()
        .filter(|row| row.source == WorkspaceSource::MainDb && row.category.is_out_of_bound())
        .map(|row| row.symbols)
        .sum();

    DistributionMetrics {
        registry_rows,
        distinct_canonical_roots: distinct_roots,
        path_alias_rate: ratio(registry_rows.saturating_sub(distinct_roots), registry_rows),
        file_instances_rows,
        distinct_content_hashes,
        content_duplication_rate: ratio(
            file_instances_rows.saturating_sub(distinct_content_hashes),
            file_instances_rows,
        ),
        total_symbols,
        out_of_bound_symbols,
        out_of_bound_symbol_rate: ratio(out_of_bound_symbols, total_symbols),
    }
}

/// `numerator / denominator`，分母为 0 时返回 0.0
fn ratio(numerator: u64, denominator: u64) -> f64 {
    if denominator == 0 {
        0.0
    } else {
        numerator as f64 / denominator as f64
    }
}

/// 预算检查
fn check_budget(
    start: Instant,
    budget: Duration,
    op: &str,
) -> Result<(), WorkspaceDistributionError> {
    if start.elapsed() > budget {
        return Err(WorkspaceDistributionError::BudgetExceeded {
            op: op.to_string(),
            budget,
        });
    }
    Ok(())
}

/// 执行一条 `(workspace_id, COUNT(*))` 形态的语句
fn per_workspace_counts(
    conn: &Connection,
    sql: &str,
) -> Result<HashMap<i64, u64>, WorkspaceDistributionError> {
    let mut stmt = conn.prepare(sql)?;
    let iter = stmt.query_map([], |row| {
        Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?))
    })?;
    let mut out = HashMap::new();
    for item in iter {
        let (workspace_id, count) = item?;
        out.insert(workspace_id, count.max(0) as u64);
    }
    Ok(out)
}

/// 取某 workspace 的计数，缺失为 0
fn count_of(map: &HashMap<i64, u64>, workspace_id: i64) -> u64 {
    map.get(&workspace_id).copied().unwrap_or(0)
}

/// 逐表统计治理引用行数
fn governance_ref_counts(
    conn: &Connection,
) -> Result<HashMap<i64, u64>, WorkspaceDistributionError> {
    let mut out: HashMap<i64, u64> = HashMap::new();
    for table in GOVERNANCE_WORKSPACE_TABLES {
        if !table_has_workspace_column(conn, table)? {
            continue;
        }
        // 表名来自常量清单，不存在注入面
        let sql = format!(
            "SELECT workspace_id, COUNT(*) FROM \"{table}\" \
             WHERE workspace_id IS NOT NULL GROUP BY workspace_id"
        );
        let mut stmt = conn.prepare(&sql)?;
        let iter = stmt.query_map([], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?))
        })?;
        for item in iter {
            let (workspace_id, count) = item?;
            *out.entry(workspace_id).or_insert(0) += count.max(0) as u64;
        }
    }
    Ok(out)
}

/// 表存在且含 `workspace_id` 列
fn table_has_workspace_column(
    conn: &Connection,
    table: &str,
) -> Result<bool, WorkspaceDistributionError> {
    let exists: i64 = conn.query_row(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
        [table],
        |row| row.get(0),
    )?;
    if exists == 0 {
        return Ok(false);
    }
    let columns: i64 = conn.query_row(
        "SELECT COUNT(*) FROM pragma_table_info(?1) WHERE name = 'workspace_id'",
        [table],
        |row| row.get(0),
    )?;
    Ok(columns > 0)
}

// ============================================
// 单元测试
// ============================================

#[cfg(test)]
mod tests {
    use super::*;

    /// 平台无关的绝对路径构造器（单测注入用，不要求目录真实存在）
    fn abs(suffix: &str) -> String {
        if cfg!(windows) {
            format!("c:/{suffix}")
        } else {
            format!("/{suffix}")
        }
    }

    /// 建主库：2 个 workspace（外加 1 个相对 root 的历史脏数据）
    fn build_main_db(dir: &Path) -> PathBuf {
        let path = dir.join("main.db");
        let conn = Connection::open(&path).expect("创建主库");
        let ws1 = abs("testcode/alpha");
        let ws2 = abs("proj/beta");
        conn.execute_batch(&format!(
            "CREATE TABLE workspaces (id INTEGER PRIMARY KEY, name TEXT, root_path TEXT);
             CREATE TABLE file_instances (
                 id INTEGER PRIMARY KEY,
                 workspace_id INTEGER,
                 rel_path TEXT,
                 current_content_hash TEXT
             );
             CREATE TABLE symbols (id INTEGER PRIMARY KEY, file_instance_id INTEGER);
             CREATE TABLE calls (id INTEGER PRIMARY KEY, caller_id INTEGER);
             CREATE TABLE task_workspace_bindings (task_id TEXT, workspace_id INTEGER);

             INSERT INTO workspaces (id, name, root_path) VALUES
                 (1, 'alpha', '{ws1}'),
                 (2, 'beta', '{ws2}'),
                 (3, 'legacy', '.');

             INSERT INTO file_instances (id, workspace_id, rel_path, current_content_hash) VALUES
                 (1, 1, 'a.rs', 'h1'),
                 (2, 1, 'b.rs', 'h2'),
                 (3, 1, 'c.rs', 'h1'),
                 (4, 1, '/abs/x.rs', 'h2'),
                 (5, 2, 'a.rs', 'h1'),
                 (6, 2, 'b.rs', 'h3');

             INSERT INTO symbols (id, file_instance_id) VALUES (1, 1), (2, 2), (3, 3), (4, 5);
             INSERT INTO calls (id, caller_id) VALUES (1, 1);

             INSERT INTO task_workspace_bindings (task_id, workspace_id) VALUES
                 ('t1', 1), ('t2', 1), ('t3', 2);"
        ))
        .expect("写入主库测试数据");
        path
    }

    /// 建注册表：3 行，其中两行指向同一 root（路径别名）
    fn build_registry(dir: &Path) -> PathBuf {
        let path = dir.join("registry.db");
        let conn = Connection::open(&path).expect("创建注册表");
        let ws1 = abs("testcode/alpha");
        let ws2 = abs("proj/beta");
        conn.execute_batch(&format!(
            "CREATE TABLE daemon_workspaces (
                 workspace_id INTEGER PRIMARY KEY AUTOINCREMENT,
                 workspace_instance_id TEXT NOT NULL UNIQUE,
                 snapshot_id TEXT,
                 owner_uid INTEGER NOT NULL,
                 git_remote_url TEXT DEFAULT '',
                 git_head_commit_sha TEXT DEFAULT '',
                 client_view_root TEXT NOT NULL,
                 host_real_root TEXT NOT NULL,
                 toolchain_fingerprint TEXT DEFAULT '',
                 registered_at REAL NOT NULL,
                 last_active_at REAL NOT NULL,
                 status TEXT DEFAULT 'active'
             );
             INSERT INTO daemon_workspaces
                 (workspace_instance_id, owner_uid, client_view_root, host_real_root,
                  registered_at, last_active_at)
             VALUES
                 ('inst-1', 0, '{ws1}', '{ws1}', 0.0, 0.0),
                 ('inst-2', 0, '{ws1}', '{ws1}', 0.0, 0.0),
                 ('inst-3', 0, '{ws2}', '{ws2}', 0.0, 0.0);"
        ))
        .expect("写入注册表测试数据");
        path
    }

    fn opts_without_git() -> DistributionOptions {
        DistributionOptions {
            probe_git: false,
            category_context: Some(CategoryContext::default()),
            ..DistributionOptions::default()
        }
    }

    /// 相对路径必须被拒绝
    #[test]
    fn normalize_root_rejects_relative() {
        assert_eq!(normalize_root("relative/path"), None);
        assert_eq!(normalize_root("."), None);
        assert_eq!(normalize_root("   "), None);
    }

    /// 分隔符、重复斜杠、大小写与尾斜杠规范化
    #[test]
    fn normalize_root_collapses_and_normalizes() {
        #[cfg(windows)]
        {
            assert_eq!(normalize_root(r"C:\Work\\Proj\").as_deref(), Some("c:/work/proj"));
            assert_eq!(normalize_root("C:/").as_deref(), Some("c:/"));
        }
        #[cfg(not(windows))]
        {
            assert_eq!(normalize_root("/work//proj/").as_deref(), Some("/work/proj"));
            assert_eq!(normalize_root("/").as_deref(), Some("/"));
        }
    }

    /// 幂等：对规范化结果再次规范化保持不变
    #[test]
    fn canonicalize_root_is_idempotent() {
        let dir = tempfile::tempdir().expect("创建临时目录");
        let once = canonicalize_root(&dir.path().to_string_lossy()).expect("临时目录应可规范化");
        let twice = canonicalize_root(&once).expect("规范化结果应可再次规范化");
        assert_eq!(once, twice);
    }

    /// 分类优先级：self_repo / foreign_install / temp_dir / nested / test_ws / testcode / other
    #[test]
    fn classify_follows_precedence() {
        let ctx = CategoryContext {
            self_repo_root: Some(abs("git_work/callwarden")),
            registered_roots: vec![abs("git_work")],
            temp_dirs: vec![abs("tmp")],
            program_dirs: vec![abs("program files")],
        };
        let none = RepoProbe::default();
        assert_eq!(
            classify_root(&abs("git_work/callwarden"), &none, &ctx),
            WorkspaceCategory::SelfRepo
        );
        assert_eq!(
            classify_root(&abs("program files/Qoder"), &none, &ctx),
            WorkspaceCategory::ForeignInstall
        );
        assert_eq!(
            classify_root(&abs("tmp/xyz"), &none, &ctx),
            WorkspaceCategory::TempDir
        );
        assert_eq!(
            classify_root(&abs("bench/p31_bench_ws"), &none, &ctx),
            WorkspaceCategory::TestWs
        );
        assert_eq!(
            classify_root(&abs("code/testcode/alpha"), &none, &ctx),
            WorkspaceCategory::Testcode
        );
        assert_eq!(
            classify_root(&abs("git_work/other"), &none, &ctx),
            WorkspaceCategory::NestedInRegistered
        );
        assert_eq!(
            classify_root(&abs("misc"), &none, &ctx),
            WorkspaceCategory::Other
        );
    }

    /// worktree 判定：顶层目录等于 root 且公共目录不是 `<root>/.git`
    #[test]
    fn classify_detects_worktree() {
        let ctx = CategoryContext::default();
        let root = abs("runs/wt1");
        let probe = RepoProbe {
            toplevel: Some(root.clone()),
            common_dir: Some(abs("repo/.git")),
        };
        assert_eq!(
            classify_root(&root, &probe, &ctx),
            WorkspaceCategory::Worktree
        );

        // 主仓：公共目录就是 <root>/.git
        let main = abs("repo");
        let main_probe = RepoProbe {
            toplevel: Some(main.clone()),
            common_dir: Some(format!("{main}/.git")),
        };
        assert_eq!(
            classify_root(&main, &main_probe, &ctx),
            WorkspaceCategory::Other
        );

        // 仓库子目录不是 worktree
        let sub = abs("repo/sub");
        assert_eq!(
            classify_root(&sub, &main_probe, &ctx),
            WorkspaceCategory::Other
        );
    }

    /// 分布表与三项指标：主库行计数、注册表 attribution、别名率/重复率/越界率
    #[test]
    fn distribution_rows_and_metrics() {
        let dir = tempfile::tempdir().expect("创建临时目录");
        let main_path = build_main_db(dir.path());
        let registry_path = build_registry(dir.path());

        let conn = Connection::open(&main_path).expect("打开主库");
        let registry = Connection::open(&registry_path).expect("打开注册表");
        let report = collect_from(&conn, Some(&registry), &opts_without_git()).expect("测量必须成功");

        // registry 行在前，main_db 行在后
        assert_eq!(report.rows[0].source, WorkspaceSource::Registry);
        assert_eq!(report.rows[3].source, WorkspaceSource::MainDb);

        // 注册表行通过 canonical root 拿到主库计数
        let inst1 = &report.rows[0];
        assert_eq!(inst1.workspace_key, "inst-1");
        assert_eq!(inst1.files, 4);
        assert_eq!(inst1.symbols, 3);
        assert_eq!(inst1.calls, 1);
        assert_eq!(inst1.shared_content_with_other_ws, 1);
        assert_eq!(inst1.abs_path_rel_rows, 1);
        assert_eq!(inst1.governance_refs, 2);
        assert_eq!(inst1.category, WorkspaceCategory::Testcode);

        // 主库 ws1：4 文件 / 3 符号 / 1 调用 / 2 个不同哈希
        let ws1 = &report.rows[3];
        assert_eq!(ws1.source, WorkspaceSource::MainDb);
        assert_eq!(ws1.workspace_key, "1");
        assert_eq!(ws1.canonical_root, abs("testcode/alpha"));
        assert_eq!(ws1.files, 4);
        assert_eq!(ws1.distinct_content_hashes, 2);
        assert_eq!(ws1.repo_common_dir, None, "关闭 git 探测时不得有公共目录");

        // 主库 ws2：2 文件 / 1 符号 / 2 个不同哈希
        let ws2 = &report.rows[4];
        assert_eq!(ws2.workspace_key, "2");
        assert_eq!(ws2.files, 2);
        assert_eq!(ws2.distinct_content_hashes, 2);
        assert_eq!(ws2.category, WorkspaceCategory::Other);

        // 主库 ws3：相对 root 原样保留（M-07 的 id 908 形态）
        let ws3 = &report.rows[5];
        assert_eq!(ws3.raw_root, ".");
        assert_eq!(ws3.canonical_root, ".");
        assert_eq!(ws3.category, WorkspaceCategory::Other);

        // 三项指标
        let metrics = &report.metrics;
        assert_eq!(metrics.registry_rows, 3);
        assert_eq!(metrics.distinct_canonical_roots, 2);
        assert!((metrics.path_alias_rate - (1.0 - 2.0 / 3.0)).abs() < 1e-9);
        assert_eq!(metrics.file_instances_rows, 6);
        assert_eq!(metrics.distinct_content_hashes, 3);
        assert!((metrics.content_duplication_rate - 0.5).abs() < 1e-9);
        assert_eq!(metrics.total_symbols, 4);
        assert_eq!(metrics.out_of_bound_symbols, 3);
        assert!((metrics.out_of_bound_symbol_rate - 0.75).abs() < 1e-9);
    }

    /// 无注册表时：注册表指标全 0，主库行仍完整
    #[test]
    fn without_registry_metrics_are_zero() {
        let dir = tempfile::tempdir().expect("创建临时目录");
        let main_path = build_main_db(dir.path());
        let conn = Connection::open(&main_path).expect("打开主库");
        let report = collect_from(&conn, None, &opts_without_git()).expect("测量必须成功");

        assert_eq!(report.metrics.registry_rows, 0);
        assert_eq!(report.metrics.path_alias_rate, 0.0);
        assert_eq!(report.rows.len(), 3);
        assert!(report
            .rows
            .iter()
            .all(|row| row.source == WorkspaceSource::MainDb));
    }

    /// 零预算：立即返回 BudgetExceeded
    #[test]
    fn zero_budget_reports_exceeded() {
        let dir = tempfile::tempdir().expect("创建临时目录");
        let main_path = build_main_db(dir.path());
        let conn = Connection::open(&main_path).expect("打开主库");
        let opts = DistributionOptions {
            budget: Duration::ZERO,
            probe_git: false,
            ..DistributionOptions::default()
        };
        match collect_from(&conn, None, &opts) {
            Err(WorkspaceDistributionError::BudgetExceeded { op, .. }) => {
                assert!(!op.is_empty(), "超时必须给出操作名");
            }
            other => panic!("期望 BudgetExceeded，实际 {other:?}"),
        }
    }

    /// 越界集合定义与序列化取值
    #[test]
    fn out_of_bound_set_matches_design() {
        for category in [
            WorkspaceCategory::Testcode,
            WorkspaceCategory::TempDir,
            WorkspaceCategory::TestWs,
            WorkspaceCategory::ForeignInstall,
        ] {
            assert!(category.is_out_of_bound(), "{} 应属越界", category.as_str());
        }
        for category in [
            WorkspaceCategory::SelfRepo,
            WorkspaceCategory::NestedInRegistered,
            WorkspaceCategory::Worktree,
            WorkspaceCategory::Other,
        ] {
            assert!(!category.is_out_of_bound(), "{} 不应属越界", category.as_str());
        }
        assert_eq!(WorkspaceCategory::TempDir.as_str(), "temp_dir");
        assert_eq!(WorkspaceCategory::NestedInRegistered.as_str(), "nested_in_registered");
    }
}
