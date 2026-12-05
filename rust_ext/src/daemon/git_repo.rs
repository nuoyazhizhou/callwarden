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

use std::ffi::OsStr;
use std::fs;
use std::path::{Component, Path, PathBuf};

use sha2::{Digest, Sha256};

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

// ============================================
// CG-G4：提交遍历 / tree diff / 最后改动归属
// ============================================

/// 单文件变更状态（对齐 `git log --name-status -M` / `git diff --name-status -M`）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileChange {
    /// `A`（新增）/ `M`（修改）/ `D`（删除）/ `R`（重命名）
    pub status: String,
    /// 相对仓库根路径（`/` 分隔）；重命名时为**新**路径
    pub path: String,
    /// 重命名 / 复制的源路径（仅 `R` / `C`）
    pub old_path: Option<String>,
    /// 相似度百分比（0-100，仅 `R` / `C`；精确重命名恒 100）
    pub score: Option<u32>,
}

/// 一条提交记录（对齐 `git log --format=%H|%an|%ae|%at|%s --name-status`）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitRecord {
    /// 提交对象 id
    pub oid: String,
    /// 作者名
    pub author_name: String,
    /// 作者邮箱
    pub author_email: String,
    /// 作者时间（Unix 秒）
    pub author_time: i64,
    /// 主题（消息首行）
    pub subject: String,
    /// 相对首个父提交的文件变更（合并提交为空，对齐 git log 默认行为）
    pub changes: Vec<FileChange>,
}

/// 某路径最后一次改动的归属信息。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LastChange {
    /// 改动该路径的提交 id
    pub commit_oid: String,
    /// 作者名
    pub author_name: String,
    /// 作者邮箱
    pub author_email: String,
    /// 作者时间（Unix 秒）
    pub author_time: i64,
}

/// tree 条目索引：文件名 → (八进制模式值, 对象 id)。
type TreeEntries = std::collections::BTreeMap<String, (u32, gix::ObjectId)>;

/// 按 `git log` 默认顺序（提交时间倒序）遍历提交，并给出每个提交相对首个父提交的文件变更。
///
/// 语义对齐 `git log --format=%H|%an|%ae|%at|%s --name-status -n <max_commits>`：
/// - 合并提交**不输出**文件变更（git 默认不展开 merge diff）；
/// - 根提交的全部文件记为 `A`；
/// - 变更路径按完整路径升序（与 git tree 序等价）。
pub fn log_with_changes(
    path: &Path,
    rev: &str,
    max_commits: usize,
) -> Result<Vec<CommitRecord>, GitRepoError> {
    let repo = open(path)?;
    let head = resolve_commit_id(&repo, path, rev)?;
    let mut walk = repo
        .rev_walk([head])
        .sorting(gix::revision::walk::Sorting::ByCommitTime(
            gix::traverse::commit::simple::CommitTimeOrder::NewestFirst,
        ))
        .all()
        .map_err(|err| corrupt(path, format!("无法启动提交遍历: {err}")))?;

    let mut out = Vec::new();
    while out.len() < max_commits {
        let Some(item) = walk.next() else { break };
        let info = item.map_err(|err| corrupt(path, format!("提交遍历失败: {err}")))?;
        let commit = info
            .object()
            .map_err(|err| corrupt(path, format!("提交对象不可读取: {err}")))?;

        let author = commit
            .author()
            .map_err(|err| corrupt(path, format!("作者签名不可解析: {err}")))?;
        let tree = commit
            .tree_id()
            .map(|id| id.detach())
            .map_err(|err| corrupt(path, format!("tree id 不可解析: {err}")))?;
        let parents: Vec<gix::ObjectId> = commit.parent_ids().map(|id| id.detach()).collect();

        let changes = if parents.len() > 1 {
            Vec::new()
        } else {
            let old_tree = match parents.first() {
                Some(parent) => Some(commit_tree_id(&repo, path, *parent)?),
                None => None,
            };
            // CG-G6J：对齐 `git log --name-status -M` 的默认 rename 检测。
            let mut changes = tree_changes_with_rewrites(&repo, path, old_tree, tree)?;
            changes.sort_by(|a, b| a.path.cmp(&b.path));
            changes
        };

        out.push(CommitRecord {
            oid: commit.id().detach().to_string(),
            author_name: author.name.to_string(),
            author_email: author.email.to_string(),
            author_time: author_time_seconds(author.time),
            subject: subject_of(&commit),
            changes,
        });
    }
    Ok(out)
}

/// 每条给定路径「最后一次改动」的提交归属。
///
/// 语义对齐 `git log -1 --format=%H|%an|%ae|%at -- <path>`：
/// 从 HEAD 起按提交时间倒序遍历，路径在某提交上「相对所有父提交都不同」时即归属该提交
/// （即 git 的 TREESAME 规则，合并提交只要是 evil merge 也会被归属）。
pub fn last_change_per_path(
    path: &Path,
    rev: &str,
    paths: &[String],
) -> Result<std::collections::HashMap<String, LastChange>, GitRepoError> {
    let mut found = std::collections::HashMap::new();
    if paths.is_empty() {
        return Ok(found);
    }
    let wanted: std::collections::HashSet<&str> = paths.iter().map(|p| p.as_str()).collect();
    let repo = open(path)?;
    let head = resolve_commit_id(&repo, path, rev)?;
    let mut walk = repo
        .rev_walk([head])
        .sorting(gix::revision::walk::Sorting::ByCommitTime(
            gix::traverse::commit::simple::CommitTimeOrder::NewestFirst,
        ))
        .all()
        .map_err(|err| corrupt(path, format!("无法启动提交遍历: {err}")))?;

    while found.len() < wanted.len() {
        let Some(item) = walk.next() else { break };
        let info = item.map_err(|err| corrupt(path, format!("提交遍历失败: {err}")))?;
        let commit = info
            .object()
            .map_err(|err| corrupt(path, format!("提交对象不可读取: {err}")))?;
        let tree = commit
            .tree_id()
            .map(|id| id.detach())
            .map_err(|err| corrupt(path, format!("tree id 不可解析: {err}")))?;
        let parents: Vec<gix::ObjectId> = commit.parent_ids().map(|id| id.detach()).collect();

        let mut candidates: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        if parents.is_empty() {
            let mut changes = Vec::new();
            diff_trees(&repo, path, None, Some(tree), "", &mut changes)?;
            candidates.extend(changes.into_iter().map(|c| c.path));
        } else {
            let mut parent_trees = Vec::with_capacity(parents.len());
            for parent in &parents {
                parent_trees.push(commit_tree_id(&repo, path, *parent)?);
            }
            for parent_tree in &parent_trees {
                let mut changes = Vec::new();
                diff_trees(
                    &repo,
                    path,
                    Some(*parent_tree),
                    Some(tree),
                    "",
                    &mut changes,
                )?;
                candidates.extend(changes.into_iter().map(|c| c.path));
            }
            if parent_trees.len() > 1 {
                // 合并提交：只保留「相对所有父提交都不同」的路径（TREESAME 取反）
                candidates.retain(|rel| {
                    let current = entry_at(&repo, path, tree, rel);
                    parent_trees
                        .iter()
                        .all(|parent_tree| entry_at(&repo, path, *parent_tree, rel) != current)
                });
            }
        }

        let author = commit
            .author()
            .map_err(|err| corrupt(path, format!("作者签名不可解析: {err}")))?;
        for rel in candidates {
            if !wanted.contains(rel.as_str()) || found.contains_key(&rel) {
                continue;
            }
            found.insert(
                rel,
                LastChange {
                    commit_oid: commit.id().detach().to_string(),
                    author_name: author.name.to_string(),
                    author_email: author.email.to_string(),
                    author_time: author_time_seconds(author.time),
                },
            );
        }
    }
    Ok(found)
}

/// `git diff --name-only <base>...<head>` 语义：merge-base(base, head) → head 的变更路径。
///
/// 无 merge-base（不相交历史）时返回错误，由调用方按旧行为降级为空列表。
pub fn changed_paths_between(
    path: &Path,
    base: &str,
    head: &str,
) -> Result<Vec<String>, GitRepoError> {
    let repo = open(path)?;
    let base_id = resolve_commit_id(&repo, path, base)?;
    let head_id = resolve_commit_id(&repo, path, head)?;
    let merge_base = repo
        .merge_base(base_id, head_id)
        .map_err(|err| corrupt(path, format!("merge-base 计算失败: {err}")))?
        .map(|id| id.detach())
        .ok_or_else(|| corrupt(path, format!("{base} 与 {head} 没有共同祖先")))?;

    let old_tree = commit_tree_id(&repo, path, merge_base)?;
    let new_tree = commit_tree_id(&repo, path, head_id)?;
    let mut changes = Vec::new();
    diff_trees(
        &repo,
        path,
        Some(old_tree),
        Some(new_tree),
        "",
        &mut changes,
    )?;
    let mut paths: Vec<String> = changes.into_iter().map(|c| c.path).collect();
    paths.sort();
    paths.dedup();
    Ok(paths)
}

/// 一条提交日志记录（对齐 `git log --format=%H|%an|%ae|%at|%s`）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogEntry {
    /// 提交对象 id
    pub oid: String,
    /// 作者名
    pub author_name: String,
    /// 作者邮箱
    pub author_email: String,
    /// 作者时间（Unix 秒）
    pub author_time: i64,
    /// 主题（消息首行）
    pub subject: String,
}

/// 遍历提交历史（`git log [-n N] [-- <path>]` 语义）。
///
/// - 顺序：提交时间倒序（与 [`log_with_changes`] 一致）；
/// - `path_filter` 非空时按 TREESAME 规则过滤：只有该路径条目相对**任一**父提交
///   发生变化（模式或对象 id），或根提交包含该路径时才输出；
/// - `max_commits == usize::MAX` 表示不截断（供 `commit_count_for_path` 复用）。
pub fn commit_log(
    path: &Path,
    rev: &str,
    max_commits: usize,
    path_filter: Option<&str>,
) -> Result<Vec<LogEntry>, GitRepoError> {
    let repo = open(path)?;
    let head = resolve_commit_id(&repo, path, rev)?;
    let filter = path_filter.map(str::trim).filter(|rel| !rel.is_empty());
    let mut walk = repo
        .rev_walk([head])
        .sorting(gix::revision::walk::Sorting::ByCommitTime(
            gix::traverse::commit::simple::CommitTimeOrder::NewestFirst,
        ))
        .all()
        .map_err(|err| corrupt(path, format!("无法启动提交遍历: {err}")))?;

    let mut out = Vec::new();
    while out.len() < max_commits {
        let Some(item) = walk.next() else { break };
        let info = item.map_err(|err| corrupt(path, format!("提交遍历失败: {err}")))?;
        let commit = info
            .object()
            .map_err(|err| corrupt(path, format!("提交对象不可读取: {err}")))?;
        let tree = commit
            .tree_id()
            .map(|id| id.detach())
            .map_err(|err| corrupt(path, format!("tree id 不可解析: {err}")))?;
        if let Some(rel) = filter {
            let parents: Vec<gix::ObjectId> = commit.parent_ids().map(|id| id.detach()).collect();
            if !path_changed_at_commit(&repo, path, tree, &parents, rel)? {
                continue;
            }
        }
        let author = commit
            .author()
            .map_err(|err| corrupt(path, format!("作者签名不可解析: {err}")))?;
        out.push(LogEntry {
            oid: commit.id().detach().to_string(),
            author_name: author.name.to_string(),
            author_email: author.email.to_string(),
            author_time: author_time_seconds(author.time),
            subject: subject_of(&commit),
        });
    }
    Ok(out)
}

/// 某路径在提交历史中的出现次数（`git log --oneline -- <path>` 的行数）。
pub fn commit_count_for_path(
    path: &Path,
    rev: &str,
    rel_path: &str,
) -> Result<usize, GitRepoError> {
    Ok(commit_log(path, rev, usize::MAX, Some(rel_path))?.len())
}

/// merge-base 计算结果（`git merge-base` + `git merge-base --is-ancestor`）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergeBaseResult {
    /// 两提交的最近共同祖先；不相交历史为 `None`。
    pub merge_base: Option<String>,
    /// `base` 是否为 `head` 的祖先（等价 `git merge-base --is-ancestor base head`）。
    pub is_ancestor: bool,
}

/// 计算两提交的 merge-base 与祖先关系（只读，零子进程）。
pub fn merge_base_between(
    path: &Path,
    base: &str,
    head: &str,
) -> Result<MergeBaseResult, GitRepoError> {
    let repo = open(path)?;
    let base_id = resolve_commit_id(&repo, path, base)?;
    let head_id = resolve_commit_id(&repo, path, head)?;
    let merge_base = repo
        .merge_base(base_id, head_id)
        .map_err(|err| corrupt(path, format!("merge-base 计算失败: {err}")))?
        .map(|id| id.detach());
    Ok(MergeBaseResult {
        is_ancestor: merge_base == Some(base_id),
        merge_base: merge_base.map(|id| id.to_string()),
    })
}

/// 提交 tree 中路径条目相对任一父提交是否变化（TREESAME 取反）。
fn path_changed_at_commit(
    repo: &gix::Repository,
    path: &Path,
    tree: gix::ObjectId,
    parents: &[gix::ObjectId],
    rel: &str,
) -> Result<bool, GitRepoError> {
    let current = entry_at(repo, path, tree, rel);
    if parents.is_empty() {
        return Ok(current.is_some());
    }
    for parent in parents {
        let parent_tree = commit_tree_id(repo, path, *parent)?;
        if entry_at(repo, path, parent_tree, rel) != current {
            return Ok(true);
        }
    }
    Ok(false)
}

/// 单文件行数统计（`git show --numstat` 的一行）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NumStat {
    /// 相对仓库根路径（`/` 分隔）
    pub path: String,
    /// `A`（新增）/ `M`（修改）/ `D`（删除）
    pub status: String,
    /// 新增行数（二进制文件记 0）
    pub added: u64,
    /// 删除行数（二进制文件记 0）
    pub deleted: u64,
    /// 是否二进制文件（git numstat 输出 `-`）
    pub binary: bool,
}

/// 计算提交相对首父的逐文件行数统计（`git show --numstat --format=` 语义）。
///
/// 与 git 默认输出对齐：
/// - 合并提交按**首父**计算（git 2.4x 的 `show --numstat` 默认输出首父差异）；
/// - 根提交相对空树，全部记新增；
/// - 二进制（前 8000 字节含 NUL）记 `binary = true`、added/deleted = 0。
pub fn commit_numstat(path: &Path, commit: &str) -> Result<Vec<NumStat>, GitRepoError> {
    let repo = open(path)?;
    let id = resolve_commit_id(&repo, path, commit)?;
    let (tree, parent_tree) = commit_and_parent_trees(&repo, path, id)?;
    let mut changes = Vec::new();
    diff_trees(&repo, path, parent_tree, Some(tree), "", &mut changes)?;
    let mut out = Vec::with_capacity(changes.len());
    for change in changes {
        let old_oid = parent_tree
            .and_then(|tree| entry_at(&repo, path, tree, &change.path))
            .map(|(_, oid)| oid);
        let new_oid = entry_at(&repo, path, tree, &change.path).map(|(_, oid)| oid);
        let old_bytes = blob_bytes(&repo, path, old_oid)?;
        let new_bytes = blob_bytes(&repo, path, new_oid)?;
        let binary = looks_binary(&old_bytes) || looks_binary(&new_bytes);
        let (added, deleted) = if binary {
            (0, 0)
        } else {
            line_counts(&old_bytes, &new_bytes)
        };
        out.push(NumStat {
            path: change.path,
            status: change.status,
            added,
            deleted,
            binary,
        });
    }
    Ok(out)
}

/// 单文件相对首父的新侧改动行区间（1-based 闭区间）。
///
/// 对齐 `git show -U0 --format= <commit> -- <path>` 中的 `+` 行号（合并提交按首父）；
/// 二进制文件返回空。
pub fn changed_line_ranges(
    path: &Path,
    commit: &str,
    rel_path: &str,
) -> Result<Vec<(u32, u32)>, GitRepoError> {
    let rel = rel_path.trim();
    if rel.is_empty() {
        return Ok(Vec::new());
    }
    let repo = open(path)?;
    let id = resolve_commit_id(&repo, path, commit)?;
    let (tree, parent_tree) = commit_and_parent_trees(&repo, path, id)?;
    let old_oid = parent_tree
        .and_then(|tree| entry_at(&repo, path, tree, rel))
        .map(|(_, oid)| oid);
    let new_oid = entry_at(&repo, path, tree, rel).map(|(_, oid)| oid);
    let old_bytes = blob_bytes(&repo, path, old_oid)?;
    let new_bytes = blob_bytes(&repo, path, new_oid)?;
    if looks_binary(&old_bytes) || looks_binary(&new_bytes) {
        return Ok(Vec::new());
    }
    Ok(line_ranges(&old_bytes, &new_bytes))
}

// ============================================
// CG-G6F：name-status / 工作区 diff 清单 / 单文件 diff（全进程内）
// ============================================

/// `git.name_status` 的单文件条目（CG-G6I：rename 增强）。
///
/// 与 [`FileChange`] 同构（`status` / `path` / `old_path` / `score`），
/// 作为 RPC 契约的语义别名，避免两处映射重复实现。
pub type NameStatusEntry = FileChange;

/// 两棵 tree 的带 rewrite tracking diff（`None` 表示空树）。
///
/// 与 [`name_status_between`] 共用同一套 `ChangeDetached` 映射：
///
/// - `R` / `C` 携带 `old_path` 与 `score`（精确重命名恒 100）；
/// - 目录级 `Rewrite` 过滤，只保留 blob 叶子（git `--name-status` 同样只列文件）；
/// - 结果未排序，由调用方按自身口径排序。
fn tree_changes_with_rewrites(
    repo: &gix::Repository,
    path: &Path,
    old_tree_id: Option<gix::ObjectId>,
    new_tree_id: gix::ObjectId,
) -> Result<Vec<FileChange>, GitRepoError> {
    let old_tree = match old_tree_id {
        Some(id) => Some(
            repo.find_tree(id)
                .map_err(|err| corrupt(path, format!("tree {id} 不可读取: {err}")))?,
        ),
        None => None,
    };
    let new_tree = repo
        .find_tree(new_tree_id)
        .map_err(|err| corrupt(path, format!("tree {new_tree_id} 不可读取: {err}")))?;

    // git 默认：similarity 50% / limit 1000 / 不检测 copy / 不跟踪空文件。
    let options = gix::diff::Options::default().with_rewrites(Some(gix::diff::Rewrites::default()));
    let changes = repo
        .diff_tree_to_tree(old_tree.as_ref(), Some(&new_tree), Some(options))
        .map_err(|err| corrupt(path, format!("tree diff 失败: {err}")))?;

    let mut entries = Vec::with_capacity(changes.len());
    for change in changes {
        use gix::object::tree::diff::ChangeDetached;
        let entry = match change {
            ChangeDetached::Addition {
                entry_mode,
                location,
                ..
            } => {
                // 目录重命名会额外产出一条 tree 级 Rewrite；git 只列 blob 叶子。
                if entry_mode.is_tree() {
                    continue;
                }
                FileChange {
                    status: "A".to_string(),
                    path: location_to_string(&location),
                    old_path: None,
                    score: None,
                }
            }
            ChangeDetached::Deletion {
                entry_mode,
                location,
                ..
            } => {
                if entry_mode.is_tree() {
                    continue;
                }
                FileChange {
                    status: "D".to_string(),
                    path: location_to_string(&location),
                    old_path: None,
                    score: None,
                }
            }
            ChangeDetached::Modification {
                entry_mode,
                location,
                ..
            } => {
                if entry_mode.is_tree() {
                    continue;
                }
                FileChange {
                    status: "M".to_string(),
                    path: location_to_string(&location),
                    old_path: None,
                    score: None,
                }
            }
            ChangeDetached::Rewrite {
                source_location,
                entry_mode,
                location,
                copy,
                diff,
                ..
            } => {
                if entry_mode.is_tree() {
                    continue;
                }
                // 精确重命名（oid 相同）时 gix 不计算行统计，按 git 口径记 R100。
                let score = diff
                    .map(|stats| (stats.similarity * 100.0).round().clamp(0.0, 100.0) as u32)
                    .unwrap_or(100);
                FileChange {
                    status: if copy { "C" } else { "R" }.to_string(),
                    path: location_to_string(&location),
                    old_path: Some(location_to_string(&source_location)),
                    score: Some(score),
                }
            }
        };
        if entry.path.is_empty() {
            continue;
        }
        entries.push(entry);
    }
    Ok(entries)
}

/// `git.name_status` 语义：两棵提交树**直接** diff（非 merge-base），启用 rename 检测。
///
/// 对齐 `git diff --name-status` 的默认行为（`diff.renames = true`）：
///
/// - 相似度阈值 50%（[`gix::diff::Rewrites`] 默认值，与 `git -M` 默认一致）；
/// - rename limit 1000（git 默认 `diff.renameLimit`）；
/// - 不检测 copy（git 默认不开启）；
/// - 精确重命名（blob oid 相同）恒为 `R100`；
/// - 目录重命名不单独成行（git 同样只列 blob 叶子），叶子逐条以 `R` 给出。
///
/// 相似度分值来自 gix 的 rewrite tracker（与 git 的分值算法不完全一致，仅保证
/// 阈值语义与精确重命名一致），已在 CG-G6I / CG-G6J 证据中披露。
/// 结果按新侧路径升序，保证同一输入多次调用字节稳定。
pub fn name_status_between(
    path: &Path,
    base: &str,
    head: &str,
) -> Result<Vec<NameStatusEntry>, GitRepoError> {
    let repo = open(path)?;
    let base_tree_id = commit_tree_id(&repo, path, resolve_commit_id(&repo, path, base)?)?;
    let head_tree_id = commit_tree_id(&repo, path, resolve_commit_id(&repo, path, head)?)?;
    let mut entries = tree_changes_with_rewrites(&repo, path, Some(base_tree_id), head_tree_id)?;
    entries.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(entries)
}

/// `BString` 仓库相对路径 → `String`（非 UTF-8 字节宽松替换，与 status/diff 路径口径一致）。
fn location_to_string(location: &gix::bstr::BString) -> String {
    String::from_utf8_lossy(location.as_ref()).into_owned()
}

/// 重命名相似度阈值（与 `git -M` 默认 50% / gix `Rewrites::default()` 一致）。
const RENAME_THRESHOLD: u32 = 50;

/// 相似度候选对数上限（与 git 默认 `diff.renameLimit = 1000` 一致）。
const RENAME_LIMIT: usize = 1000;

/// 行级相似度（0-100），复刻 gix rewrite tracker 口径：
/// `(old_len - removed_bytes) / max(old_len, new_len)`。
///
/// `removed_bytes` 是行 diff 删除侧 token 的字节数；分词与算法
/// （按 `\n` 切行 + Histogram）与 gix 默认 blob diff 一致。
/// 任一侧为空（或仅含空内容）时返回 `None`：git 默认 `track_empty = false`，
/// 空文件不参与重命名检测。
fn line_similarity(old: &[u8], new: &[u8]) -> Option<u32> {
    if old.is_empty() || new.is_empty() {
        return None;
    }
    let denominator = old.len().max(new.len());
    if denominator == 0 {
        return None;
    }
    let input = gix_imara_diff::InternedInput::new(old, new);
    let diff = gix_imara_diff::Diff::compute(gix_imara_diff::Algorithm::Histogram, &input);
    let removed_bytes: usize = diff
        .hunks()
        .map(|hunk| {
            input.before[hunk.before.start as usize..hunk.before.end as usize]
                .iter()
                .map(|token| input.interner[*token].len())
                .sum::<usize>()
        })
        .sum();
    let similarity = old.len().saturating_sub(removed_bytes) as f64 / denominator as f64;
    Some((similarity * 100.0).round().clamp(0.0, 100.0) as u32)
}

/// `git.worktree_diff` 的单文件条目。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorktreeDiffEntry {
    /// 相对仓库根路径（`/` 分隔；重命名时为新路径）
    pub path: String,
    /// `A`（新增）/ `M`（修改）/ `D`（删除）/ `R`（重命名，CG-G6I）
    pub status: String,
    /// base 树中该路径的 blob oid；新增文件为 `None`
    pub old_oid: Option<String>,
    /// 工作树文件内容的 sha256（十六进制）；删除文件为 `None`
    pub new_sha256: Option<String>,
    /// 任一侧内容含 NUL（前 8000 字节）
    pub binary: bool,
    /// 重命名源路径（仅 `R`）
    pub old_path: Option<String>,
    /// 重命名相似度百分比（仅 `R`；精确重命名恒 100，CG-G6J）
    pub score: Option<u32>,
}

/// `git.worktree_diff` 的结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorktreeDiff {
    /// 解析后的 base 提交 id
    pub base: String,
    /// 按路径升序的变更条目（纯 untracked 已排除）
    pub entries: Vec<WorktreeDiffEntry>,
    /// 条目清单指纹（`sha256:<hex64>`），固定键序紧凑 JSON 的 sha256
    pub hash: String,
}

/// 工作区相对 base 提交的变更清单（语义对齐 `git diff HEAD --name-status`）。
///
/// - 只覆盖**已跟踪**文件：`git status` 的纯 untracked 条目被排除；
/// - staged（index vs base）与 unstaged（worktree vs index）变更都覆盖，
///   同一路径的暂存 + 未暂存改动合并为一条（`gix status` 的合并语义）；
/// CG-G6I：已跟踪的**精确重命名**（删除项与新增项内容完全一致，如 `git mv`）
/// 合并为一条 `R100` 并给出 `old_path`；CG-G6J：精确配对之后对剩余 `D`/`A`
/// 候选用行级相似度（阈值 50%、空文件/二进制跳过、候选对数 > 1000 时跳过）
/// 做相似重命名配对，`score` 给出 gix 同族口径的分值；纯工作树 mv（新路径仍是
/// untracked）不参与配对，与 `git diff HEAD` 一致；
/// - `hash` 由按路径排序后的 `[{path,status,old_oid,new_sha256}]`（固定键序紧凑
///   JSON）做 sha256 得到，连续两次调用同值，内容变更即变值；重命名条目额外
///   携带 `old_path` 键（非重命名条目的序列化字节与 CG-G6F 完全一致）；
///   `score` 只作信息字段，不进入指纹。
pub fn worktree_diff(path: &Path, base: Option<&str>) -> Result<WorktreeDiff, GitRepoError> {
    let repo = open(path)?;
    let work_dir = repo.workdir().map(Path::to_path_buf).ok_or_else(|| {
        GitRepoError::Corrupt {
            path: path.to_path_buf(),
            detail: "不是 git 工作树（bare 仓库）".to_string(),
        }
    })?;
    let base_rev = base
        .map(str::trim)
        .filter(|rev| !rev.is_empty())
        .unwrap_or("HEAD");
    let base_id = resolve_commit_id(&repo, path, base_rev)?;
    let base_tree = commit_tree_id(&repo, path, base_id)?;

    let statuses = crate::daemon::graph_store::overlay::worktree_status(path)
        .map_err(|err| corrupt(path, format!("gix status 失败: {}", err.message)))?;

    // 内容字节仅用于配重命名，不进入 RPC 契约。
    let mut pending: Vec<(WorktreeDiffEntry, Vec<u8>, Option<Vec<u8>>)> = Vec::new();
    for status in statuses {
        if status.untracked {
            // `git diff HEAD` 不包含纯 untracked 文件。
            continue;
        }
        let rel = normalize_repo_rel_path(&status.rel_path)?;
        let old_oid = entry_at(&repo, path, base_tree, &rel).map(|(_, oid)| oid);
        let worktree_bytes = worktree_file_bytes(&work_dir, path, &rel)?;
        let (status_code, new_sha256, new_bytes) = match worktree_bytes {
            Some(bytes) => {
                let code = if old_oid.is_none() { "A" } else { "M" };
                let sha = sha256_hex(&bytes);
                (code, Some(sha), Some(bytes))
            }
            None => ("D", None, None),
        };
        let old_bytes = blob_bytes(&repo, path, old_oid)?;
        let binary = looks_binary(&old_bytes)
            || new_bytes.as_deref().map(looks_binary).unwrap_or(false);
        pending.push((
            WorktreeDiffEntry {
                path: rel,
                status: status_code.to_string(),
                old_oid: old_oid.map(|oid| oid.to_string()),
                new_sha256,
                binary,
                old_path: None,
                score: None,
            },
            old_bytes,
            new_bytes,
        ));
    }

    // CG-G6I：精确重命名配对（内容完全一致）。按条目顺序（路径升序）贪心匹配，
    // 同一输入结果确定；空文件与 git 默认一致不参与重命名检测。
    let mut consumed = vec![false; pending.len()];
    for del_idx in 0..pending.len() {
        if consumed[del_idx] || pending[del_idx].0.status != "D" {
            continue;
        }
        let old_bytes = &pending[del_idx].1;
        if old_bytes.is_empty() {
            continue;
        }
        let Some(add_idx) = (0..pending.len()).find(|&idx| {
            !consumed[idx]
                && pending[idx].0.status == "A"
                && pending[idx].2.as_deref() == Some(old_bytes.as_slice())
        }) else {
            continue;
        };
        consumed[del_idx] = true;
        consumed[add_idx] = true;
        let new_path = pending[add_idx].0.path.clone();
        let new_sha256 = pending[add_idx].0.new_sha256.clone();
        let new_binary = pending[add_idx].0.binary;
        let old_path = pending[del_idx].0.path.clone();
        let entry = &mut pending[del_idx].0;
        entry.path = new_path;
        entry.status = "R".to_string();
        entry.old_path = Some(old_path);
        entry.score = Some(100);
        entry.new_sha256 = new_sha256;
        entry.binary = entry.binary || new_binary;
    }

    // CG-G6J：相似重命名配对（已暂存且内容有改动的重命名，如 `git mv` + edit + add）。
    // 口径与 gix rewrite tracker 一致：(old_len - removed_bytes) / max(old_len, new_len)，
    // 阈值 50%；空文件 / 二进制候选跳过；候选对数超过 git 默认 renameLimit(1000) 时
    // 整体跳过（与 git 超限退化为 D+A 的行为一致）。全局按分值降序贪心，同分按
    // (新路径, 旧路径) 升序，保证同一输入结果确定。
    let del_candidates: Vec<usize> = (0..pending.len())
        .filter(|&idx| !consumed[idx] && pending[idx].0.status == "D")
        .collect();
    let add_candidates: Vec<usize> = (0..pending.len())
        .filter(|&idx| !consumed[idx] && pending[idx].0.status == "A")
        .collect();
    if !del_candidates.is_empty()
        && !add_candidates.is_empty()
        && del_candidates.len() * add_candidates.len() <= RENAME_LIMIT
    {
        let mut matches: Vec<(u32, usize, usize)> = Vec::new();
        for &add_idx in &add_candidates {
            if pending[add_idx].0.binary {
                continue;
            }
            let Some(new_bytes) = pending[add_idx].2.as_deref() else {
                continue;
            };
            for &del_idx in &del_candidates {
                if pending[del_idx].0.binary {
                    continue;
                }
                if let Some(score) = line_similarity(&pending[del_idx].1, new_bytes) {
                    if score >= RENAME_THRESHOLD {
                        matches.push((score, del_idx, add_idx));
                    }
                }
            }
        }
        matches.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| pending[a.2].0.path.cmp(&pending[b.2].0.path))
                .then_with(|| pending[a.1].0.path.cmp(&pending[b.1].0.path))
        });
        for (score, del_idx, add_idx) in matches {
            if consumed[del_idx] || consumed[add_idx] {
                continue;
            }
            consumed[del_idx] = true;
            consumed[add_idx] = true;
            let new_path = pending[add_idx].0.path.clone();
            let new_sha256 = pending[add_idx].0.new_sha256.clone();
            let new_binary = pending[add_idx].0.binary;
            let old_path = pending[del_idx].0.path.clone();
            let entry = &mut pending[del_idx].0;
            entry.path = new_path;
            entry.status = "R".to_string();
            entry.old_path = Some(old_path);
            entry.score = Some(score);
            entry.new_sha256 = new_sha256;
            entry.binary = entry.binary || new_binary;
        }
    }

    let mut entries: Vec<WorktreeDiffEntry> = Vec::new();
    for (idx, (entry, _, _)) in pending.into_iter().enumerate() {
        if consumed[idx] && entry.status == "A" {
            // 已被合并为 R 的新增项不再单独成行。
            continue;
        }
        entries.push(entry);
    }
    entries.sort_by(|a, b| a.path.cmp(&b.path));

    // 指纹口径：固定键序 + 紧凑 JSON（serde_json 开 preserve_order），无多余空白。
    let rows: Vec<serde_json::Value> = entries
        .iter()
        .map(|entry| {
            let mut row = serde_json::json!({
                "path": entry.path,
                "status": entry.status,
                "old_oid": entry.old_oid,
                "new_sha256": entry.new_sha256,
            });
            // 仅重命名条目追加 old_path，避免非重命名状态的指纹口径变化。
            if let Some(old_path) = &entry.old_path {
                row["old_path"] = serde_json::Value::String(old_path.clone());
            }
            row
        })
        .collect();
    let payload = serde_json::to_string(&serde_json::Value::Array(rows))
        .map_err(|err| corrupt(path, format!("diff 清单序列化失败: {err}")))?;
    let hash = format!("sha256:{}", sha256_hex(payload.as_bytes()));

    Ok(WorktreeDiff {
        base: base_id.to_string(),
        entries,
        hash,
    })
}

/// `git.file_diff` 的结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileDiff {
    /// 相对仓库根路径（`/` 分隔；重命名时为新路径）
    pub path: String,
    /// 重命名源路径（调用方显式传入 old_path 且 mode 非 untracked 时非空）
    pub old_path: Option<String>,
    /// 请求的 mode
    pub mode: String,
    /// `A`（新增）/ `M`（修改）/ `D`（删除）
    pub status: String,
    /// 统一 diff 文本（二进制文件为空串）
    pub diff: String,
    /// 是否因 `max_chars` 截断
    pub truncated: bool,
    /// 任一侧内容含 NUL（前 8000 字节）
    pub binary: bool,
}

/// 单文件统一 diff（`commit_range` / `worktree` / `untracked` 三种模式）。
///
/// - `commit_range`：old = base 树 blob，new = head 树 blob；
/// - `worktree`：old = base 树 blob，new = 工作树文件字节（文件不存在视为删除）；
/// - `untracked`：old 为空，new = 工作树文件字节。
///
/// CG-G6I：`old_path` 非空时 old 侧从该路径取内容（重命名 diff 的 old→new），
/// 未提供时 old 侧与 `rel_path` 相同；`untracked` 模式忽略 `old_path`。
///
/// 返回 `Ok(None)` 表示该路径在两种来源中都不存在（调用方按契约报错或返回空结果）。
/// 文本格式与 `git diff` 语义等价（非逐字节一致）：`diff --git` 头 + `---`/`+++`
/// + `@@ -a,b +c,d @@` hunk（1-based 行号）+ `-`/`+`/空格 行。
pub fn file_diff(
    path: &Path,
    mode: &str,
    base: Option<&str>,
    head: &str,
    rel_path: &str,
    old_path: Option<&str>,
    context: u32,
    max_chars: usize,
) -> Result<Option<FileDiff>, GitRepoError> {
    let rel = normalize_repo_rel_path(rel_path)?;
    // 重命名 diff 的 old 侧路径（未提供时回落到同一路径）。
    let old_rel = match old_path.map(str::trim).filter(|value| !value.is_empty()) {
        Some(raw) => Some(normalize_repo_rel_path(raw)?),
        None => None,
    };
    let old_rel_for_content = old_rel.as_deref().unwrap_or(&rel);
    let repo = open(path)?;

    let (old_bytes, new_bytes) = match mode {
        "commit_range" => {
            let base_rev = base
                .map(str::trim)
                .filter(|rev| !rev.is_empty())
                .ok_or_else(|| corrupt(path, "commit_range 模式必须提供 base".to_string()))?;
            let base_tree =
                commit_tree_id(&repo, path, resolve_commit_id(&repo, path, base_rev)?)?;
            let head_rev = if head.trim().is_empty() { "HEAD" } else { head };
            let head_tree =
                commit_tree_id(&repo, path, resolve_commit_id(&repo, path, head_rev)?)?;
            let old = entry_at(&repo, path, base_tree, old_rel_for_content)
                .map(|(_, oid)| blob_bytes(&repo, path, Some(oid)))
                .transpose()?;
            let new = entry_at(&repo, path, head_tree, &rel)
                .map(|(_, oid)| blob_bytes(&repo, path, Some(oid)))
                .transpose()?;
            if old.is_none() && new.is_none() {
                return Ok(None);
            }
            (old, new)
        }
        "worktree" => {
            let work_dir = repo.workdir().map(Path::to_path_buf).ok_or_else(|| {
                GitRepoError::Corrupt {
                    path: path.to_path_buf(),
                    detail: "不是 git 工作树（bare 仓库）".to_string(),
                }
            })?;
            let base_rev = base
                .map(str::trim)
                .filter(|rev| !rev.is_empty())
                .unwrap_or("HEAD");
            let base_tree =
                commit_tree_id(&repo, path, resolve_commit_id(&repo, path, base_rev)?)?;
            let old = entry_at(&repo, path, base_tree, old_rel_for_content)
                .map(|(_, oid)| blob_bytes(&repo, path, Some(oid)))
                .transpose()?;
            let new = worktree_file_bytes(&work_dir, path, &rel)?;
            if old.is_none() && new.is_none() {
                return Ok(None);
            }
            (old, new)
        }
        "untracked" => {
            let work_dir = repo.workdir().map(Path::to_path_buf).ok_or_else(|| {
                GitRepoError::Corrupt {
                    path: path.to_path_buf(),
                    detail: "不是 git 工作树（bare 仓库）".to_string(),
                }
            })?;
            let new = worktree_file_bytes(&work_dir, path, &rel)?;
            if new.is_none() {
                return Ok(None);
            }
            (None, new)
        }
        other => {
            return Err(corrupt(
                path,
                format!("不支持的 diff mode: {other}（仅 commit_range/worktree/untracked）"),
            ))
        }
    };

    let status = match (&old_bytes, &new_bytes) {
        (None, Some(_)) => "A",
        (Some(_), None) => "D",
        _ => "M",
    };
    let old_slice = old_bytes.as_deref().unwrap_or(&[]);
    let new_slice = new_bytes.as_deref().unwrap_or(&[]);
    let binary = looks_binary(old_slice) || looks_binary(new_slice);

    let text = if binary {
        // 契约：二进制文件 diff 返回空串。
        String::new()
    } else {
        // 重命名 diff 的 header old 侧使用 old_path（未提供时与 rel 相同）。
        let header_old = old_rel.as_deref().unwrap_or(&rel);
        let mut text = if header_old == rel {
            format!("diff --git a/{rel} b/{rel}\n")
        } else {
            format!("diff --git a/{header_old} b/{rel}\n")
        };
        match status {
            "A" => text.push_str(&format!("--- /dev/null\n+++ b/{rel}\n")),
            "D" => text.push_str(&format!("--- a/{header_old}\n+++ /dev/null\n")),
            _ => text.push_str(&format!("--- a/{header_old}\n+++ b/{rel}\n")),
        }
        text.push_str(&unified_diff_hunks(old_slice, new_slice, context));
        text
    };
    let (diff, truncated) = truncate_chars(text, max_chars);

    // untracked 模式语义上没有 old 侧，忽略调用方传入的 old_path。
    let result_old_path = if mode == "untracked" { None } else { old_rel };

    Ok(Some(FileDiff {
        path: rel,
        old_path: result_old_path,
        mode: mode.to_string(),
        status: status.to_string(),
        diff,
        truncated,
        binary,
    }))
}

/// 校验并规范化仓库内相对路径：拒绝空白 / 绝对路径 / UNC / 盘符 / `.` / `..`。
///
/// 通过后统一用 `/` 分隔；调用方（handler）可把错误映射为 `invalid_params`。
pub fn normalize_repo_rel_path(rel: &str) -> Result<String, GitRepoError> {
    let trimmed = rel.trim();
    let invalid = |detail: &str| GitRepoError::NotFound {
        path: PathBuf::from(rel),
        detail: detail.to_string(),
    };
    if trimmed.is_empty() {
        return Err(invalid("路径为空"));
    }
    if trimmed.starts_with('/') || trimmed.starts_with('\\') {
        return Err(invalid("绝对路径或 UNC 路径不被接受"));
    }
    if trimmed.contains(':') {
        return Err(invalid("盘符或 NTFS 备用数据流路径不被接受"));
    }
    let mut parts = Vec::new();
    for part in trimmed.split(['/', '\\']) {
        if part.is_empty() || part == "." || part == ".." {
            return Err(invalid("路径包含空段 / `.` / `..`"));
        }
        parts.push(part);
    }
    Ok(parts.join("/"))
}

/// 读取工作树内相对路径的文件字节；文件不存在返回 `None`。
///
/// 安全约束：路径逐段拼接在 canonicalize 后的工作树根内，符号链接解析后仍须位于
/// 仓库根内，否则 fail-closed（防路径逃逸）。
fn worktree_file_bytes(
    work_dir: &Path,
    path: &Path,
    rel: &str,
) -> Result<Option<Vec<u8>>, GitRepoError> {
    let root = work_dir
        .canonicalize()
        .map_err(|err| corrupt(path, format!("工作树根不可解析: {err}")))?;
    let mut candidate = root.clone();
    for part in rel.split('/') {
        candidate.push(part);
    }
    match fs::symlink_metadata(&candidate) {
        Ok(meta) => {
            if meta.is_dir() {
                return Err(corrupt(path, format!("路径是目录而非文件: {rel}")));
            }
            let resolved = candidate.canonicalize().map_err(|err| {
                corrupt(path, format!("路径无法解析为真实文件: {rel}: {err}"))
            })?;
            if !resolved.starts_with(&root) {
                return Err(corrupt(path, format!("路径逃逸仓库根: {rel}")));
            }
            fs::read(&resolved)
                .map(Some)
                .map_err(|err| corrupt(path, format!("工作树文件不可读取: {rel}: {err}")))
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(corrupt(
            path,
            format!("工作树文件元数据不可读取: {rel}: {err}"),
        )),
    }
}

/// 文件 / 字符串内容的 sha256（小写十六进制）。
fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    format!("{:x}", hasher.finalize())
}

/// 按字符数截断（不切断 UTF-8 边界），返回 (文本, 是否截断)。
fn truncate_chars(text: String, max_chars: usize) -> (String, bool) {
    if text.chars().count() <= max_chars {
        return (text, false);
    }
    (text.chars().take(max_chars).collect(), true)
}

/// 用 `gix_imara_diff`（Myers，与 git 默认算法一致）输出 `@@` hunk 文本。
///
/// 只输出 hunk 部分（不含 `diff --git` / `---` / `+++` 头）；行号 1-based，
/// 长度为 0 的一侧按 git 习惯输出起始行本身（如新增文件的 `-0,0`）。
fn unified_diff_hunks(old: &[u8], new: &[u8], context: u32) -> String {
    let input = gix_imara_diff::InternedInput::new(old, new);
    let diff = gix_imara_diff::Diff::compute(gix_imara_diff::Algorithm::Myers, &input);
    let hunks: Vec<gix_imara_diff::Hunk> = diff.hunks().collect();
    if hunks.is_empty() {
        return String::new();
    }
    let before_len = input.before.len() as u32;
    let after_len = input.after.len() as u32;
    let ctx = context;

    let mut out = String::new();
    let mut idx = 0usize;
    while idx < hunks.len() {
        // 相邻 hunk 的上下文区间相接时合并为同一 hunk（与 git 行为一致）。
        let mut end = idx + 1;
        while end < hunks.len()
            && hunks[end].before.start
                <= hunks[end - 1].before.end.saturating_add(ctx.saturating_mul(2))
        {
            end += 1;
        }
        let start_before = hunks[idx].before.start.saturating_sub(ctx);
        let start_after = hunks[idx].after.start.saturating_sub(ctx);
        let end_before = (hunks[end - 1].before.end + ctx).min(before_len);
        let end_after = (hunks[end - 1].after.end + ctx).min(after_len);
        out.push_str(&hunk_header(
            start_before,
            end_before.saturating_sub(start_before),
            start_after,
            end_after.saturating_sub(start_after),
        ));
        let mut before_pos = start_before;
        for hunk in &hunks[idx..end] {
            while before_pos < hunk.before.start {
                push_diff_line(&mut out, ' ', input.interner[input.before[before_pos as usize]]);
                before_pos += 1;
            }
            for token in &input.before[hunk.before.start as usize..hunk.before.end as usize] {
                push_diff_line(&mut out, '-', input.interner[*token]);
            }
            for token in &input.after[hunk.after.start as usize..hunk.after.end as usize] {
                push_diff_line(&mut out, '+', input.interner[*token]);
            }
            before_pos = hunk.before.end;
        }
        while before_pos < end_before {
            push_diff_line(&mut out, ' ', input.interner[input.before[before_pos as usize]]);
            before_pos += 1;
        }
        idx = end;
    }
    out
}

/// `@@ -a,b +c,d @@` 头（1-based；长度为 0 时按 git 口径输出起始行本身）。
fn hunk_header(
    start_before: u32,
    len_before: u32,
    start_after: u32,
    len_after: u32,
) -> String {
    let before_line = if len_before == 0 {
        start_before
    } else {
        start_before + 1
    };
    let after_line = if len_after == 0 {
        start_after
    } else {
        start_after + 1
    };
    format!("@@ -{before_line},{len_before} +{after_line},{len_after} @@\n")
}

/// 追加一行 `前缀 + 原始行`；原始行缺少行尾换行时补齐。
fn push_diff_line(out: &mut String, prefix: char, line: &[u8]) {
    out.push(prefix);
    out.push_str(&String::from_utf8_lossy(line));
    if !line.ends_with(b"\n") {
        out.push('\n');
    }
}

/// 提交 tree 与首父 tree（根提交首父为 `None`；合并提交取首父）。
fn commit_and_parent_trees(
    repo: &gix::Repository,
    path: &Path,
    id: gix::ObjectId,
) -> Result<(gix::ObjectId, Option<gix::ObjectId>), GitRepoError> {
    let object = repo
        .find_object(id)
        .map_err(|err| corrupt(path, format!("提交 {id} 不可读取: {err}")))?;
    let commit = object
        .try_into_commit()
        .map_err(|err| corrupt(path, format!("{id} 不是提交对象: {err}")))?;
    let tree = commit
        .tree_id()
        .map(|tree| tree.detach())
        .map_err(|err| corrupt(path, format!("提交 {id} 的 tree 不可解析: {err}")))?;
    let parent_tree = match commit.parent_ids().next() {
        Some(parent) => Some(commit_tree_id(repo, path, parent.detach())?),
        None => None,
    };
    Ok((tree, parent_tree))
}

/// 读取 blob 内容（`None` 视为空内容）。
fn blob_bytes(
    repo: &gix::Repository,
    path: &Path,
    oid: Option<gix::ObjectId>,
) -> Result<Vec<u8>, GitRepoError> {
    let Some(oid) = oid else {
        return Ok(Vec::new());
    };
    let object = repo
        .find_object(oid)
        .map_err(|err| corrupt(path, format!("对象 {oid} 不可读取: {err}")))?;
    let blob = object
        .try_into_blob()
        .map_err(|err| corrupt(path, format!("{oid} 不是 blob 对象: {err}")))?;
    Ok(blob.data.clone())
}

/// git 风格二进制判定：前 8000 字节含 NUL。
fn looks_binary(bytes: &[u8]) -> bool {
    bytes.iter().take(8000).any(|byte| *byte == 0)
}

/// 行级 diff（默认 Myers，对齐 git 默认 `--diff-algorithm=myers`）。
fn line_diff(old: &[u8], new: &[u8]) -> gix_imara_diff::Diff {
    let input = gix_imara_diff::InternedInput::new(old, new);
    gix_imara_diff::Diff::compute(gix_imara_diff::Algorithm::Myers, &input)
}

/// 新增/删除行数（numstat 口径）。
fn line_counts(old: &[u8], new: &[u8]) -> (u64, u64) {
    let diff = line_diff(old, new);
    let mut added = 0_u64;
    let mut deleted = 0_u64;
    for hunk in diff.hunks() {
        added += hunk.after.len() as u64;
        deleted += hunk.before.len() as u64;
    }
    (added, deleted)
}

/// 新侧新增行区间（1-based 闭区间）。
fn line_ranges(old: &[u8], new: &[u8]) -> Vec<(u32, u32)> {
    let diff = line_diff(old, new);
    let mut ranges = Vec::new();
    for hunk in diff.hunks() {
        if hunk.after.is_empty() {
            continue;
        }
        ranges.push((hunk.after.start + 1, hunk.after.end));
    }
    ranges
}

/// 打开仓库并把任意 rev 解析为提交对象 id（`^{commit}` 剥离 tag）。
fn resolve_commit_id(
    repo: &gix::Repository,
    path: &Path,
    rev: &str,
) -> Result<gix::ObjectId, GitRepoError> {
    repo.rev_parse_single(format!("{rev}^{{commit}}").as_str())
        .map(|id| id.detach())
        .map_err(|err| corrupt(path, format!("无法解析 {rev}^{{commit}}: {err}")))
}

/// 提交对应的 tree 对象 id。
fn commit_tree_id(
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
fn tree_entries(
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

/// 递归比较两个 tree（`None` 表示空树），把 (A/M/D, 路径) 追加到 `out`。
fn diff_trees(
    repo: &gix::Repository,
    path: &Path,
    old: Option<gix::ObjectId>,
    new: Option<gix::ObjectId>,
    prefix: &str,
    out: &mut Vec<FileChange>,
) -> Result<(), GitRepoError> {
    if old == new {
        return Ok(());
    }
    let old_map = match old {
        Some(id) => tree_entries(repo, path, id)?,
        None => TreeEntries::new(),
    };
    let new_map = match new {
        Some(id) => tree_entries(repo, path, id)?,
        None => TreeEntries::new(),
    };
    let names: std::collections::BTreeSet<&String> = old_map.keys().chain(new_map.keys()).collect();

    for name in names {
        let rel = format!("{prefix}{name}");
        match (old_map.get(name), new_map.get(name)) {
            (Some((old_mode, old_oid)), Some((new_mode, new_oid))) => {
                if old_mode == new_mode && old_oid == new_oid {
                    continue;
                }
                if *old_mode == MODE_TREE && *new_mode == MODE_TREE {
                    diff_trees(
                        repo,
                        path,
                        Some(*old_oid),
                        Some(*new_oid),
                        &format!("{rel}/"),
                        out,
                    )?;
                } else {
                    out.push(FileChange {
                        status: "M".to_string(),
                        path: rel,
                        old_path: None,
                        score: None,
                    });
                }
            }
            (None, Some((new_mode, new_oid))) => {
                if *new_mode == MODE_TREE {
                    diff_trees(repo, path, None, Some(*new_oid), &format!("{rel}/"), out)?;
                } else {
                    out.push(FileChange {
                        status: "A".to_string(),
                        path: rel,
                        old_path: None,
                        score: None,
                    });
                }
            }
            (Some((old_mode, old_oid)), None) => {
                if *old_mode == MODE_TREE {
                    diff_trees(repo, path, Some(*old_oid), None, &format!("{rel}/"), out)?;
                } else {
                    out.push(FileChange {
                        status: "D".to_string(),
                        path: rel,
                        old_path: None,
                        score: None,
                    });
                }
            }
            (None, None) => {}
        }
    }
    Ok(())
}

/// 在指定 tree 中按路径查找条目（逐级下降，O(depth)）。
fn entry_at(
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

/// 解析 `SignatureRef.time` 原始文本（`<unix秒> <±hhmm>`）为 Unix 秒。
fn author_time_seconds(raw: &str) -> i64 {
    raw.split_whitespace()
        .next()
        .and_then(|secs| secs.parse::<i64>().ok())
        .unwrap_or(0)
}

/// 提交主题（消息首行，去掉行尾空白）。
fn subject_of(commit: &gix::Commit<'_>) -> String {
    let message = commit.message_raw_sloppy();
    let text = message.to_string();
    text.lines().next().unwrap_or("").trim_end().to_string()
}

/// 构造 `E_GIT_REPO_CORRUPT`。
fn corrupt(path: &Path, detail: String) -> GitRepoError {
    GitRepoError::Corrupt {
        path: path.to_path_buf(),
        detail,
    }
}

/// tree（目录）的八进制模式值。
const MODE_TREE: u32 = 0o040000;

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
        assert_eq!(
            worktree_of_git_dir(&single),
            Some(Path::new("top").join("a"))
        );
        // linked worktree 布局不是子模块
        let worktree = Path::new("main").join(".git").join("worktrees").join("wt");
        assert_eq!(worktree_of_git_dir(&worktree), None);
    }

    // ============================================
    // CG-G3：tree 列举 / 对象读取与 git plumbing 的等价性
    // （git 仅作为测试基线；生产路径零子进程）
    // ============================================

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

    // ============================================
    // CG-G4：提交遍历 / 最后改动归属 / merge-base diff 与 git 的等价性
    // ============================================

    /// 带提交时间的 git 包装（固定 author/committer 日期，保证遍历顺序确定）。
    fn git_at(dir: &Path, args: &[&str], date: &str) -> String {
        let out = Command::new("git")
            .args(args)
            .current_dir(dir)
            .env("GIT_AUTHOR_NAME", "cg-g4")
            .env("GIT_AUTHOR_EMAIL", "cg-g4@example.invalid")
            .env("GIT_COMMITTER_NAME", "cg-g4")
            .env("GIT_COMMITTER_EMAIL", "cg-g4@example.invalid")
            .env("GIT_AUTHOR_DATE", date)
            .env("GIT_COMMITTER_DATE", date)
            .output()
            .expect("git 可执行（本仓测试依赖 git）");
        assert!(
            out.status.success(),
            "git {args:?} 失败: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    /// 线性历史 + 一条合并提交：c1 → c2 → (c3 在 feature)；c4 在 main；c5 = merge。
    fn history_fixture(root: &Path) {
        std::fs::create_dir_all(root).expect("建仓库目录");
        git(root, &["init", "-q", "-b", "main"]);
        std::fs::create_dir_all(root.join("src")).expect("建 src");
        std::fs::write(root.join("a.rs"), "fn a() {}\n").expect("写 a.rs");
        std::fs::write(root.join("src").join("b.py"), "b = 1\n").expect("写 b.py");
        git(root, &["add", "-A"]);
        git_at(
            root,
            &["commit", "-q", "-m", "c1: init"],
            "2026-01-01T00:00:00Z",
        );

        std::fs::write(root.join("a.rs"), "fn a() { 1; }\n").expect("改 a.rs");
        std::fs::write(root.join("src").join("c.go"), "package c\n").expect("写 c.go");
        git(root, &["add", "-A"]);
        git_at(
            root,
            &["commit", "-q", "-m", "c2: touch a"],
            "2026-01-02T00:00:00Z",
        );

        git(root, &["checkout", "-q", "-b", "feature"]);
        std::fs::write(root.join("src").join("b.py"), "b = 2\n").expect("改 b.py");
        git(root, &["add", "-A"]);
        git_at(
            root,
            &["commit", "-q", "-m", "c3: feature b"],
            "2026-01-03T00:00:00Z",
        );

        git(root, &["checkout", "-q", "main"]);
        std::fs::write(root.join("note.txt"), "note\n").expect("写 note.txt");
        git(root, &["add", "-A"]);
        git_at(
            root,
            &["commit", "-q", "-m", "c4: note"],
            "2026-01-04T00:00:00Z",
        );

        git_at(
            root,
            &[
                "merge",
                "-q",
                "--no-ff",
                "-m",
                "c5: merge feature",
                "feature",
            ],
            "2026-01-05T00:00:00Z",
        );
    }

    /// 解析 `git log --format=%H|%an|%ae|%at|%s --name-status`。
    ///
    /// 注意：git 只在「有变更行」时才插入空行分隔，合并提交的头部会**紧跟**下一个头部，
    /// 因此必须逐行判定头部（40 位 hex + `|`），不能按空行切块。
    fn git_log_records(root: &Path) -> Vec<(String, String, String, i64, String, Vec<String>)> {
        let out = git(
            root,
            &["log", "--format=%H|%an|%ae|%at|%s", "--name-status"],
        );
        let mut rows: Vec<(String, String, String, i64, String, Vec<String>)> = Vec::new();
        let mut current: Option<usize> = None;
        for line in out.lines() {
            let is_header = line.len() > 40
                && line.as_bytes()[..40].iter().all(|b| b.is_ascii_hexdigit())
                && line.as_bytes()[40] == b'|';
            if is_header {
                let mut parts = line.splitn(5, '|');
                let (Some(oid), Some(name), Some(email), Some(ts), Some(subject)) = (
                    parts.next(),
                    parts.next(),
                    parts.next(),
                    parts.next(),
                    parts.next(),
                ) else {
                    current = None;
                    continue;
                };
                rows.push((
                    oid.to_string(),
                    name.to_string(),
                    email.to_string(),
                    ts.trim().parse().unwrap_or_default(),
                    subject.trim().to_string(),
                    Vec::new(),
                ));
                current = Some(rows.len() - 1);
                continue;
            }
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Some(idx) = current {
                rows[idx].5.push(trimmed.to_string());
            }
        }
        for row in &mut rows {
            row.5.sort();
        }
        rows
    }

    #[test]
    fn log_with_changes_matches_git_log() {
        let tmp = tempfile::tempdir().expect("临时目录");
        let root = tmp.path().join("repo");
        history_fixture(&root);

        let actual = log_with_changes(&root, "HEAD", 100).expect("遍历提交");
        let expected = git_log_records(&root);
        assert_eq!(actual.len(), expected.len(), "提交数量一致");

        for (record, (oid, name, email, ts, subject, changes)) in actual.iter().zip(expected) {
            assert_eq!(record.oid, oid);
            assert_eq!(record.author_name, name);
            assert_eq!(record.author_email, email);
            assert_eq!(record.author_time, ts);
            assert_eq!(record.subject, subject);
            let mut got: Vec<String> = record
                .changes
                .iter()
                .map(|c| format!("{}\t{}", c.status, c.path))
                .collect();
            got.sort();
            assert_eq!(got, changes, "提交 {oid} 的 name-status 必须与 git 一致");
        }

        let merge = actual
            .iter()
            .find(|r| r.subject == "c5: merge feature")
            .expect("合并提交");
        assert!(merge.changes.is_empty(), "git log 默认不展开 merge diff");
    }

    #[test]
    fn log_with_changes_respects_limit() {
        let tmp = tempfile::tempdir().expect("临时目录");
        let root = tmp.path().join("repo");
        history_fixture(&root);
        let limited = log_with_changes(&root, "HEAD", 2).expect("遍历提交");
        assert_eq!(limited.len(), 2, "max_commits 生效");
        assert_eq!(
            limited[0].oid,
            git(&root, &["rev-parse", "HEAD"]),
            "按提交时间倒序"
        );
    }

    /// CG-G6J：`log_with_changes` 的 rename 检测与 `git log --name-status -M` 对拍。
    #[test]
    fn log_with_changes_detects_renames_like_git_log_name_status() {
        let tmp = tempfile::tempdir().expect("临时目录");
        let root = tmp.path().join("repo");
        std::fs::create_dir_all(&root).expect("建仓库目录");
        git(&root, &["init", "-q", "-b", "main"]);

        let original: String = (1..=12).map(|i| format!("line {i}\n")).collect();
        std::fs::write(root.join("old.rs"), &original).expect("写 old.rs");
        git(&root, &["add", "-A"]);
        git(&root, &["commit", "-q", "-m", "c1: add"]);

        // 精确重命名：内容不变 → R100
        git(&root, &["mv", "old.rs", "exact.rs"]);
        git(&root, &["commit", "-q", "-m", "c2: exact rename"]);

        // 相似重命名 + 内容改动：12 行里改 2 行 → 50-99
        git(&root, &["mv", "exact.rs", "similar.rs"]);
        let modified = original
            .replace("line 1\n", "line one changed\n")
            .replace("line 2\n", "line two changed\n");
        std::fs::write(root.join("similar.rs"), &modified).expect("改 similar.rs");
        git(&root, &["add", "-A"]);
        git(&root, &["commit", "-q", "-m", "c3: similar rename"]);

        let records = log_with_changes(&root, "HEAD", 10).expect("遍历提交");

        let exact = records
            .iter()
            .find(|record| record.subject == "c2: exact rename")
            .expect("c2");
        assert_eq!(exact.changes.len(), 1, "精确重命名应合并为单条 R");
        assert_eq!(exact.changes[0].status, "R");
        assert_eq!(exact.changes[0].path, "exact.rs");
        assert_eq!(exact.changes[0].old_path.as_deref(), Some("old.rs"));
        assert_eq!(exact.changes[0].score, Some(100));

        let similar = records
            .iter()
            .find(|record| record.subject == "c3: similar rename")
            .expect("c3");
        assert_eq!(similar.changes.len(), 1, "相似重命名应合并为单条 R");
        let change = &similar.changes[0];
        assert_eq!(change.status, "R");
        assert_eq!(change.path, "similar.rs");
        assert_eq!(change.old_path.as_deref(), Some("exact.rs"));
        let score = change.score.expect("相似重命名应有分值");
        assert!(
            (50..=99).contains(&score),
            "相似重命名分值应落在 50-99，实际 {score}"
        );

        // 与 git 的 name-status 配对逐条对拍（首列含分值，如 R100 / R083）。
        let git_exact = git(&root, &["diff", "--name-status", "-M", "HEAD~2", "HEAD~1"]);
        let mut exact_parts = git_exact.split('\t');
        assert!(exact_parts.next().unwrap_or_default().starts_with('R'));
        assert_eq!(exact_parts.next(), Some("old.rs"));
        assert_eq!(exact_parts.next(), Some("exact.rs"));

        let git_similar = git(&root, &["diff", "--name-status", "-M", "HEAD~1", "HEAD"]);
        let mut similar_parts = git_similar.split('\t');
        assert!(similar_parts.next().unwrap_or_default().starts_with('R'));
        assert_eq!(similar_parts.next(), Some("exact.rs"));
        assert_eq!(similar_parts.next(), Some("similar.rs"));
    }

    #[test]
    fn last_change_per_path_matches_git_log() {
        let tmp = tempfile::tempdir().expect("临时目录");
        let root = tmp.path().join("repo");
        history_fixture(&root);

        let paths = [
            "a.rs".to_string(),
            "src/b.py".to_string(),
            "note.txt".to_string(),
            "no/such/file.rs".to_string(),
        ];
        let owners = last_change_per_path(&root, "HEAD", &paths).expect("归属计算");

        for rel in ["a.rs", "src/b.py", "note.txt"] {
            let expected = git(&root, &["log", "-1", "--format=%H", "--", rel]);
            assert!(!expected.is_empty(), "{rel} 应能在 git 中查到");
            let got = owners.get(rel).expect("应有归属");
            assert_eq!(got.commit_oid, expected, "{rel} 最后改动提交与 git 一致");
            assert_eq!(
                got.author_time,
                git(&root, &["log", "-1", "--format=%at", "--", rel])
                    .parse::<i64>()
                    .expect("时间戳")
            );
        }
        assert!(
            !owners.contains_key("no/such/file.rs"),
            "未提交过的路径不产生归属"
        );
    }

    #[test]
    fn changed_paths_between_matches_git_diff() {
        let tmp = tempfile::tempdir().expect("临时目录");
        let root = tmp.path().join("repo");
        history_fixture(&root);

        let expected: Vec<String> = git(&root, &["diff", "--name-only", "feature...main"])
            .lines()
            .map(|l| l.trim().to_string())
            .filter(|l| !l.is_empty())
            .collect();
        let actual = changed_paths_between(&root, "feature", "main").expect("diff");
        assert_eq!(
            actual, expected,
            "merge-base diff 与 git diff feature...main 一致"
        );
        assert_eq!(
            actual,
            vec!["note.txt".to_string()],
            "feature...main = merge-base(feature,main)=c3 → main 相对 c3 只新增 note.txt"
        );
    }

    // ============================================
    // CG-G6A：提交日志 / 路径计数 / merge-base（git 仅作为测试基线）
    // ============================================

    #[test]
    fn commit_log_matches_git_log_limit() {
        let tmp = tempfile::tempdir().expect("临时目录");
        let root = tmp.path().join("repo");
        history_fixture(&root);

        let expected: Vec<String> = git(&root, &["log", "-n", "3", "--format=%H", "main"])
            .lines()
            .map(|l| l.trim().to_string())
            .filter(|l| !l.is_empty())
            .collect();
        let actual: Vec<String> = commit_log(&root, "main", 3, None)
            .expect("log")
            .into_iter()
            .map(|e| e.oid)
            .collect();
        assert_eq!(actual, expected, "提交顺序/数量与 git log -n 3 一致");

        let first = commit_log(&root, "main", 1, None).expect("log")[0].clone();
        assert_eq!(
            first.subject,
            git(&root, &["log", "-1", "--format=%s", "main"]),
            "主题应取消息首行"
        );
        assert_eq!(
            first.author_time,
            git(&root, &["log", "-1", "--format=%at", "main"])
                .parse::<i64>()
                .expect("时间戳")
        );
    }

    #[test]
    fn commit_log_path_filter_matches_git_log_path() {
        let tmp = tempfile::tempdir().expect("临时目录");
        let root = tmp.path().join("repo");
        history_fixture(&root);

        for rel in ["a.rs", "src/b.py", "note.txt"] {
            let mut expected: Vec<String> = git(&root, &["log", "--format=%H", "main", "--", rel])
                .lines()
                .map(|l| l.trim().to_string())
                .filter(|l| !l.is_empty())
                .collect();
            let mut actual: Vec<String> = commit_log(&root, "main", usize::MAX, Some(rel))
                .expect("log")
                .into_iter()
                .map(|e| e.oid)
                .collect();
            // git log -- <path> 默认做历史简化；本实现按 TREESAME(任一父) 过滤，
            // 结果可能更宽。验收口径：git 命中的提交必须全部包含，计数不窄于 git。
            assert_eq!(
                commit_count_for_path(&root, "main", rel).expect("count"),
                actual.len()
            );
            assert!(!expected.is_empty(), "{rel} 应至少有一次提交");
            assert!(actual.len() >= expected.len(), "{rel} 计数不窄于 git");
            actual.sort();
            expected.sort();
            for oid in &expected {
                assert!(
                    actual.contains(oid),
                    "{rel}: git 命中的 {oid} 必须包含在实现结果中"
                );
            }
        }
    }

    #[test]
    fn merge_base_between_matches_git_merge_base() {
        let tmp = tempfile::tempdir().expect("临时目录");
        let root = tmp.path().join("repo");
        history_fixture(&root);

        let expected = git(&root, &["merge-base", "feature", "main"]);
        let result = merge_base_between(&root, "feature", "main").expect("merge-base");
        assert_eq!(result.merge_base.as_deref(), Some(expected.as_str()));
        assert!(
            result.is_ancestor,
            "merge-base 等于 feature 侧提交，即 feature 是 main 的祖先"
        );
        assert!(
            !merge_base_between(&root, "main", "feature")
                .expect("merge-base")
                .is_ancestor,
            "main 不是 feature 的祖先"
        );
    }

    // ============================================
    // CG-G6B：numstat / changed line ranges（git 仅作为测试基线）
    // ============================================

    fn diff_fixture(root: &Path) {
        std::fs::create_dir_all(root).expect("建目录");
        git(root, &["init", "-q", "-b", "main"]);
        std::fs::write(root.join("a.txt"), "l1\nl2\nl3\nl4\n").expect("写文件");
        std::fs::write(root.join("bin.dat"), b"\x00\x01\x02").expect("写文件");
        git(root, &["add", "-A"]);
        git(root, &["commit", "-q", "-m", "c1: base"]);
        std::fs::write(root.join("a.txt"), "l1\nl2x\nl3\nl4\nl5\n").expect("写文件");
        std::fs::write(root.join("bin.dat"), b"\x00\x09").expect("写文件");
        std::fs::write(root.join("new.txt"), "n1\nn2\n").expect("写文件");
        git(root, &["add", "-A"]);
        git(root, &["commit", "-q", "-m", "c2: change"]);
    }

    /// `git show --numstat` → path → (added, deleted)；`-` 解析为 `None`。
    fn parse_git_numstat(raw: &str) -> std::collections::BTreeMap<String, (Option<u64>, Option<u64>)> {
        let mut map = std::collections::BTreeMap::new();
        for line in raw.lines() {
            let mut parts = line.split('\t');
            let (Some(added), Some(deleted), Some(path)) =
                (parts.next(), parts.next(), parts.next())
            else {
                continue;
            };
            map.insert(
                path.to_string(),
                (added.parse::<u64>().ok(), deleted.parse::<u64>().ok()),
            );
        }
        map
    }

    #[test]
    fn commit_numstat_matches_git_show_numstat() {
        let tmp = tempfile::tempdir().expect("临时目录");
        let root = tmp.path().join("repo");
        diff_fixture(&root);

        let expected = parse_git_numstat(&git(&root, &["show", "--numstat", "--format=", "HEAD"]));
        let actual: std::collections::BTreeMap<String, (Option<u64>, Option<u64>)> =
            commit_numstat(&root, "HEAD")
                .expect("numstat")
                .into_iter()
                .map(|stat| {
                    (
                        stat.path,
                        (
                            if stat.binary { None } else { Some(stat.added) },
                            if stat.binary { None } else { Some(stat.deleted) },
                        ),
                    )
                })
                .collect();
        assert_eq!(actual, expected, "numstat 必须与 git show --numstat 一致");
        assert_eq!(
            expected.get("bin.dat"),
            Some(&(None, None)),
            "二进制文件 git 输出 -/-"
        );
    }

    #[test]
    fn changed_line_ranges_match_git_diff_u0() {
        let tmp = tempfile::tempdir().expect("临时目录");
        let root = tmp.path().join("repo");
        diff_fixture(&root);

        let raw = git(&root, &["show", "-U0", "--format=", "HEAD", "--", "a.txt"]);
        let mut expected = Vec::new();
        for line in raw.lines() {
            if !line.starts_with("@@") {
                continue;
            }
            let Some(plus) = line.split('+').nth(1) else {
                continue;
            };
            let spec: Vec<&str> = plus
                .split("@@")
                .next()
                .unwrap_or("")
                .trim()
                .split(',')
                .collect();
            let start: u32 = spec[0].parse().expect("起始行");
            let count: u32 = spec.get(1).and_then(|c| c.parse().ok()).unwrap_or(1);
            if count == 0 {
                continue;
            }
            expected.push((start, start + count - 1));
        }
        let actual = changed_line_ranges(&root, "HEAD", "a.txt").expect("ranges");
        assert_eq!(
            actual, expected,
            "新侧改动区间必须与 git diff -U0 的 + 行号一致"
        );
        assert_eq!(actual, vec![(2, 2), (5, 5)]);
    }

    #[test]
    fn commit_numstat_merge_commit_uses_first_parent_like_git() {
        let tmp = tempfile::tempdir().expect("临时目录");
        let root = tmp.path().join("repo");
        history_fixture(&root);

        let expected = parse_git_numstat(&git(&root, &["show", "--numstat", "--format=", "main"]));
        assert!(
            !expected.is_empty(),
            "git show --numstat 对合并提交输出首父差异"
        );
        let actual: std::collections::BTreeMap<String, (Option<u64>, Option<u64>)> =
            commit_numstat(&root, "main")
                .expect("numstat")
                .into_iter()
                .map(|stat| {
                    (
                        stat.path,
                        (
                            if stat.binary { None } else { Some(stat.added) },
                            if stat.binary { None } else { Some(stat.deleted) },
                        ),
                    )
                })
                .collect();
        assert_eq!(actual, expected, "合并提交按首父计算，与 git 一致");
    }

    // ---- CG-G6F：name_status / worktree_diff / file_diff ----

    #[test]
    fn name_status_matches_git_diff_and_is_sorted() {
        let tmp = tempfile::tempdir().expect("临时目录");
        let root = tmp.path().join("repo");
        std::fs::create_dir_all(&root).expect("建目录");
        git(&root, &["init", "-q"]);
        std::fs::write(root.join("base.txt"), "one\n").expect("写文件");
        std::fs::write(root.join("del.txt"), "gone\n").expect("写文件");
        std::fs::write(root.join("keep.txt"), "keep\n").expect("写文件");
        git(&root, &["add", "-A"]);
        git(&root, &["commit", "-q", "-m", "c1"]);
        std::fs::write(root.join("base.txt"), "two\n").expect("写文件");
        std::fs::remove_file(root.join("del.txt")).expect("删文件");
        std::fs::write(root.join("add.txt"), "new\n").expect("写文件");
        git(&root, &["add", "-A"]);
        git(&root, &["commit", "-q", "-m", "c2"]);

        let changes = name_status_between(&root, "HEAD~1", "HEAD").expect("name-status");
        let actual: Vec<(String, String)> = changes
            .iter()
            .map(|change| (change.path.clone(), change.status.clone()))
            .collect();
        assert_eq!(
            actual,
            vec![
                ("add.txt".to_string(), "A".to_string()),
                ("base.txt".to_string(), "M".to_string()),
                ("del.txt".to_string(), "D".to_string()),
            ],
            "状态必须为 A/M/D 且按路径升序"
        );

        // git 子进程仅作测试对照。
        let raw = git(&root, &["diff", "--name-status", "HEAD~1", "HEAD"]);
        let expected: Vec<(String, String)> = raw
            .lines()
            .filter_map(|line| {
                let mut parts = line.split('\t');
                let status = parts.next()?.to_string();
                let path = parts.next()?.to_string();
                Some((path, status))
            })
            .collect();
        assert_eq!(actual, expected, "name-status 必须与 git diff --name-status 一致");
    }

    #[test]
    fn name_status_detects_renames_like_git() {
        let tmp = tempfile::tempdir().expect("临时目录");
        let root = tmp.path().join("repo");
        std::fs::create_dir_all(&root).expect("建目录");
        git(&root, &["init", "-q"]);
        // 精确重命名：内容不变
        std::fs::write(root.join("old.txt"), "l1\nl2\nl3\nl4\nl5\n").expect("写文件");
        // 相似重命名：移动后改一行（相似度 >= 50%）
        std::fs::write(root.join("partial.txt"), "p1\np2\np3\np4\np5\np6\n").expect("写文件");
        std::fs::write(root.join("keep.txt"), "keep\n").expect("写文件");
        git(&root, &["add", "-A"]);
        git(&root, &["commit", "-q", "-m", "c1"]);

        std::fs::rename(root.join("old.txt"), root.join("new.txt")).expect("重命名");
        std::fs::rename(root.join("partial.txt"), root.join("partial_new.txt")).expect("重命名");
        std::fs::write(root.join("partial_new.txt"), "p1\np2\np3\np4\np5\nCHANGED\n")
            .expect("改一行");
        git(&root, &["add", "-A"]);
        git(&root, &["commit", "-q", "-m", "c2"]);

        let entries = name_status_between(&root, "HEAD~1", "HEAD").expect("name-status");

        let exact = entries
            .iter()
            .find(|entry| entry.path == "new.txt")
            .expect("精确重命名应命中");
        assert_eq!(exact.status, "R");
        assert_eq!(exact.old_path.as_deref(), Some("old.txt"));
        assert_eq!(exact.score, Some(100), "精确重命名必须是 R100");

        let similar = entries
            .iter()
            .find(|entry| entry.path == "partial_new.txt")
            .expect("相似重命名应命中");
        assert_eq!(similar.status, "R");
        assert_eq!(similar.old_path.as_deref(), Some("partial.txt"));
        let score = similar.score.expect("相似重命名应有分值");
        assert!((50..=99).contains(&score), "相似度应在 50-99: {score}");

        assert!(
            entries
                .iter()
                .all(|entry| entry.path != "old.txt" && entry.path != "partial.txt"),
            "重命名后不应再出现旧路径记录: {entries:?}"
        );

        // git 子进程对照：重命名配对（old, new）必须一致。
        let raw = git(&root, &["diff", "--name-status", "HEAD~1", "HEAD"]);
        let mut expected: Vec<(String, String)> = raw
            .lines()
            .filter_map(|line| {
                let mut parts = line.split('\t');
                let status = parts.next()?;
                if !status.starts_with('R') {
                    return None;
                }
                let old = parts.next()?.to_string();
                let new = parts.next()?.to_string();
                Some((old, new))
            })
            .collect();
        expected.sort();
        let mut actual: Vec<(String, String)> = entries
            .iter()
            .filter(|entry| entry.status == "R")
            .map(|entry| (entry.old_path.clone().unwrap_or_default(), entry.path.clone()))
            .collect();
        actual.sort();
        assert_eq!(actual, expected, "重命名配对必须与 git diff --name-status 一致");
    }

    #[test]
    fn worktree_diff_covers_staged_and_unstaged_and_excludes_untracked() {
        let tmp = tempfile::tempdir().expect("临时目录");
        let root = tmp.path().join("repo");
        std::fs::create_dir_all(&root).expect("建目录");
        git(&root, &["init", "-q"]);
        std::fs::write(root.join("a.txt"), "a1\n").expect("写文件");
        std::fs::write(root.join("b.txt"), "b1\n").expect("写文件");
        std::fs::write(root.join("c.txt"), "c1\n").expect("写文件");
        git(&root, &["add", "-A"]);
        git(&root, &["commit", "-q", "-m", "c1"]);

        // staged：修改 a.txt 并 add
        std::fs::write(root.join("a.txt"), "a2-staged\n").expect("写文件");
        git(&root, &["add", "a.txt"]);
        // unstaged：修改 b.txt（不 add）
        std::fs::write(root.join("b.txt"), "b2-unstaged\n").expect("写文件");
        // unstaged：删除 c.txt
        std::fs::remove_file(root.join("c.txt")).expect("删文件");
        // untracked：必须被排除
        std::fs::write(root.join("u.txt"), "u\n").expect("写文件");

        let first = worktree_diff(&root, None).expect("worktree diff");
        let paths: Vec<&str> = first.entries.iter().map(|e| e.path.as_str()).collect();
        assert_eq!(paths, vec!["a.txt", "b.txt", "c.txt"], "untracked 必须排除且按路径升序");
        assert_eq!(first.entries[0].status, "M", "staged 修改为 M");
        assert_eq!(first.entries[1].status, "M", "unstaged 修改为 M");
        assert_eq!(first.entries[2].status, "D", "工作树删除为 D");
        assert!(first.entries[0].old_oid.is_some(), "已跟踪文件应有 base blob oid");
        assert!(first.entries[0].new_sha256.is_some(), "存在的文件应有内容 sha256");
        assert_eq!(first.entries[2].new_sha256, None, "删除文件 new_sha256 为 null");
        assert_eq!(first.entries[2].old_oid.as_deref().map(str::len), Some(40));
        assert_eq!(first.base.len(), 40, "base 应为解析后的 sha");
        assert!(first.hash.starts_with("sha256:"));
        assert_eq!(first.hash.len(), "sha256:".len() + 64);

        // 连续两次调用必须同值
        let second = worktree_diff(&root, None).expect("再次采集");
        assert_eq!(first.hash, second.hash, "同一工作区状态 hash 必须稳定");

        // git 对照：覆盖的文件集合等于 `git diff --name-only HEAD`
        let raw = git(&root, &["diff", "--name-only", "HEAD"]);
        let mut expected: Vec<&str> = raw.lines().filter(|line| !line.is_empty()).collect();
        expected.sort_unstable();
        assert_eq!(paths, expected, "覆盖文件集合必须与 git diff HEAD 一致");

        // 内容变更后 hash 必须变化
        std::fs::write(root.join("b.txt"), "b3-content-changed\n").expect("写文件");
        let third = worktree_diff(&root, None).expect("第三次采集");
        assert_ne!(first.hash, third.hash, "内容变更后 hash 必须变化");
        let b = third
            .entries
            .iter()
            .find(|entry| entry.path == "b.txt")
            .expect("b.txt 仍在清单中");
        assert_eq!(b.status, "M");
    }

    #[test]
    fn worktree_diff_detects_exact_staged_rename_as_r100() {
        let tmp = tempfile::tempdir().expect("临时目录");
        let root = tmp.path().join("repo");
        std::fs::create_dir_all(&root).expect("建目录");
        git(&root, &["init", "-q"]);
        std::fs::write(root.join("a.txt"), "a1\na2\n").expect("写文件");
        std::fs::write(root.join("b.txt"), "b1\n").expect("写文件");
        git(&root, &["add", "-A"]);
        git(&root, &["commit", "-q", "-m", "c1"]);

        // staged `git mv`：旧路径 D + 新路径 A → 合并为 R100
        git(&root, &["mv", "a.txt", "c.txt"]);
        // 纯工作树 mv（未 add）：新路径仍 untracked，不参与配对（与 git diff HEAD 一致）
        std::fs::rename(root.join("b.txt"), root.join("d.txt")).expect("重命名");

        let diff = worktree_diff(&root, None).expect("worktree diff");
        let paths: Vec<&str> = diff.entries.iter().map(|e| e.path.as_str()).collect();
        assert_eq!(paths, vec!["b.txt", "c.txt"], "untracked 新路径不出现");

        assert_eq!(diff.entries[0].status, "D", "未 add 的工作树 mv 仍为 D");
        let renamed = &diff.entries[1];
        assert_eq!(renamed.status, "R");
        assert_eq!(renamed.old_path.as_deref(), Some("a.txt"));
        assert!(renamed.old_oid.is_some(), "重命名条目保留 base blob oid");
        assert!(renamed.new_sha256.is_some());

        // git 子进程对照：已暂存重命名在 `git diff HEAD --name-status` 中为 R100。
        let raw = git(&root, &["diff", "--name-status", "HEAD"]);
        assert!(
            raw.lines().any(|line| line == "R100\ta.txt\tc.txt"),
            "git 应报告 R100 a.txt → c.txt: {raw}"
        );

        // 同一状态连续调用 hash 必须稳定
        let again = worktree_diff(&root, None).expect("再次采集");
        assert_eq!(diff.hash, again.hash);
    }

    #[test]
    fn worktree_diff_detects_similar_staged_rename_with_score() {
        let tmp = tempfile::tempdir().expect("临时目录");
        let root = tmp.path().join("repo");
        std::fs::create_dir_all(&root).expect("建目录");
        git(&root, &["init", "-q"]);
        let original: String = (1..=20).map(|i| format!("line {i}\n")).collect();
        std::fs::write(root.join("old.txt"), &original).expect("写文件");
        git(&root, &["add", "-A"]);
        git(&root, &["commit", "-q", "-m", "c1"]);

        // staged rename + 内容改动：20 行里改 2 行 → 精确配对失败，应走相似度配对。
        git(&root, &["mv", "old.txt", "new.txt"]);
        let modified = original
            .replace("line 3\n", "line three\n")
            .replace("line 11\n", "line eleven\n");
        std::fs::write(root.join("new.txt"), &modified).expect("改文件");
        git(&root, &["add", "-A"]);

        let diff = worktree_diff(&root, None).expect("worktree diff");
        assert_eq!(diff.entries.len(), 1, "D+A 应合并为单条 R，不得残留 D/A");
        let renamed = &diff.entries[0];
        assert_eq!(renamed.status, "R");
        assert_eq!(renamed.path, "new.txt");
        assert_eq!(renamed.old_path.as_deref(), Some("old.txt"));
        let score = renamed.score.expect("相似重命名必须有 score");
        assert!(
            (50..100).contains(&score),
            "内容有改动时 score 应落在 50-99，实际 {score}"
        );

        // git 子进程对照：配对一致且 git 也判为相似重命名（非 R100）。
        let raw = git(&root, &["diff", "--name-status", "HEAD"]);
        let line = raw.lines().next().expect("git 应有输出");
        let parts: Vec<&str> = line.split('\t').collect();
        assert_eq!(parts.len(), 3, "git name-status: {raw}");
        assert!(parts[0].starts_with('R'), "git 应判为 R: {raw}");
        assert_ne!(parts[0], "R100", "内容有改动不应是精确重命名: {raw}");
        assert_eq!((parts[1], parts[2]), ("old.txt", "new.txt"));

        // 同一状态连续调用 hash 必须稳定
        let again = worktree_diff(&root, None).expect("再次采集");
        assert_eq!(diff.hash, again.hash);
    }

    #[test]
    fn worktree_diff_similar_rename_multi_candidate_is_deterministic() {
        let tmp = tempfile::tempdir().expect("临时目录");
        let root = tmp.path().join("repo");
        std::fs::create_dir_all(&root).expect("建目录");
        git(&root, &["init", "-q"]);
        // 两个候选共享 18 行，仅第 19/20 行不同，保证二者都能过 50% 阈值。
        let common: String = (1..=18).map(|i| format!("line {i}\n")).collect();
        let one = format!("{common}one-a\none-b\n");
        let two = format!("{common}two-a\ntwo-b\n");
        std::fs::write(root.join("cand_one.txt"), &one).expect("写文件");
        std::fs::write(root.join("cand_two.txt"), &two).expect("写文件");
        git(&root, &["add", "-A"]);
        git(&root, &["commit", "-q", "-m", "c1"]);

        // 删除两个候选，新增一个与 cand_two 更接近的文件。
        std::fs::remove_file(root.join("cand_one.txt")).expect("删文件");
        std::fs::remove_file(root.join("cand_two.txt")).expect("删文件");
        std::fs::write(
            root.join("winner.txt"),
            format!("{common}two-a\ntwo-b-changed\n"),
        )
        .expect("写文件");
        git(&root, &["add", "-A"]);

        let first = worktree_diff(&root, None).expect("worktree diff");
        let second = worktree_diff(&root, None).expect("再次采集");
        assert_eq!(
            first.entries, second.entries,
            "多候选配对必须确定（同输入同输出）"
        );
        assert_eq!(first.hash, second.hash);

        let renamed: Vec<_> = first.entries.iter().filter(|e| e.status == "R").collect();
        assert_eq!(renamed.len(), 1, "应只配对一条 R");
        assert_eq!(renamed[0].path, "winner.txt");
        assert_eq!(
            renamed[0].old_path.as_deref(),
            Some("cand_two.txt"),
            "应选相似度更高的候选"
        );
        assert!(renamed[0].score.unwrap_or_default() >= 50);
    }

    #[test]
    fn file_diff_old_path_renders_rename_diff() {
        let tmp = tempfile::tempdir().expect("临时目录");
        let root = tmp.path().join("repo");
        std::fs::create_dir_all(&root).expect("建目录");
        git(&root, &["init", "-q"]);
        std::fs::write(root.join("from.txt"), "line1\nline2\nline3\n").expect("写文件");
        git(&root, &["add", "-A"]);
        git(&root, &["commit", "-q", "-m", "c1"]);

        std::fs::rename(root.join("from.txt"), root.join("to.txt")).expect("重命名");
        std::fs::write(root.join("to.txt"), "line1\nline2-changed\nline3\n").expect("改一行");
        git(&root, &["add", "-A"]);
        git(&root, &["commit", "-q", "-m", "c2"]);

        let renamed = file_diff(
            &root,
            "commit_range",
            Some("HEAD~1"),
            "HEAD",
            "to.txt",
            Some("from.txt"),
            3,
            200_000,
        )
        .expect("commit_range")
        .expect("路径存在");
        assert_eq!(renamed.old_path.as_deref(), Some("from.txt"));
        assert!(
            renamed.diff.contains("diff --git a/from.txt b/to.txt"),
            "重命名 header 应包含 old→new: {}",
            renamed.diff
        );
        assert!(renamed.diff.contains("--- a/from.txt"));
        assert!(renamed.diff.contains("+++ b/to.txt"));
        assert!(renamed.diff.contains("\n-line2\n"), "{}", renamed.diff);
        assert!(renamed.diff.contains("\n+line2-changed\n"), "{}", renamed.diff);

        // 不提供 old_path 时，新路径在 base 不存在 → 按全新增处理（A）。
        let as_add = file_diff(
            &root,
            "commit_range",
            Some("HEAD~1"),
            "HEAD",
            "to.txt",
            None,
            3,
            200_000,
        )
        .expect("commit_range")
        .expect("路径存在");
        assert_eq!(as_add.status, "A");
        assert_eq!(as_add.old_path, None);
    }

    #[test]
    fn file_diff_commit_range_worktree_untracked_and_binary() {
        let tmp = tempfile::tempdir().expect("临时目录");
        let root = tmp.path().join("repo");
        std::fs::create_dir_all(&root).expect("建目录");
        git(&root, &["init", "-q"]);
        std::fs::write(root.join("old.txt"), "line1\nold\nline3\n").expect("写文件");
        std::fs::write(root.join("bin.dat"), b"\x00\x01").expect("写文件");
        git(&root, &["add", "-A"]);
        git(&root, &["commit", "-q", "-m", "c1"]);
        std::fs::write(root.join("old.txt"), "line1\nnew\nline3\n").expect("写文件");
        std::fs::write(root.join("bin.dat"), b"\x00\x01\x02").expect("写文件");
        git(&root, &["add", "-A"]);
        git(&root, &["commit", "-q", "-m", "c2"]);

        // commit_range：修改文件输出 -old / +new
        let changed = file_diff(&root, "commit_range", Some("HEAD~1"), "HEAD", "old.txt", None, 3, 200_000)
            .expect("commit_range")
            .expect("路径存在");
        assert_eq!(changed.status, "M");
        assert_eq!(changed.mode, "commit_range");
        assert!(!changed.binary);
        assert!(!changed.truncated);
        assert!(
            changed.diff.contains("diff --git a/old.txt b/old.txt"),
            "缺少 diff --git 头: {}",
            changed.diff
        );
        assert!(changed.diff.contains("--- a/old.txt"));
        assert!(changed.diff.contains("+++ b/old.txt"));
        assert!(changed.diff.contains("\n-old\n"), "缺少 -old 行: {}", changed.diff);
        assert!(changed.diff.contains("\n+new\n"), "缺少 +new 行: {}", changed.diff);
        assert!(changed.diff.contains("@@ -1,3 +1,3 @@"), "hunk 头应 1-based: {}", changed.diff);

        // max_chars 截断
        let truncated = file_diff(&root, "commit_range", Some("HEAD~1"), "HEAD", "old.txt", None, 3, 10)
            .expect("commit_range")
            .expect("路径存在");
        assert!(truncated.truncated);
        assert_eq!(truncated.diff.chars().count(), 10);

        // commit_range：二进制 → binary=true 且 diff 为空
        let binary = file_diff(&root, "commit_range", Some("HEAD~1"), "HEAD", "bin.dat", None, 3, 200_000)
            .expect("commit_range")
            .expect("路径存在");
        assert!(binary.binary, "含 NUL 的文件应判为二进制");
        assert!(binary.diff.is_empty(), "二进制 diff 契约要求空串");

        // worktree：base 树 blob vs 工作树字节
        std::fs::write(root.join("old.txt"), "line1\nworktree\nline3\n").expect("写文件");
        let worktree = file_diff(&root, "worktree", Some("HEAD"), "HEAD", "old.txt", None, 3, 200_000)
            .expect("worktree")
            .expect("路径存在");
        assert_eq!(worktree.status, "M");
        assert!(
            worktree.diff.contains("\n+worktree\n"),
            "worktree 模式应输出工作树内容: {}",
            worktree.diff
        );

        // untracked：old 为空 → --- /dev/null
        std::fs::write(root.join("fresh.txt"), "hello\n").expect("写文件");
        let untracked = file_diff(&root, "untracked", None, "HEAD", "fresh.txt", None, 3, 200_000)
            .expect("untracked")
            .expect("路径存在");
        assert_eq!(untracked.status, "A");
        assert!(untracked.diff.contains("--- /dev/null"), "{}", untracked.diff);
        assert!(untracked.diff.contains("+++ b/fresh.txt"), "{}", untracked.diff);
        assert!(untracked.diff.contains("\n+hello\n"), "{}", untracked.diff);

        // 不存在的 path：契约选择 fail-closed（返回 None，由 handler 报 invalid_params）
        let missing =
            file_diff(&root, "commit_range", Some("HEAD~1"), "HEAD", "nope.txt", None, 3, 200_000)
                .expect("缺失路径不应是 IO 错误");
        assert!(missing.is_none());
        let missing_untracked =
            file_diff(&root, "untracked", None, "HEAD", "nope.txt", None, 3, 200_000).expect("untracked");
        assert!(missing_untracked.is_none());

        // 路径安全：绝对路径 / `..` 必须被拒绝
        assert!(normalize_repo_rel_path("/etc/passwd").is_err());
        assert!(normalize_repo_rel_path("C:/Windows/win.ini").is_err());
        assert!(normalize_repo_rel_path("../escape.txt").is_err());
        assert!(normalize_repo_rel_path("dir/../../escape.txt").is_err());
        assert_eq!(
            normalize_repo_rel_path("dir\\sub\\file.txt").expect("Windows 分隔符归一化"),
            "dir/sub/file.txt"
        );
    }
}
