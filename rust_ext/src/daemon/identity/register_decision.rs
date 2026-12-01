//! workspace 登记判定（design §5.4 / §6.4，Req 10.1, 10.3, 10.5, 10.6, 10.8, 11.3）。
//!
//! 本模块是**纯判定**：只读文件系统（git 探测 + 目录规则），不打开数据库、不写任何表。
//! 真正的 upsert 由 `daemon::workspace` 的登记入口在事务内完成（任务 4.4）。
//!
//! # 判定顺序（design §5.4）
//!
//! 1. 不合格根拒绝：系统临时目录 / 已安装程序目录 / daemon 数据根及其祖先目录 →
//!    `E_ROOT_NOT_ELIGIBLE`（除非显式 `allow_external`）；
//! 2. `identify_repo`：git 以 common dir、非 git 以自身路径为身份；
//! 3. 容器拒绝：`plain` 根内部已登记同 owner 的 repo → `E_WORKSPACE_CONTAINS_REPOS`
//!    （返回被包含的 repo 列表；表不变）；
//! 4. 视图种类：root 等于工作树顶层 → `checkout`；在内部 → `scoped_view`
//!    （`scope_prefix = relative(root, toplevel)`）；非 git → `plain`。
//!
//! # owner 隔离
//!
//! 容器校验与 repo 唯一性都按 `owner_key` 分组（Req 10.8）：不同 OS 用户的同名路径
//! 互不影响，各自的 repo_id / owner_key 不相等。

use super::git_probe::{identify_repo, RepoIdentity, RepoKind};
use super::path_canon::{canonicalize_rel_path, PathError};

/// 非 git 根内部包含已登记 repo，拒绝登记（表不变）。
pub const E_WORKSPACE_CONTAINS_REPOS: &str = "E_WORKSPACE_CONTAINS_REPOS";
/// 根位于临时目录 / 程序目录 / 数据根（或其祖先），拒绝登记。
pub const E_ROOT_NOT_ELIGIBLE: &str = "E_ROOT_NOT_ELIGIBLE";

/// 视图种类（design §5.1 `workspaces.kind`，tombstone 只由迁移产生）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewKind {
    /// 工作树顶层（git repo 的主仓 / worktree，或 plain repo 的根）
    Checkout,
    /// 工作树内部子目录，共享父 repo
    ScopedView,
    /// 非 git 目录
    Plain,
}

impl ViewKind {
    /// 与 governance.db `workspaces.kind` 列一致的字符串表示。
    pub fn as_str(self) -> &'static str {
        match self {
            ViewKind::Checkout => "checkout",
            ViewKind::ScopedView => "scoped_view",
            ViewKind::Plain => "plain",
        }
    }
}

/// 已登记 repo 的最小投影（查询结果，供容器判定使用）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegisteredRepo {
    /// governance.db `repos.repo_id`
    pub repo_id: i64,
    /// OS 用户隔离键
    pub owner_key: String,
    /// `canonical(realpath(git common dir))` 或 plain 根
    pub identity_key: String,
    /// 工作树顶层 canonical path
    pub toplevel: String,
    /// git / plain
    pub kind: RepoKind,
}

/// 根资格策略（可注入，便于测试固定目录集合）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EligibilityPolicy {
    /// 系统临时目录（canonical）
    pub temp_dirs: Vec<String>,
    /// 已安装程序目录（canonical）
    pub program_dirs: Vec<String>,
    /// daemon 数据根（canonical）
    pub data_root: String,
}

impl EligibilityPolicy {
    /// 从当前环境推导默认策略（temp / Program Files / LOCALAPPDATA\Programs + 数据根）。
    ///
    /// 目录不存在或无法规范化时跳过该条（不因为环境缺项拒绝登记）。
    pub fn from_env(data_root: &str) -> Self {
        let mut temp_dirs = vec![std::env::temp_dir()];
        if cfg!(unix) {
            temp_dirs.push(std::path::PathBuf::from("/tmp"));
            temp_dirs.push(std::path::PathBuf::from("/var/tmp"));
        }
        let mut program_dirs: Vec<std::path::PathBuf> = Vec::new();
        if cfg!(windows) {
            for key in ["ProgramFiles", "ProgramFiles(x86)"] {
                if let Ok(value) = std::env::var(key) {
                    program_dirs.push(std::path::PathBuf::from(value));
                }
            }
            if let Ok(local) = std::env::var("LOCALAPPDATA") {
                program_dirs.push(std::path::PathBuf::from(local).join("Programs"));
            }
        } else {
            // Unix 首版按同一语义取系统安装目录（design §5.5 只显式列了 Windows 路径）
            program_dirs.push(std::path::PathBuf::from("/usr"));
            program_dirs.push(std::path::PathBuf::from("/opt"));
        }
        Self {
            temp_dirs: canonical_dirs(temp_dirs),
            program_dirs: canonical_dirs(program_dirs),
            data_root: data_root.to_string(),
        }
    }

    /// 该根是否可登记（design §6.4 `root_eligible`）。
    ///
    /// 拒绝：位于临时目录、程序目录、数据根内部（**含与它们相同**），或**包含**数据根
    /// （扫描它会吞掉 daemon 自身数据）。
    pub fn root_eligible(&self, canonical_root: &str) -> bool {
        let blocked_ancestor = self
            .temp_dirs
            .iter()
            .chain(self.program_dirs.iter())
            .chain(std::iter::once(&self.data_root))
            .any(|dir| is_same_or_under(dir, canonical_root));
        if blocked_ancestor {
            return false;
        }
        // 数据根在 root 内部：等价于 root 是数据根本身或其祖先
        !is_same_or_under(canonical_root, &self.data_root)
    }
}

fn canonical_dirs(dirs: Vec<std::path::PathBuf>) -> Vec<String> {
    let mut out = Vec::new();
    for dir in dirs {
        if let Ok(canonical) = super::path_canon::canonicalize_root(&dir.to_string_lossy()) {
            out.push(canonical);
        }
    }
    out
}

/// 登记判定结果（供任务 4.4 在事务内 upsert）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegisterDecision {
    /// repo 身份（git common dir / plain root）
    pub repo: RepoIdentity,
    /// 视图种类
    pub view_kind: ViewKind,
    /// `scoped_view` 的相对前缀；其他种类为空串
    pub scope_prefix: String,
    /// 该视图的 canonical root
    pub canonical_root: String,
}

impl RegisterDecision {
    /// active 行唯一性键 `(canonical_root, scope_prefix)`（Req 10.1 / 10.9）。
    pub fn view_key(&self) -> (&str, &str) {
        (&self.canonical_root, &self.scope_prefix)
    }
}

/// 判定一次 `workspace.register` 请求（pure，不写库）。
///
/// `canonical_root` 必须是客户端绝对化并经 [`super::path_canon::canonicalize_root`]
/// 规范化后的路径；`registered` 是**同 owner** 或全部 owner 的已登记 repo 投影
/// （本函数内部按 `owner_key` 过滤，调用方传全量亦可）。
pub fn decide_registration(
    canonical_root: &str,
    owner_key: &str,
    policy: &EligibilityPolicy,
    registered: &[RegisteredRepo],
    allow_external: bool,
) -> Result<RegisterDecision, PathError> {
    if !allow_external && !policy.root_eligible(canonical_root) {
        return Err(PathError::new(
            E_ROOT_NOT_ELIGIBLE,
            format!(
                "root {:?} 位于临时目录/程序目录/数据根内，或包含数据根；仅在 allow_external 且用户确认后可登记",
                canonical_root
            ),
        ));
    }

    let repo = identify_repo(canonical_root)?;
    let contained = contained_repos(canonical_root, owner_key, registered);
    if repo.kind == RepoKind::Plain && !contained.is_empty() {
        return Err(PathError::new(
            E_WORKSPACE_CONTAINS_REPOS,
            format!(
                "非 git 根 {:?} 内部已登记 repo：{}；请将多个 repo 组织为 project",
                canonical_root,
                contained
                    .iter()
                    .map(|r| format!("{}#{}", r.identity_key, r.repo_id))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        ));
    }

    let (view_kind, scope_prefix) = match (repo.kind, repo.toplevel.as_deref()) {
        (RepoKind::Plain, _) => (ViewKind::Plain, String::new()),
        (RepoKind::Git, Some(toplevel)) if toplevel == canonical_root => {
            (ViewKind::Checkout, String::new())
        }
        (RepoKind::Git, Some(toplevel)) => {
            let relative = relative_under(toplevel, canonical_root).ok_or_else(|| {
                PathError::new(
                    E_ROOT_NOT_ELIGIBLE,
                    format!(
                        "root {:?} 不在其工作树顶层 {:?} 之下，无法计算 scope_prefix",
                        canonical_root, toplevel
                    ),
                )
            })?;
            let prefix = canonicalize_rel_path(&relative)?;
            (ViewKind::ScopedView, prefix)
        }
        (RepoKind::Git, None) => {
            return Err(PathError::new(
                E_ROOT_NOT_ELIGIBLE,
                format!("git 根 {:?} 缺少工作树顶层，拒绝登记", canonical_root),
            ))
        }
    };

    Ok(RegisterDecision {
        repo,
        view_kind,
        scope_prefix,
        canonical_root: canonical_root.to_string(),
    })
}

/// 同 owner 且 toplevel **严格位于** `root` 内部的已登记 repo。
fn contained_repos<'a>(
    root: &str,
    owner_key: &str,
    registered: &'a [RegisteredRepo],
) -> Vec<&'a RegisteredRepo> {
    registered
        .iter()
        .filter(|repo| repo.owner_key == owner_key)
        .filter(|repo| repo.toplevel != root && is_under(root, &repo.toplevel))
        .collect()
}

/// `path` 是否严格位于 `ancestor` 之下（canonical 字符串，按 `/` 边界比较）。
pub fn is_under(ancestor: &str, path: &str) -> bool {    if ancestor.is_empty() || path.is_empty() || ancestor == path {
        return false;
    }
    if ancestor == "/" {
        return path.starts_with('/');
    }
    let prefix = format!("{}/", ancestor.trim_end_matches('/'));
    path.starts_with(&prefix)
}

/// `path` 等于 `ancestor` 或严格位于其下（目录资格判定用）。
fn is_same_or_under(ancestor: &str, path: &str) -> bool {
    ancestor == path || is_under(ancestor, path)
}

/// `path` 相对 `ancestor` 的路径片段（`path` 不在其下时为 None）。
pub fn relative_under(ancestor: &str, path: &str) -> Option<String> {
    if !is_under(ancestor, path) {
        return None;
    }
    let prefix = format!("{}/", ancestor.trim_end_matches('/'));
    Some(path[prefix.len()..].to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn worktree_root() -> String {
        let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
        let parent = manifest_dir.parent().expect("rust_ext 有父目录");
        super::super::path_canon::canonicalize_root(&parent.to_string_lossy())
            .expect("工作树根可规范化")
    }

    /// 只放行「工作树根」的严格策略，避免测试受主机 temp/程序目录影响。
    fn policy_for(data_root: &str) -> EligibilityPolicy {
        EligibilityPolicy {
            temp_dirs: vec!["/__cw_test_temp__".to_string()],
            program_dirs: vec!["/__cw_test_program__".to_string()],
            data_root: data_root.to_string(),
        }
    }

    fn plain_root() -> (tempfile::TempDir, String) {
        let dir = tempfile::tempdir().expect("tempdir");
        let canonical = super::super::path_canon::canonicalize_root(&dir.path().to_string_lossy())
            .expect("canonical");
        (dir, canonical)
    }

    #[test]
    fn git_toplevel_is_checkout() {
        let root = worktree_root();
        let decision = decide_registration(&root, "owner-a", &policy_for("/__x__"), &[], false)
            .expect("checkout 判定");
        assert_eq!(decision.repo.kind, RepoKind::Git);
        assert_eq!(decision.view_kind, ViewKind::Checkout);
        assert_eq!(decision.scope_prefix, "");
        assert_eq!(decision.view_key(), (root.as_str(), ""));
    }

    #[test]
    fn git_subdir_is_scoped_view() {
        let root = format!("{}/rust_ext/src/daemon", worktree_root());
        let decision = decide_registration(&root, "owner-a", &policy_for("/__x__"), &[], false)
            .expect("scoped_view 判定");
        assert_eq!(decision.view_kind, ViewKind::ScopedView);
        assert_eq!(decision.scope_prefix, "rust_ext/src/daemon");
        assert_eq!(
            decision.repo.identity_key,
            identify_repo(&worktree_root()).unwrap().identity_key,
            "嵌套视图共享父 repo"
        );
    }

    #[test]
    fn non_git_root_is_plain() {
        let (_guard, root) = plain_root();
        let decision = decide_registration(&root, "owner-a", &policy_for("/__x__"), &[], false)
            .expect("plain 判定");
        assert_eq!(decision.repo.kind, RepoKind::Plain);
        assert_eq!(decision.view_kind, ViewKind::Plain);
        assert_eq!(decision.scope_prefix, "");
        assert_eq!(decision.repo.identity_key, root);
    }

    #[test]
    fn plain_container_with_registered_repo_is_rejected() {
        let (_guard, root) = plain_root();
        let registered = vec![RegisteredRepo {
            repo_id: 7,
            owner_key: "owner-a".to_string(),
            identity_key: format!("{}/inner", root),
            toplevel: format!("{}/inner", root),
            kind: RepoKind::Git,
        }];
        let err = decide_registration(&root, "owner-a", &policy_for("/__x__"), &registered, false)
            .expect_err("容器必须拒绝");
        assert_eq!(err.code(), E_WORKSPACE_CONTAINS_REPOS);
        assert!(err.message().contains("7"), "错误必须列出被包含的 repo");
    }

    #[test]
    fn container_check_is_owner_scoped() {
        let (_guard, root) = plain_root();
        let registered = vec![RegisteredRepo {
            repo_id: 8,
            owner_key: "owner-b".to_string(),
            identity_key: format!("{}/inner", root),
            toplevel: format!("{}/inner", root),
            kind: RepoKind::Git,
        }];
        let decision = decide_registration(&root, "owner-a", &policy_for("/__x__"), &registered, false)
            .expect("其他 owner 的 repo 不阻断本 owner 登记");
        assert_eq!(decision.view_kind, ViewKind::Plain);
    }

    #[test]
    fn ineligible_roots_are_rejected() {
        let (_guard, root) = plain_root();
        let under_temp = EligibilityPolicy {
            temp_dirs: vec![root.clone()],
            program_dirs: vec![],
            data_root: "/__x__".to_string(),
        };
        let err = decide_registration(&root, "owner-a", &under_temp, &[], false)
            .expect_err("临时目录必须拒绝");
        assert_eq!(err.code(), E_ROOT_NOT_ELIGIBLE);

        let data_root_inside = EligibilityPolicy {
            temp_dirs: vec![],
            program_dirs: vec![],
            data_root: format!("{}/daemon", root),
        };
        let err = decide_registration(&root, "owner-a", &data_root_inside, &[], false)
            .expect_err("包含数据根的 root 必须拒绝");
        assert_eq!(err.code(), E_ROOT_NOT_ELIGIBLE);

        let root_inside_data = EligibilityPolicy {
            temp_dirs: vec![],
            program_dirs: vec![],
            data_root: root.clone(),
        };
        let err = decide_registration(&root, "owner-a", &root_inside_data, &[], false)
            .expect_err("数据根本身必须拒绝");
        assert_eq!(err.code(), E_ROOT_NOT_ELIGIBLE);
    }

    #[test]
    fn allow_external_bypasses_eligibility() {
        let (_guard, root) = plain_root();
        let under_temp = EligibilityPolicy {
            temp_dirs: vec![root.clone()],
            program_dirs: vec![],
            data_root: "/__x__".to_string(),
        };
        let decision = decide_registration(&root, "owner-a", &under_temp, &[], true)
            .expect("allow_external 放行");
        assert_eq!(decision.view_kind, ViewKind::Plain);
    }

    #[test]
    fn is_under_respects_segment_boundary() {
        assert!(is_under("/a/b", "/a/b/c"));
        assert!(!is_under("/a/b", "/a/bc"));
        assert!(!is_under("/a/b", "/a/b"), "相同路径不算严格包含");
        assert!(is_under("/", "/a"));
        assert_eq!(relative_under("/a/b", "/a/b/c/d").as_deref(), Some("c/d"));
        assert_eq!(relative_under("/a/b", "/a/b"), None);
    }

    #[test]
    fn duplicate_root_and_prefix_share_view_key() {
        let root = worktree_root();
        let decision = decide_registration(&root, "owner-a", &policy_for("/__x__"), &[], false)
            .expect("checkout 判定");
        assert_eq!(
            decision.view_key(),
            (root.as_str(), ""),
            "Req 10.1：同一 canonical_root + scope_prefix 只有一条 active 行"
        );
    }
}
