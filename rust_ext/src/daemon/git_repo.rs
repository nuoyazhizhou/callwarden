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
//! # 能力边界（CG-G1 四能力 + CG-G2 元数据补全）
//!
//! - [`open_repo`]：向上发现并打开仓库，一次取齐形态 / toplevel / common dir /
//!   git dir / HEAD / HEAD 符号引用 / object format / origin url / superproject；
//! - [`toplevel`]：工作树根（bare 仓库为 `None`）；
//! - [`common_dir`]：git common dir（worktree 与主仓共享）；
//! - [`head_oid`]：HEAD 指向的对象 id（空仓库 / unborn 分支为 `None`）。
//!
//! CG-G2 起 [`open_repo`] 的返回值同时覆盖 `daemon::identity::git_probe` 原先用
//! `git rev-parse` / `symbolic-ref` / `config --get` 取的七类元数据，因此
//! identity 探测、诊断探针与 HEAD 查询不再派生 git 子进程。
//!
//! 明确**不做**：任何写操作（fetch/clone/checkout/index 回写）、对象内容读取
//! （`ls-tree` / `cat-file`，属 CG-G3）、历史与 diff（`git log` / `git diff`，属 CG-G4）、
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

use std::ffi::OsStr;
use std::path::{Component, Path, PathBuf};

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

/// 一次只读探测的完整结果（不含对象内容，只有位置与 HEAD 元数据）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitRepoInfo {
    /// 工作树 / 裸仓库。
    pub shape: RepoShape,
    /// 工作树根；裸仓库为 `None`。
    pub toplevel: Option<PathBuf>,
    /// git common dir（worktree 与主仓共享）。
    pub common_dir: PathBuf,
    /// 当前 checkout 的 git dir（worktree / 子模块各自独立）。
    pub git_dir: PathBuf,
    /// HEAD 指向的对象 id（小写十六进制）；空仓库为 `None`。
    pub head_oid: Option<String>,
    /// HEAD 指向的符号引用名（如 `refs/heads/main`）；detached HEAD 为 `None`。
    ///
    /// 未出生分支仍返回名字，与 `git symbolic-ref -q HEAD` 一致。
    pub head_ref: Option<String>,
    /// 对象哈希算法：`sha1` / `sha256`（与 `git rev-parse --show-object-format` 一致）。
    pub object_format: String,
    /// `remote.origin.url` 原值；未配置为 `None`。
    pub origin_url: Option<String>,
    /// 子模块的父工作树根；非子模块为 `None`。
    pub superproject: Option<PathBuf>,
}

/// 向上发现并打开仓库，一次取齐形态 / 路径 / HEAD / 配置元数据。
pub fn open_repo(path: &Path) -> Result<GitRepoInfo, GitRepoError> {
    let repo = open(path)?;

    let common_dir = repo.common_dir().to_path_buf();
    let git_dir = repo.git_dir().to_path_buf();
    let (shape, toplevel) = match repo.work_dir() {
        Some(work_dir) => (RepoShape::WorkTree, Some(work_dir.to_path_buf())),
        None => (RepoShape::Bare, None),
    };

    let head = repo.head().map_err(|err| GitRepoError::Corrupt {
        path: path.to_path_buf(),
        detail: format!("HEAD 不可读取: {err}"),
    })?;
    let head_ref = head
        .referent_name()
        .map(|name: &gix::refs::FullNameRef| name.to_string());
    let head_oid = head
        .try_into_peeled_id()
        .map_err(|err| GitRepoError::Corrupt {
            path: path.to_path_buf(),
            detail: format!("HEAD 不可解析: {err}"),
        })?
        .map(|id| id.detach().to_string());

    let object_format = repo.object_hash().to_string();
    let origin_url = repo
        .config_snapshot()
        .string("remote.origin.url")
        .map(|value| String::from_utf8_lossy(value.as_ref()).trim().to_string())
        .filter(|url| !url.is_empty());

    let superproject = detect_superproject(&git_dir);

    Ok(GitRepoInfo {
        shape,
        toplevel,
        common_dir,
        git_dir,
        head_oid,
        head_ref,
        object_format,
        origin_url,
        superproject,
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

/// 子模块的父工作树根；非子模块（含 linked worktree）返回 `None`。
///
/// 判定完全基于 gitdir 布局，不读 `.gitmodules`：
///
/// - 子模块的 gitdir 形如 `<super>/.git/modules/<name>`（嵌套子模块为
///   `<super>/.git/modules/<a>/modules/<b>`），去掉末尾 `modules/<...>` 得到父仓 gitdir，
///   再由父仓 gitdir 反推父工作树根；
/// - 父工作树必须存在，且父仓 config 中登记了 `submodule.<name>.url`
///   （对齐 `git rev-parse --show-superproject-working-tree` 的“已登记”语义）。
fn detect_superproject(git_dir: &Path) -> Option<PathBuf> {
    let comps: Vec<Component<'_>> = git_dir.components().collect();
    let modules_pos = comps
        .iter()
        .rposition(|c| c.as_os_str() == OsStr::new("modules"))?;
    let name: Vec<&OsStr> = comps[modules_pos + 1..]
        .iter()
        .map(|c| c.as_os_str())
        .collect();
    if name.is_empty() {
        return None;
    }

    let super_git_dir: PathBuf = comps[..modules_pos].iter().map(|c| c.as_os_str()).collect();
    let super_root = worktree_of_git_dir(&super_git_dir)?;
    if !super_root.join(".git").exists() {
        return None;
    }

    let name = name
        .iter()
        .map(|part| part.to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/");
    let key = format!("submodule.{name}.url");
    let super_repo = gix::open(&super_root).ok()?;
    super_repo
        .config_snapshot()
        .string(key.as_str())
        .map(|_| super_root)
}

/// 由 gitdir 反推其工作树根。
///
/// - `.../.git` → 父目录（普通仓库 / 主仓）；
/// - `.../.git/modules/<name>` → 递归父仓 gitdir 得到父工作树，再拼上 `<name>`；
/// - 其它布局（如 `.git/worktrees/<name>`）→ `None`（linked worktree 不是子模块）。
fn worktree_of_git_dir(git_dir: &Path) -> Option<PathBuf> {
    let comps: Vec<Component<'_>> = git_dir.components().collect();
    let last = comps.last()?;
    if last.as_os_str() == OsStr::new(".git") {
        let parent: PathBuf = comps[..comps.len() - 1]
            .iter()
            .map(|c| c.as_os_str())
            .collect();
        return if parent.as_os_str().is_empty() {
            None
        } else {
            Some(parent)
        };
    }

    let modules_pos = comps
        .iter()
        .rposition(|c| c.as_os_str() == OsStr::new("modules"))?;
    let name: Vec<&OsStr> = comps[modules_pos + 1..]
        .iter()
        .map(|c| c.as_os_str())
        .collect();
    if name.is_empty() {
        return None;
    }
    let super_git_dir: PathBuf = comps[..modules_pos].iter().map(|c| c.as_os_str()).collect();
    let mut root = worktree_of_git_dir(&super_git_dir)?;
    for part in name {
        root.push(part);
    }
    Some(root)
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

    // ============================================
    // CG-G2：元数据与 `git rev-parse` / `symbolic-ref` / `config` 的等价性
    // （git 仅作为测试基线；生产路径零子进程）
    // ============================================

    /// 两侧都做 realpath 后再比，避免 Windows 8.3 短名 / `\\?\` 前缀 / 分隔符差异。
    fn canon(path: &Path) -> PathBuf {
        std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
    }

    fn setup_repo(tmp: &Path, name: &str) -> PathBuf {
        let root = tmp.join(name);
        std::fs::create_dir_all(&root).expect("建目录");
        init_worktree_with_commit(&root);
        root
    }

    #[test]
    fn metadata_matches_git_plumbing() {
        let tmp = tempfile::tempdir().expect("临时目录");
        let root = setup_repo(tmp.path(), "repo");
        git(&root, &["remote", "add", "origin", "https://example.invalid/x.git"]);

        let info = open_repo(&root).expect("打开仓库");

        let expected_toplevel = git(&root, &["rev-parse", "--show-toplevel"]);
        assert_eq!(
            canon(info.toplevel.as_deref().expect("toplevel")),
            canon(Path::new(&expected_toplevel))
        );
        assert_eq!(
            canon(&info.git_dir),
            canon(Path::new(&git(&root, &["rev-parse", "--absolute-git-dir"])))
        );
        let expected_common = root.join(git(&root, &["rev-parse", "--git-common-dir"]));
        assert_eq!(canon(&info.common_dir), canon(&expected_common));
        assert_eq!(
            info.head_oid.as_deref(),
            Some(git(&root, &["rev-parse", "HEAD"]).as_str())
        );
        assert_eq!(
            info.head_ref.as_deref(),
            Some(git(&root, &["symbolic-ref", "-q", "HEAD"]).as_str())
        );
        assert_eq!(
            info.object_format,
            git(&root, &["rev-parse", "--show-object-format"])
        );
        assert_eq!(
            info.origin_url.as_deref(),
            Some("https://example.invalid/x.git"),
            "origin url 与 git config --get remote.origin.url 一致"
        );
        assert_eq!(info.superproject, None, "普通仓库不是子模块");
    }

    #[test]
    fn detached_head_has_no_ref() {
        let tmp = tempfile::tempdir().expect("临时目录");
        let root = setup_repo(tmp.path(), "repo");
        git(&root, &["checkout", "-q", "--detach"]);

        let info = open_repo(&root).expect("打开 detached HEAD 仓库");
        assert_eq!(info.head_ref, None, "detached HEAD 无符号引用");
        assert_eq!(
            info.head_oid.as_deref(),
            Some(git(&root, &["rev-parse", "HEAD"]).as_str())
        );
    }

    #[test]
    fn unborn_branch_still_reports_head_ref() {
        let tmp = tempfile::tempdir().expect("临时目录");
        let root = tmp.path().join("empty");
        std::fs::create_dir_all(&root).expect("建目录");
        git(&root, &["init", "-q"]);

        let info = open_repo(&root).expect("打开空仓库");
        assert_eq!(info.head_oid, None, "未出生分支没有 HEAD 对象");
        assert_eq!(
            info.head_ref.as_deref(),
            Some(git(&root, &["symbolic-ref", "-q", "HEAD"]).as_str()),
            "未出生分支仍应返回 HEAD 指向的 ref 名（对齐 symbolic-ref）"
        );
    }

    #[test]
    fn no_remote_means_no_origin_url() {
        let tmp = tempfile::tempdir().expect("临时目录");
        let root = setup_repo(tmp.path(), "repo");
        let info = open_repo(&root).expect("打开仓库");
        assert_eq!(info.origin_url, None);
    }

    #[test]
    fn submodule_reports_superproject_like_git() {
        let tmp = tempfile::tempdir().expect("临时目录");
        let super_root = setup_repo(tmp.path(), "super");
        let sub_root = setup_repo(tmp.path(), "sub");

        git(
            &super_root,
            &[
                "-c",
                "protocol.file.allow=always",
                "submodule",
                "add",
                sub_root.to_str().expect("UTF-8 临时路径"),
                "sub",
            ],
        );
        let sub_worktree = super_root.join("sub");
        let expected = git(&sub_worktree, &["rev-parse", "--show-superproject-working-tree"]);
        assert!(!expected.is_empty(), "夹具应处于子模块内");

        let info = open_repo(&sub_worktree).expect("打开子模块");
        assert_eq!(
            canon(info.superproject.as_deref().expect("superproject")),
            canon(Path::new(&expected)),
            "superproject 与 git rev-parse --show-superproject-working-tree 一致"
        );

        let super_info = open_repo(&super_root).expect("打开父仓");
        assert_eq!(super_info.superproject, None, "父仓自身不是子模块");
    }

    #[test]
    fn worktree_of_git_dir_handles_nested_submodules() {
        // 嵌套子模块：gitdir <top>/.git/modules/a/modules/b 对应工作树 <top>/a/b
        let nested = Path::new("top")
            .join(".git")
            .join("modules")
            .join("a")
            .join("modules")
            .join("b");
        assert_eq!(
            worktree_of_git_dir(&nested),
            Some(Path::new("top").join("a").join("b")),
            "嵌套子模块应递归逐层还原工作树"
        );
        // 单层子模块：<top>/.git/modules/a → <top>/a
        let single = Path::new("top").join(".git").join("modules").join("a");
        assert_eq!(worktree_of_git_dir(&single), Some(Path::new("top").join("a")));
        // linked worktree 布局不是子模块
        let worktree = Path::new("main").join(".git").join("worktrees").join("wt");
        assert_eq!(worktree_of_git_dir(&worktree), None);
    }
}
