//! daemon 侧只读 git 工作区与单文件 diff（进程内等价 `git diff` 语义，纯 gix，零子进程）。
//!
//! 从 [`super::git_repo`] 拆出（CG-G6K，任务 T-1796474504501-30dd8620）。
//! 职责：
//!
//! - [`worktree_diff`]：工作区（暂存 + 未暂存）对 HEAD 的变更列表，含精确 /
//!   相似重命名配对（`git diff -M` 语义）；
//! - [`file_diff`]：单文件统一 diff（`commit_range` / `worktree` / `untracked`
//!   三种模式）；
//! - [`normalize_repo_rel_path`]：仓库内相对路径校验与规范化（拒绝空白 /
//!   绝对路径 / UNC / 盘符 / `..`）；
//! - 行相似度评分（rename 检测）与统一 diff 文本渲染辅助。
//!
//! 历史语义见 [`super::git_repo_history`]；仓库探针见 [`super::git_repo`]。
//! 公开函数在 [`super::git_repo`] 再导出，既有调用方路径不变。

use std::fs;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use super::git_repo::{GitRepoError, commit_tree_id, corrupt, entry_at, open, resolve_commit_id};

/// 重命名相似度阈值（与 `git -M` 默认 50% / gix `Rewrites::default()` 一致）。
pub(super) const RENAME_THRESHOLD: u32 = 50;

/// 相似度候选对数上限（与 git 默认 `diff.renameLimit = 1000` 一致）。
pub(super) const RENAME_LIMIT: usize = 1000;

/// 行级相似度（0-100），复刻 gix rewrite tracker 口径：
/// `(old_len - removed_bytes) / max(old_len, new_len)`。
///
/// `removed_bytes` 是行 diff 删除侧 token 的字节数；分词与算法
/// （按 `\n` 切行 + Histogram）与 gix 默认 blob diff 一致。
/// 任一侧为空（或仅含空内容）时返回 `None`：git 默认 `track_empty = false`，
/// 空文件不参与重命名检测。
pub(super) fn line_similarity(old: &[u8], new: &[u8]) -> Option<u32> {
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

/// 读取 blob 内容（`None` 视为空内容）。
pub(super) fn blob_bytes(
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
pub(super) fn looks_binary(bytes: &[u8]) -> bool {
    bytes.iter().take(8000).any(|byte| *byte == 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::daemon::git_repo::tests::git;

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
