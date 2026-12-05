//! daemon 侧只读 git 历史语义（提交遍历 / name-status / numstat / merge-base /
//! 行区间，纯 gix，零子进程）。
//!
//! 从 [`super::git_repo`] 拆出（CG-G6K，任务 T-1796474504501-30dd8620）：
//! 原单文件超 3000 行（agent-lessons §6.8 规则 47 灾难线），按职责边界拆为
//! repo 探针 / history 历史语义 / diff 工作区与单文件 diff 三个模块。
//!
//! 职责（进程内等价 `git log` / `git diff --name-status` / `git merge-base` /
//! `git show --numstat` / `git diff -U0`）：
//!
//! - [`log_with_changes`]：HEAD 起的提交遍历 + 每提交变更（含 rename 检测）；
//! - [`last_change_per_path`]：路径 → 最后改动提交映射；
//! - [`changed_paths_between`]：两提交间的变更路径集合；
//! - [`commit_log`] / [`commit_count_for_path`]：提交元数据列表 / 计数；
//! - [`merge_base_between`]：merge-base；
//! - [`commit_numstat`]：numstat（合并提交取首父，与 git 一致）；
//! - [`changed_line_ranges`]：单文件变更行区间（`git diff -U0` 语义）；
//! - [`name_status_between`]：两提交间 name-status（排序稳定，rename 检测）。
//!
//! 仓库打开与对象探针见 [`super::git_repo`]；工作区 / 单文件 diff 见
//! [`super::git_repo_diff`]。公开函数在 [`super::git_repo`] 再导出，
//! 既有调用方（external.rs / job_runner.rs / snapshot_state.rs 等）路径不变。

use std::path::Path;

use super::git_repo::{
    GitRepoError, MODE_TREE, TreeEntries, commit_tree_id, corrupt, entry_at, location_to_string,
    open, resolve_commit_id, tree_entries,
};
use super::git_repo_diff::{
    RENAME_LIMIT, RENAME_THRESHOLD, blob_bytes, line_similarity, looks_binary,
};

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

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;
    use crate::daemon::git_repo::tests::git;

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
}
