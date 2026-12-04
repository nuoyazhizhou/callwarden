//! daemon 侧只读 git 仓库探针（gix / gitoxide，纯 Rust，**零子进程**）。
//!
//! # 为什么需要它（CG-G1）
//!
//! daemon 现有 git 探测全部走 `git` 子进程（`git rev-parse` / `symbolic-ref` /
//! `config --get` 等）。子进程路径有三个成本：
//!
//! 1. Windows 上每次派生都可能新建控制台（`conhost.exe` / `OpenConsole.exe`），
//!    即使已用 `CREATE_NO_WINDOW` 止血，仍要付出进程创建与 AV/防火墙扫描成本；
//! 2. 安装包必须假设（或捆绑）一个 git 可执行文件；
//! 3. 常驻内存与峰值内存都随子进程数量线性增长。
//!
//! 本模块用 [gix]（gitoxide，纯 Rust，不依赖 libgit2 的 C 工具链）在进程内完成
//! **只读**探测，是后续「子进程 → 进程内 API」收敛（CG-G2..G5）的底座。
//!
//! # 能力边界（本卡只做四件事）
//!
//! - [`open_repo`]：向上发现并打开仓库，一次取齐形态 / toplevel / common dir / HEAD；
//! - [`toplevel`]：工作树根（bare 仓库为 `None`）；
//! - [`common_dir`]：git common dir（worktree 与主仓共享）；
//! - [`head_oid`]：HEAD 指向的对象 id（空仓库 / unborn 分支为 `None`）。
//!
//! 明确**不做**：任何写操作（fetch/clone/checkout/index 回写）、对象读写、diff、
//! 引用遍历统计、ignore/excludes 求值。这些由后续卡按需增量启用 gix feature。
//!
//! # fail-closed 约定
//!
//! 探测失败**绝不静默降级为 plain**。错误分两档稳定错误码：
//!
//! - [`E_GIT_REPO_NOT_FOUND`]：目标路径及其祖先都不是 git 仓库（普通目录 / 不存在）；
//! - [`E_GIT_REPO_CORRUPT`]：确实存在 `.git` 或 bare 布局，但无法打开或 HEAD 不可解析。
//!
//! # 路径约定
//!
//! 返回路径沿用 gix 基于调用方入参推导的结果，**不做 canonicalize**——路径规范化
//! 的唯一入口是 [`super::identity::path_canon::canonicalize_root`]，避免出现两套规范化语义。
//!
//! [gix]: https://github.com/GitoxideLabs/gitoxide

use std::path::{Path, PathBuf};

/// 目标路径及其祖先都不是 git 仓库。
pub const E_GIT_REPO_NOT_FOUND: &str = "E_GIT_REPO_NOT_FOUND";

/// 仓库存在但无法打开 / HEAD 无法解析（损坏、权限不足等）。
pub const E_GIT_REPO_CORRUPT: &str = "E_GIT_REPO_CORRUPT";

/// 只读仓库探测错误（fail-closed，只有两档稳定错误码）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GitRepoError {
    /// 不是 git 仓库（含路径不存在）。
    NotFound {
        /// 调用方传入的探测起点。
        path: PathBuf,
        /// gix 的原始诊断信息（用于日志，不参与分支判断）。
        detail: String,
    },
    /// 存在仓库布局但无法打开或解析。
    Corrupt {
        /// 调用方传入的探测起点。
        path: PathBuf,
        /// gix 的原始诊断信息（用于日志，不参与分支判断）。
        detail: String,
    },
}

impl GitRepoError {
    /// 稳定错误码，供 RPC 层映射。
    pub fn code(&self) -> &'static str {
        match self {
            GitRepoError::NotFound { .. } => E_GIT_REPO_NOT_FOUND,
            GitRepoError::Corrupt { .. } => E_GIT_REPO_CORRUPT,
        }
    }

    /// 调用方传入的探测起点。
    pub fn path(&self) -> &Path {
        match self {
            GitRepoError::NotFound { path, .. } | GitRepoError::Corrupt { path, .. } => path,
        }
    }

    /// 原始诊断信息。
    pub fn detail(&self) -> &str {
        match self {
            GitRepoError::NotFound { detail, .. } | GitRepoError::Corrupt { detail, .. } => detail,
        }
    }
}

impl std::fmt::Display for GitRepoError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}: {} ({})",
            self.code(),
            self.path().display(),
            self.detail()
        )
    }
}

impl std::error::Error for GitRepoError {}

/// 仓库形态。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RepoShape {
    /// 有工作树的普通仓库（含 worktree / 子模块工作树）。
    WorkTree,
    /// 裸仓库（`git init --bare`）。
    Bare,
}

impl RepoShape {
    /// 与 governance/identity 侧使用的字符串表示保持一致。
    pub fn as_str(self) -> &'static str {
        match self {
            RepoShape::WorkTree => "worktree",
            RepoShape::Bare => "bare",
        }
    }
}

/// 一次只读探测的完整结果（不含对象内容，只有位置与 HEAD）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitRepoInfo {
    /// 工作树 / 裸仓库。
    pub shape: RepoShape,
    /// 工作树根；裸仓库为 `None`。
    pub toplevel: Option<PathBuf>,
    /// git common dir（worktree 与主仓共享）。
    pub common_dir: PathBuf,
    /// HEAD 指向的对象 id（小写十六进制）；空仓库为 `None`。
    pub head_oid: Option<String>,
}

/// 向上发现并打开仓库，一次取齐形态 / toplevel / common dir / HEAD。
pub fn open_repo(path: &Path) -> Result<GitRepoInfo, GitRepoError> {
    let repo = open(path)?;

    let common_dir = repo.common_dir().to_path_buf();
    let (shape, toplevel) = match repo.work_dir() {
        Some(work_dir) => (RepoShape::WorkTree, Some(work_dir.to_path_buf())),
        None => (RepoShape::Bare, None),
    };

    let head = repo.head().map_err(|err| GitRepoError::Corrupt {
        path: path.to_path_buf(),
        detail: format!("HEAD 不可读取: {err}"),
    })?;
    let head_oid = head
        .try_into_peeled_id()
        .map_err(|err| GitRepoError::Corrupt {
            path: path.to_path_buf(),
            detail: format!("HEAD 不可解析: {err}"),
        })?
        .map(|id| id.detach().to_string());

    Ok(GitRepoInfo {
        shape,
        toplevel,
        common_dir,
        head_oid,
    })
}

/// 工作树根；裸仓库返回 `None`。
pub fn toplevel(path: &Path) -> Result<Option<PathBuf>, GitRepoError> {
    open_repo(path).map(|info| info.toplevel)
}

/// git common dir（worktree 与主仓共享）。
pub fn common_dir(path: &Path) -> Result<PathBuf, GitRepoError> {
    open_repo(path).map(|info| info.common_dir)
}

/// HEAD 指向的对象 id（小写十六进制）；空仓库 / unborn 分支返回 `None`。
pub fn head_oid(path: &Path) -> Result<Option<String>, GitRepoError> {
    open_repo(path).map(|info| info.head_oid)
}

/// 打开仓库（仅 `gix::discover` 的薄封装 + 错误分档）。
fn open(path: &Path) -> Result<gix::Repository, GitRepoError> {
    match gix::discover(path) {
        Ok(repo) => Ok(repo),
        Err(err) => {
            let detail = err.to_string();
            if looks_like_git_dir_at_or_above(path) {
                Err(GitRepoError::Corrupt {
                    path: path.to_path_buf(),
                    detail,
                })
            } else {
                Err(GitRepoError::NotFound {
                    path: path.to_path_buf(),
                    detail,
                })
            }
        }
    }
}

/// `路径` 自身或任一祖先是否呈现 git 目录布局。
///
/// 仅用于**失败后分档**（决定 `E_GIT_REPO_NOT_FOUND` 还是 `E_GIT_REPO_CORRUPT`），
/// 不参与成功路径判断，因此不会与 `gix::discover` 的发现逻辑产生第二套语义。
fn looks_like_git_dir_at_or_above(path: &Path) -> bool {
    let mut current = Some(path);
    while let Some(dir) = current {
        // 普通工作树：dir/.git 是目录（主仓）或文件（worktree / 子模块）
        if dir.join(".git").exists() {
            return true;
        }
        // 裸仓库：dir 自身就是 git dir
        if dir.join("HEAD").is_file() && dir.join("objects").is_dir() {
            return true;
        }
        current = dir.parent();
    }
    false
}

// ============================================
// 测试
// ============================================

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    /// 在 `dir` 下执行 git（**仅测试夹具**；生产路径不含任何 git 子进程）。
    fn git(dir: &Path, args: &[&str]) -> String {
        let out = Command::new("git")
            .args(args)
            .current_dir(dir)
            .env("GIT_AUTHOR_NAME", "cg-g1")
            .env("GIT_AUTHOR_EMAIL", "cg-g1@example.invalid")
            .env("GIT_COMMITTER_NAME", "cg-g1")
            .env("GIT_COMMITTER_EMAIL", "cg-g1@example.invalid")
            .output()
            .expect("git 可执行（本仓测试依赖 git）");
        assert!(
            out.status.success(),
            "git {args:?} 失败: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    fn init_worktree_with_commit(dir: &Path) {
        git(dir, &["init", "-q"]);
        git(
            dir,
            &["commit", "-q", "--allow-empty", "-m", "cg-g1: fixture"],
        );
    }

    #[test]
    fn worktree_reports_shape_toplevel_and_common_dir() {
        let tmp = tempfile::tempdir().expect("临时目录");
        let root = tmp.path().join("repo");
        std::fs::create_dir_all(&root).expect("建目录");
        init_worktree_with_commit(&root);

        let info = open_repo(&root).expect("打开工作树仓库");
        assert_eq!(info.shape, RepoShape::WorkTree);
        assert_eq!(info.shape.as_str(), "worktree");
        assert_eq!(
            info.toplevel.as_deref(),
            Some(root.as_path()),
            "toplevel 应等于仓库根"
        );
        assert!(info.common_dir.ends_with(".git"), "common dir 应为 .git");

        // 子目录也要收敛到同一仓库根（discover 向上发现）
        let sub = root.join("src").join("nested");
        std::fs::create_dir_all(&sub).expect("建子目录");
        assert_eq!(
            toplevel(&sub).expect("从子目录探测").as_deref(),
            Some(root.as_path())
        );
        assert_eq!(
            common_dir(&sub).expect("从子目录取 common dir"),
            info.common_dir
        );
    }

    #[test]
    fn head_oid_matches_git_rev_parse() {
        let tmp = tempfile::tempdir().expect("临时目录");
        let root = tmp.path().join("repo");
        std::fs::create_dir_all(&root).expect("建目录");
        init_worktree_with_commit(&root);

        let expected = git(&root, &["rev-parse", "HEAD"]);
        let actual = head_oid(&root).expect("取 HEAD");
        assert_eq!(actual.as_deref(), Some(expected.as_str()));
        assert_eq!(
            actual.map(|s| s.len()),
            Some(40),
            "SHA-1 应为 40 位十六进制"
        );
    }

    #[test]
    fn empty_repo_has_no_head_oid() {
        let tmp = tempfile::tempdir().expect("临时目录");
        let root = tmp.path().join("empty");
        std::fs::create_dir_all(&root).expect("建目录");
        git(&root, &["init", "-q"]);

        let info = open_repo(&root).expect("打开空仓库");
        assert_eq!(info.shape, RepoShape::WorkTree);
        assert_eq!(info.head_oid, None, "空仓库 HEAD 未出生，应为 None");
    }

    #[test]
    fn bare_repo_is_recognized() {
        let tmp = tempfile::tempdir().expect("临时目录");
        let root = tmp.path().join("bare.git");
        std::fs::create_dir_all(&root).expect("建目录");
        git(&root, &["init", "-q", "--bare"]);

        let info = open_repo(&root).expect("打开裸仓库");
        assert_eq!(info.shape, RepoShape::Bare);
        assert_eq!(info.shape.as_str(), "bare");
        assert_eq!(info.toplevel, None, "裸仓库没有工作树");
        assert_eq!(info.head_oid, None, "空裸仓库 HEAD 未出生");
        assert_eq!(info.common_dir, root, "裸仓库 common dir 即仓库目录");
    }

    #[test]
    fn plain_directory_is_not_found() {
        let tmp = tempfile::tempdir().expect("临时目录");
        let plain = tmp.path().join("plain");
        std::fs::create_dir_all(&plain).expect("建目录");

        let err = open_repo(&plain).expect_err("普通目录必须 fail-closed");
        assert_eq!(err.code(), E_GIT_REPO_NOT_FOUND);
        assert_eq!(err.path(), plain.as_path());
        assert!(err.to_string().starts_with(E_GIT_REPO_NOT_FOUND));
    }

    #[test]
    fn missing_path_is_not_found() {
        let tmp = tempfile::tempdir().expect("临时目录");
        let missing = tmp.path().join("does-not-exist");

        let err = open_repo(&missing).expect_err("不存在的路径必须 fail-closed");
        assert_eq!(err.code(), E_GIT_REPO_NOT_FOUND);
    }

    #[test]
    fn broken_git_dir_is_corrupt() {
        let tmp = tempfile::tempdir().expect("临时目录");
        let root = tmp.path().join("broken");
        // 只有 .git 空目录：布局存在但无法打开 ⇒ CORRUPT 而不是 NOT_FOUND
        std::fs::create_dir_all(root.join(".git")).expect("建 .git");

        let err = open_repo(&root).expect_err("损坏仓库必须 fail-closed");
        assert_eq!(err.code(), E_GIT_REPO_CORRUPT);
        assert!(!err.detail().is_empty(), "必须保留原始诊断信息");
    }

    #[test]
    fn error_codes_are_stable() {
        // 错误码是 RPC 契约的一部分，改动等于破坏兼容
        assert_eq!(E_GIT_REPO_NOT_FOUND, "E_GIT_REPO_NOT_FOUND");
        assert_eq!(E_GIT_REPO_CORRUPT, "E_GIT_REPO_CORRUPT");
    }
}
