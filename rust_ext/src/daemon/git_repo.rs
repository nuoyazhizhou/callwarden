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
//! # 能力边界（CG-G1 四能力 + CG-G2 元数据补全 + CG-G3 对象读取）
//!
//! - [`open_repo`]：向上发现并打开仓库，一次取齐形态 / toplevel / common dir /
//!   git dir / HEAD / HEAD 符号引用 / object format / origin url / superproject；
//! - [`toplevel`]：工作树根（bare 仓库为 `None`）；
//! - [`common_dir`]：git common dir（worktree 与主仓共享）；
//! - [`head_oid`]：HEAD 指向的对象 id（空仓库 / unborn 分支为 `None`）；
//! - [`read_tree`]：`<commit>^{tree}` + `ls-tree -r` 语义的递归 tree 展开；
//! - [`read_blobs`]：`cat-file --batch` 语义的批量对象字节读取。
//!
//! CG-G2 起 [`open_repo`] 的返回值同时覆盖 `daemon::identity::git_probe` 原先用
//! `git rev-parse` / `symbolic-ref` / `config --get` 取的七类元数据，因此
//! identity 探测、诊断探针与 HEAD 查询不再派生 git 子进程。CG-G3 起快照构建
//! （`graph_store::snapshot_git`）的 tree 列举与 blob 读取也走本节 API。
//!
//! 明确**不做**：任何写操作（fetch/clone/checkout/index 回写）、历史与 diff
//! （`git log` / `git diff`，属 CG-G4）、引用遍历统计、ignore/excludes 求值。
//! 这些由后续卡按需增量启用 gix feature。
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
//!
//! # 模块拆分（CG-G6K，任务 T-1796474504501-30dd8620）
//!
//! 本文件曾超 3000 行（agent-lessons §6.8 规则 47 灾难线），按职责边界拆为：
//!
//! - 本模块：仓库发现 / 形态 / HEAD / tree 与 blob 对象探针；
//! - [`super::git_repo_history`]：提交遍历与历史语义（log / name-status /
//!   numstat / merge-base / 行区间）；
//! - [`super::git_repo_diff`]：工作区 diff、单文件 diff、行相似度与路径规范化。
//!
//! 对外路径保持稳定：history 与 diff 的公开函数在本模块 `pub use` 再导出，
//! 既有调用方（external.rs / job_runner.rs / snapshot_state.rs 等）无需改动。

use std::path::{Path, PathBuf};

pub use super::git_repo_diff::{file_diff, normalize_repo_rel_path, worktree_diff};
pub use super::git_repo_history::{
    changed_line_ranges, changed_paths_between, commit_log, commit_numstat, last_change_per_path,
    log_with_changes, merge_base_between, name_status_between,
};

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

    let superproject = match toplevel.as_deref() {
        Some(work_dir) => detect_superproject(work_dir, &common_dir),
        None => None,
    };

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

/// 递归展开后的 tree 叶子条目（等价 `git ls-tree -r` 的一行）。
///
/// tree（目录）已被递归；symlink（`120000`）与 submodule/gitlink（`160000`）
/// 原样保留，由调用方按自身口径过滤（快照构建会跳过它们）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeLeaf {
    /// git 模式，八进制 6 位（如 `100644` / `100755` / `120000` / `160000`）。
    pub mode: String,
    /// 对象 id（小写十六进制）。
    pub oid: String,
    /// 相对仓库根的路径，恒以 `/` 分隔。
    pub path: String,
}

/// 解析 `<commit>^{tree}`，返回 `(tree_sha, object_format)`（纯 gix，零子进程）。
///
/// 与 [`list_tree`] 分开是为了保留快照构建的「同 tree 直接复用、不重复扫描」
/// 优化：复用判定只需要这一个很轻的调用。
pub fn resolve_tree(path: &Path, commit: &str) -> Result<(String, String), GitRepoError> {
    let repo = open(path)?;
    let tree_sha = match repo.rev_parse_single(format!("{commit}^{{tree}}").as_str()) {
        Ok(id) => id.detach(),
        Err(err) => {
            return Err(GitRepoError::Corrupt {
                path: path.to_path_buf(),
                detail: format!("无法解析 {commit}^{{tree}}: {err}"),
            })
        }
    };
    Ok((tree_sha.to_string(), repo.object_hash().to_string()))
}

/// 把 tree 递归展开为叶子条目（纯 gix，零子进程）。
///
/// 语义对齐 `git ls-tree -r -z --full-tree <tree>`：条目顺序与 git 的深度优先
/// 顺序一致，路径按 `/` 拼接。
pub fn list_tree(path: &Path, tree_sha: &str) -> Result<Vec<TreeLeaf>, GitRepoError> {
    let repo = open(path)?;
    let tree_id =
        gix::ObjectId::from_hex(tree_sha.as_bytes()).map_err(|err| GitRepoError::Corrupt {
            path: path.to_path_buf(),
            detail: format!("非法 tree id {tree_sha}: {err}"),
        })?;
    let mut leaves = Vec::new();
    walk_tree(&repo, path, tree_id, "", &mut leaves)?;
    Ok(leaves)
}

/// 递归读取 tree，把 blob / symlink / gitlink 条目追加到 `out`。
fn walk_tree(
    repo: &gix::Repository,
    path: &Path,
    tree_id: gix::ObjectId,
    prefix: &str,
    out: &mut Vec<TreeLeaf>,
) -> Result<(), GitRepoError> {
    let object = repo
        .find_object(tree_id)
        .map_err(|err| GitRepoError::Corrupt {
            path: path.to_path_buf(),
            detail: format!("tree {tree_id} 不可读取: {err}"),
        })?;
    if object.kind != gix::object::Kind::Tree {
        return Err(GitRepoError::Corrupt {
            path: path.to_path_buf(),
            detail: format!("{} 不是 tree 对象（{:?}）", tree_id, object.kind),
        });
    }
    let tree = object.into_tree();
    let decoded = tree.decode().map_err(|err| GitRepoError::Corrupt {
        path: path.to_path_buf(),
        detail: format!("tree {tree_id} 解析失败: {err}"),
    })?;

    for entry in decoded.entries {
        let name = entry.filename.to_string();
        let rel = format!("{prefix}{name}");
        if entry.mode.is_tree() {
            walk_tree(repo, path, entry.oid.to_owned(), &format!("{rel}/"), out)?;
            continue;
        }
        out.push(TreeLeaf {
            mode: format!("{:06o}", entry.mode.value()),
            oid: entry.oid.to_string(),
            path: rel,
        });
    }
    Ok(())
}

/// 批量读取对象字节（等价 `git cat-file --batch` 的对象内容部分）。
///
/// 入参 oid 允许重复，返回按首次出现顺序去重；任一对象缺失即 fail-closed
/// （旧 `cat-file --batch` 路径同样把缺失对象视为仓库不一致）。
pub fn read_blobs(path: &Path, oids: &[String]) -> Result<Vec<(String, Vec<u8>)>, GitRepoError> {
    if oids.is_empty() {
        return Ok(Vec::new());
    }
    let repo = open(path)?;
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for oid in oids {
        if !seen.insert(oid.as_str()) {
            continue;
        }
        let id = gix::ObjectId::from_hex(oid.as_bytes()).map_err(|err| GitRepoError::Corrupt {
            path: path.to_path_buf(),
            detail: format!("非法对象 id {oid}: {err}"),
        })?;
        let object = repo.find_object(id).map_err(|err| GitRepoError::Corrupt {
            path: path.to_path_buf(),
            detail: format!("对象 {oid} 不可读取: {err}"),
        })?;
        out.push((oid.clone(), object.detach().data));
    }
    Ok(out)
}





/// tree 条目索引：文件名 → (八进制模式值, 对象 id)。
pub(super) type TreeEntries = std::collections::BTreeMap<String, (u32, gix::ObjectId)>;

















/// `BString` 仓库相对路径 → `String`（非 UTF-8 字节宽松替换，与 status/diff 路径口径一致）。
pub(super) fn location_to_string(location: &gix::bstr::BString) -> String {
    String::from_utf8_lossy(location.as_ref()).into_owned()
}






















/// 打开仓库并把任意 rev 解析为提交对象 id（`^{commit}` 剥离 tag）。
pub(super) fn resolve_commit_id(
    repo: &gix::Repository,
    path: &Path,
    rev: &str,
) -> Result<gix::ObjectId, GitRepoError> {
    repo.rev_parse_single(format!("{rev}^{{commit}}").as_str())
        .map(|id| id.detach())
        .map_err(|err| corrupt(path, format!("无法解析 {rev}^{{commit}}: {err}")))
}

/// 提交对应的 tree 对象 id。
pub(super) fn commit_tree_id(
    repo: &gix::Repository,
    path: &Path,
    commit_id: gix::ObjectId,
) -> Result<gix::ObjectId, GitRepoError> {
    let object = repo
        .find_object(commit_id)
        .map_err(|err| corrupt(path, format!("提交 {commit_id} 不可读取: {err}")))?;
    let commit = object
        .try_into_commit()
        .map_err(|err| corrupt(path, format!("{commit_id} 不是提交对象: {err}")))?;
    commit
        .tree_id()
        .map(|id| id.detach())
        .map_err(|err| corrupt(path, format!("提交 {commit_id} 的 tree 不可解析: {err}")))
}

/// 读取 tree 的条目索引（文件名 → (模式值, oid)）。
pub(super) fn tree_entries(
    repo: &gix::Repository,
    path: &Path,
    tree_id: gix::ObjectId,
) -> Result<TreeEntries, GitRepoError> {
    let object = repo
        .find_object(tree_id)
        .map_err(|err| corrupt(path, format!("tree {tree_id} 不可读取: {err}")))?;
    let tree = object.into_tree();
    let decoded = tree
        .decode()
        .map_err(|err| corrupt(path, format!("tree {tree_id} 解析失败: {err}")))?;
    let mut map = TreeEntries::new();
    for entry in decoded.entries {
        map.insert(
            entry.filename.to_string(),
            (u32::from(entry.mode.value()), entry.oid.to_owned()),
        );
    }
    Ok(map)
}


/// 在指定 tree 中按路径查找条目（逐级下降，O(depth)）。
pub(super) fn entry_at(
    repo: &gix::Repository,
    path: &Path,
    tree_id: gix::ObjectId,
    rel: &str,
) -> Option<(u32, gix::ObjectId)> {
    let mut current = tree_id;
    let mut parts = rel.split('/').peekable();
    while let Some(part) = parts.next() {
        let entries = tree_entries(repo, path, current).ok()?;
        let (mode, oid) = entries.get(part)?;
        if parts.peek().is_some() {
            if *mode != MODE_TREE {
                return None;
            }
            current = *oid;
        } else {
            return Some((*mode, *oid));
        }
    }
    None
}



/// 构造 `E_GIT_REPO_CORRUPT`。
pub(super) fn corrupt(path: &Path, detail: String) -> GitRepoError {
    GitRepoError::Corrupt {
        path: path.to_path_buf(),
        detail,
    }
}

/// tree（目录）的八进制模式值。
pub(super) const MODE_TREE: u32 = 0o040000;

/// 子模块的父工作树根；非子模块（含 linked worktree）返回 `None`。
///
/// 判据对齐 `git rev-parse --show-superproject-working-tree`
/// （git `submodule.c: get_superproject_working_tree()`），**不解析** `.gitmodules`、
/// 也不看 `.git/config` 的 `submodule.<name>.url`：
///
/// 1. 取当前工作树顶层 `work_dir` 的父目录，在其上向上发现父仓（不继承 `GIT_DIR`）；
/// 2. 计算 `work_dir` 相对父仓工作树的仓库内路径（统一 `/` 分隔）；
/// 3. 只认父仓**索引**中该路径的条目，且模式必须是 gitlink（`160000`）——
///    父仓索引有 gitlink 而 config 无 `submodule.*` 节仍算已登记；`git rm --cached`
///    去掉 gitlink 后即不再是子模块；
/// 4. 父目录不在任何 git 仓 / 与子仓同一仓库（linked worktree）/ 索引缺失或损坏 /
///    条目不存在或非 gitlink / 路径不能表示为 UTF-8 → `None`（fail-closed，不 panic）。
fn detect_superproject(work_dir: &Path, common_dir: &Path) -> Option<PathBuf> {
    let parent = gix::discover(work_dir.parent()?).ok()?;
    if parent.common_dir() == common_dir {
        return None;
    }
    let parent_root = parent.work_dir()?.to_path_buf();
    let rel = work_dir.strip_prefix(&parent_root).ok()?;
    let rel = rel.to_str()?.replace('\\', "/");
    if rel.is_empty() {
        return None;
    }
    let rel = gix::bstr::BStr::new(rel.as_str());
    let index = parent.index().ok()?;
    let entry = index.entry_by_path(rel).or_else(|| {
        index
            .entries()
            .iter()
            .find(|entry| entry.path(&index).eq_ignore_ascii_case(rel))
    })?;
    (entry.mode == gix::index::entry::Mode::COMMIT).then_some(parent_root)
}

/// 打开仓库（仅 `gix::discover` 的薄封装 + 错误分档）。
pub(super) fn open(path: &Path) -> Result<gix::Repository, GitRepoError> {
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

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::process::Command;

    /// 在 `dir` 下执行 git（**仅测试夹具**；生产路径不含任何 git 子进程）。
    pub(crate) fn git(dir: &Path, args: &[&str]) -> String {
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
        git(
            &root,
            &["remote", "add", "origin", "https://example.invalid/x.git"],
        );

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
        let expected = git(
            &sub_worktree,
            &["rev-parse", "--show-superproject-working-tree"],
        );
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

    /// git oracle：`git rev-parse --show-superproject-working-tree`（仅测试夹具用 git）。
    fn git_superproject(dir: &Path) -> Option<PathBuf> {
        let out = git(dir, &["rev-parse", "--show-superproject-working-tree"]);
        (!out.is_empty()).then(|| canon(Path::new(&out)))
    }

    /// 断言 `open_repo(dir).superproject` 与 git oracle 逐项一致（含 None/Some）。
    fn assert_superproject_matches_git(dir: &Path) -> Option<PathBuf> {
        let oracle = git_superproject(dir);
        let info = open_repo(dir).expect("打开仓库");
        let actual = info.superproject.as_deref().map(canon);
        assert_eq!(
            actual,
            oracle,
            "superproject 必须与 git rev-parse --show-superproject-working-tree 一致: {}",
            dir.display()
        );
        actual
    }

    /// 在 `super_dir` 中 `git submodule add <upstream> <rel>` 并提交，返回子模块工作树路径。
    fn add_submodule(super_dir: &Path, upstream: &Path, rel: &str) -> PathBuf {
        git(
            super_dir,
            &[
                "-c",
                "protocol.file.allow=always",
                "submodule",
                "add",
                "-q",
                upstream.to_str().expect("UTF-8 临时路径"),
                rel,
            ],
        );
        git(super_dir, &["commit", "-q", "-m", "add submodule"]);
        super_dir.join(rel)
    }

    #[test]
    fn superproject_matrix_a_to_c_paths_match_git() {
        let tmp = tempfile::tempdir().expect("临时目录");
        let upstream = setup_repo(tmp.path(), "upstream");
        // a 顶层无斜杠 `sub`；b 含斜杠且含 `modules` 组件 `modules/lib`；c 多级 `a/b`
        for (name, rel) in [("super-a", "sub"), ("super-b", "modules/lib"), ("super-c", "a/b")] {
            let super_root = setup_repo(tmp.path(), name);
            let sub = add_submodule(&super_root, &upstream, rel);
            assert_eq!(
                assert_superproject_matches_git(&sub),
                Some(canon(&super_root)),
                "{rel} 应返回父工作树根"
            );
        }
        // b 的真实布局：子模块路径含 `modules` 组件 → gitdir 为 <super>/.git/modules/modules/lib
        let b_git = tmp.path().join("super-b").join("modules").join("lib").join(".git");
        assert!(
            std::fs::read_to_string(&b_git).expect("读子模块 .git 文件").contains("gitdir: "),
            "子模块 .git 应为 gitdir 指针文件"
        );
        assert!(
            tmp.path().join("super-b").join(".git").join("modules").join("modules").join("lib").is_dir(),
            "夹具 gitdir 应为 <super>/.git/modules/modules/lib"
        );
    }

    #[test]
    fn superproject_matrix_d_nested_submodule_points_to_direct_parent() {
        let tmp = tempfile::tempdir().expect("临时目录");
        let upstream = setup_repo(tmp.path(), "upstream");
        let super_root = setup_repo(tmp.path(), "super");
        let mid = add_submodule(&super_root, &upstream, "a/b");
        let leaf = add_submodule(&mid, &upstream, "n");
        // d：<super>/a/b/n 的直接父工作树是 <super>/a/b，不是最外层 <super>
        assert_eq!(
            assert_superproject_matches_git(&leaf),
            Some(canon(&mid)),
            "嵌套子模块应返回直接父工作树"
        );
        assert_eq!(assert_superproject_matches_git(&mid), Some(canon(&super_root)));
        assert!(
            super_root.join(".git").join("modules").join("a").join("b").join("modules").join("n").is_dir(),
            "嵌套 gitdir 应为 <super>/.git/modules/a/b/modules/n"
        );
    }

    #[test]
    fn superproject_matrix_e_negatives_match_git() {
        let tmp = tempfile::tempdir().expect("临时目录");
        let repo = setup_repo(tmp.path(), "plain");
        let subdir = repo.join("src").join("deep");
        std::fs::create_dir_all(&subdir).expect("建子目录");
        assert_eq!(assert_superproject_matches_git(&repo), None, "普通仓库不是子模块");
        assert_eq!(assert_superproject_matches_git(&subdir), None, "普通子目录不是子模块");
        // linked worktree（位于普通目录，不在任何父仓内）
        git(&repo, &["branch", "feature/x"]);
        let wt = tmp.path().join("wt-feature");
        git(&repo, &["worktree", "add", "-q", wt.to_str().expect("UTF-8 临时路径"), "feature/x"]);
        assert_eq!(assert_superproject_matches_git(&wt), None, "linked worktree 不是子模块");
        // 未登记 gitlink 的嵌套普通仓库：父仓索引无该路径条目
        let inner = repo.join("inner-repo");
        std::fs::create_dir_all(&inner).expect("建嵌套仓库");
        init_worktree_with_commit(&inner);
        assert_eq!(assert_superproject_matches_git(&inner), None, "索引未登记 gitlink 时不是子模块");
    }

    #[test]
    fn superproject_matrix_f_g_index_gitlink_is_the_criterion() {
        let tmp = tempfile::tempdir().expect("临时目录");
        let upstream = setup_repo(tmp.path(), "upstream");
        // f：索引有 gitlink，但父仓 config 删除 [submodule "modules/lib"] 整节
        let super_f = setup_repo(tmp.path(), "super-f");
        let sub_f = add_submodule(&super_f, &upstream, "modules/lib");
        git(&super_f, &["config", "--local", "--remove-section", "submodule.modules/lib"]);
        assert!(
            !git(&super_f, &["config", "--local", "--list"]).contains("submodule."),
            "夹具应已移除 submodule 配置节"
        );
        assert_eq!(
            assert_superproject_matches_git(&sub_f),
            Some(canon(&super_f)),
            "判据是索引 gitlink：config 无 submodule 节仍应为 Some"
        );
        // g：父仓索引无 gitlink（git rm --cached 并提交），config/.gitmodules 仍在
        let super_g = setup_repo(tmp.path(), "super-g");
        let sub_g = add_submodule(&super_g, &upstream, "modules/lib");
        git(&super_g, &["rm", "--cached", "-q", "modules/lib"]);
        git(&super_g, &["commit", "-q", "-m", "rm cached gitlink"]);
        assert!(
            git(&super_g, &["ls-files", "--stage", "--", "modules/lib"]).is_empty(),
            "夹具索引中应无 modules/lib 条目"
        );
        assert_eq!(
            assert_superproject_matches_git(&sub_g),
            None,
            "索引无 gitlink 时必须为 None（即使 config/.gitmodules 仍在）"
        );
    }

    #[test]
    fn superproject_robustness_weird_paths_and_missing_index() {
        let tmp = tempfile::tempdir().expect("临时目录");
        let upstream = setup_repo(tmp.path(), "upstream");
        // 含空格 + 非 ASCII 的合法子模块路径仍应与 git 一致
        let super_h = setup_repo(tmp.path(), "super-h");
        let sub_h = add_submodule(&super_h, &upstream, "dir with space/子模块");
        assert_eq!(
            assert_superproject_matches_git(&sub_h),
            Some(canon(&super_h)),
            "含空格/非 ASCII 路径的合法子模块应返回父工作树"
        );
        // 父仓索引缺失：安全降级为 None，不 panic、不升级错误码
        let super_m = setup_repo(tmp.path(), "super-missing-index");
        let sub_m = add_submodule(&super_m, &upstream, "modules/lib");
        std::fs::remove_file(super_m.join(".git").join("index")).expect("删除父仓索引");
        let info = open_repo(&sub_m).expect("子模块自身仓库仍可打开");
        assert_eq!(info.superproject, None, "父仓索引缺失必须 fail-closed 为 None");
        // 直接调用边界：空路径 / 无父目录 / 父目录不在任何 git 仓
        assert_eq!(detect_superproject(Path::new(""), Path::new("")), None);
        assert_eq!(detect_superproject(Path::new("no-parent"), Path::new("x")), None);
        assert_eq!(detect_superproject(tmp.path(), Path::new("x")), None);
    }

    /// 建一个含嵌套目录、可执行位、symlink、gitlink 的仓库。
    fn tree_fixture(root: &Path) {
        std::fs::create_dir_all(root).expect("建仓库目录");
        git(root, &["init", "-q"]);
        std::fs::create_dir_all(root.join("src").join("deep")).expect("建目录");
        std::fs::write(root.join("a.rs"), b"fn a() {}\n").expect("写 a.rs");
        std::fs::write(root.join("src").join("b.py"), b"def b():\n    pass\n").expect("写 b.py");
        std::fs::write(root.join("src").join("deep").join("c.go"), b"package c\n")
            .expect("写 c.go");
        git(root, &["add", "-A"]);
        git(root, &["commit", "-q", "-m", "tree fixture"]);

        // 追加 symlink 与 gitlink 条目（无需 OS symlink 权限，也不要求子模块对象存在）
        let blob = git(root, &["hash-object", "-w", "a.rs"]);
        git(
            root,
            &[
                "update-index",
                "--add",
                "--cacheinfo",
                &format!("120000,{blob},link.txt"),
            ],
        );
        git(
            root,
            &[
                "update-index",
                "--add",
                "--cacheinfo",
                "160000,1234567890123456789012345678901234567890,sub",
            ],
        );
        git(root, &["commit", "-q", "-m", "add link and gitlink"]);
    }

    /// `git ls-tree -r -z --full-tree` 解析为 (mode, oid, path) 排序列表。
    fn git_ls_tree(root: &Path, tree_sha: &str) -> Vec<(String, String, String)> {
        let out = git(root, &["ls-tree", "-r", "-z", "--full-tree", tree_sha]);
        let mut rows: Vec<(String, String, String)> = out
            .split('\0')
            .filter(|record| !record.is_empty())
            .filter_map(|record| {
                let (meta, path) = record.split_once('\t')?;
                let parts: Vec<&str> = meta.split(' ').collect();
                if parts.len() != 3 {
                    return None;
                }
                Some((parts[0].to_string(), parts[2].to_string(), path.to_string()))
            })
            .collect();
        rows.sort();
        rows
    }

    #[test]
    fn resolve_tree_matches_git_rev_parse() {
        let tmp = tempfile::tempdir().expect("临时目录");
        let root = tmp.path().join("repo");
        std::fs::create_dir_all(&root).expect("建目录");
        tree_fixture(&root);

        let (tree_sha, object_format) = resolve_tree(&root, "HEAD").expect("解析 tree");
        assert_eq!(tree_sha, git(&root, &["rev-parse", "HEAD^{tree}"]));
        assert_eq!(
            object_format,
            git(&root, &["rev-parse", "--show-object-format"])
        );
    }

    #[test]
    fn tree_listing_matches_git_ls_tree() {
        let tmp = tempfile::tempdir().expect("临时目录");
        let root = tmp.path().join("repo");
        std::fs::create_dir_all(&root).expect("建目录");
        tree_fixture(&root);

        let (tree_sha, _) = resolve_tree(&root, "HEAD").expect("解析 tree");
        let mut actual: Vec<(String, String, String)> = list_tree(&root, &tree_sha)
            .expect("列举 tree")
            .into_iter()
            .map(|leaf| (leaf.mode, leaf.oid, leaf.path))
            .collect();
        actual.sort();

        assert_eq!(
            actual,
            git_ls_tree(&root, &tree_sha),
            "gix 列举结果必须与 git ls-tree -r 逐项一致（mode/oid/path）"
        );
        assert!(
            actual.iter().any(|(mode, _, _)| mode == "120000"),
            "symlink 条目应原样保留（由调用方过滤）"
        );
        assert!(
            actual.iter().any(|(mode, _, _)| mode == "160000"),
            "gitlink 条目应原样保留（由调用方过滤）"
        );
    }

    #[test]
    fn read_blobs_matches_git_cat_file() {
        let tmp = tempfile::tempdir().expect("临时目录");
        let root = tmp.path().join("repo");
        std::fs::create_dir_all(&root).expect("建目录");
        tree_fixture(&root);

        let (tree_sha, _) = resolve_tree(&root, "HEAD").expect("解析 tree");
        let oids: Vec<String> = list_tree(&root, &tree_sha)
            .expect("列举 tree")
            .into_iter()
            .filter(|leaf| leaf.mode == "100644" || leaf.mode == "100755")
            .map(|leaf| leaf.oid)
            .collect();
        assert!(!oids.is_empty(), "夹具应至少有一个 blob");

        // 重复 oid 只读一次（去重）
        let mut with_dup = oids.clone();
        with_dup.push(oids[0].clone());
        let blobs = read_blobs(&root, &with_dup).expect("读取 blob");
        assert_eq!(blobs.len(), oids.len(), "重复 oid 应去重");

        for (oid, bytes) in &blobs {
            let expected = git(&root, &["cat-file", "blob", oid]);
            assert_eq!(
                String::from_utf8_lossy(bytes).trim_end(),
                expected,
                "blob {oid} 内容必须与 git cat-file 一致"
            );
        }
    }

    #[test]
    fn missing_object_fails_closed() {
        let tmp = tempfile::tempdir().expect("临时目录");
        let root = tmp.path().join("repo");
        std::fs::create_dir_all(&root).expect("建目录");
        tree_fixture(&root);

        // 不存在的 oid：不得静默返回空内容
        let err = read_blobs(&root, &["0".repeat(40)]).expect_err("缺失对象必须失败");
        assert_eq!(err.code(), E_GIT_REPO_CORRUPT);
        assert!(err.detail().contains("不可读取"), "{}", err.detail());

        // 非法 oid：同上
        let err = read_blobs(&root, &["not-an-oid".to_string()]).expect_err("非法 oid 必须失败");
        assert_eq!(err.code(), E_GIT_REPO_CORRUPT);
    }

    #[test]
    fn unresolvable_spec_is_corrupt() {
        let tmp = tempfile::tempdir().expect("临时目录");
        let root = tmp.path().join("repo");
        std::fs::create_dir_all(&root).expect("建目录");
        tree_fixture(&root);

        let err = resolve_tree(&root, "no-such-ref").expect_err("未知 spec 必须失败");
        assert_eq!(err.code(), E_GIT_REPO_CORRUPT);
    }






}
