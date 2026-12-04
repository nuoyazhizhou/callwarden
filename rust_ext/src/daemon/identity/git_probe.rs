//! git 探测与 repo 识别（design §6.2，Req 5.1, 5.5, 7.7, 10.7）。
//!
//! # 职责
//!
//! - [`probe_git`]：取齐 toplevel、common dir、git dir、superproject、HEAD、head ref、
//!   object format、origin url；
//! - [`identify_repo`]：以 **git common dir 的 canonical path** 作为仓库身份键
//!   （主仓、worktree、子目录收敛到同一 `identity_key`）；非 git 目录以自身 canonical
//!   path 作为 `plain` 身份。
//!
//! # 实现（CG-G2）
//!
//! 探测走进程内 [`crate::daemon::git_repo`]（gix / gitoxide），**不派生任何 `git` 子进程**：
//! 既省掉 Windows 上 `git.exe` + 控制台宿主的进程创建，也不再要求运行环境安装 git。
//! 语义与旧实现（`git rev-parse` / `symbolic-ref` / `config --get`）逐项对齐，
//! 等价性由 `git_repo` 的对照单测保证。
//!
//! # 约束
//!
//! - 所有路径输出再经 [`canonicalize_root`] 规范化（R1–R6）；
//! - **探测失败不静默降级**：仓库损坏、HEAD 不可解析等一律返回 `E_GIT_PROBE_FAILED`，
//!   绝不把路径当作 `plain` 注册（Req 10.7）；只有“目标不是 git 仓库”才返回全 `None`；
//! - `origin_key` 只是 repo 的非唯一属性（Req 5.5），不参与唯一约束。

use super::path_canon::{canonicalize_root, PathError};
use crate::daemon::git_repo::{self, RepoShape};

/// git 探测失败（仓库损坏、HEAD 不可解析、路径不可规范化）。
pub const E_GIT_PROBE_FAILED: &str = "E_GIT_PROBE_FAILED";

/// 一次 git 探测的原始结果（design §6.2 `GitProbe`）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GitProbe {
    /// `git rev-parse --show-toplevel`
    pub toplevel: Option<String>,
    /// `git rev-parse --git-common-dir`（worktree 与主仓共享）
    pub common_dir: Option<String>,
    /// `git rev-parse --git-dir`（worktree 独立）
    pub git_dir: Option<String>,
    /// `git rev-parse --show-superproject-working-tree`（子模块场景）
    pub superproject: Option<String>,
    /// `git rev-parse --verify --quiet HEAD`（空仓库为 None）
    pub head_commit: Option<String>,
    /// `git symbolic-ref -q HEAD`（detached HEAD 为 None）
    pub head_ref: Option<String>,
    /// `sha1` / `sha256`
    pub hash_algo: Option<String>,
    /// `git config --get remote.origin.url`
    pub origin_url: Option<String>,
}

impl GitProbe {
    /// 该路径是否位于 git 工作树中。
    pub fn is_git(&self) -> bool {
        self.common_dir.is_some()
    }
}

/// repo 种类（design §5.1 `repos.kind`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RepoKind {
    /// git 仓库（主仓 / worktree / 子模块）
    Git,
    /// 非 git 目录
    Plain,
}

impl RepoKind {
    /// 与 governance.db `repos.kind` 列一致的字符串表示。
    pub fn as_str(self) -> &'static str {
        match self {
            RepoKind::Git => "git",
            RepoKind::Plain => "plain",
        }
    }
}

/// 仓库身份（design §6.2 `identify_repo` 的产物）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoIdentity {
    /// git / plain
    pub kind: RepoKind,
    /// git：canonical common dir；plain：canonical root。与 `owner_key` 组成唯一键。
    pub identity_key: String,
    /// 工作树顶层 canonical path（plain 为自身 root）
    pub toplevel: Option<String>,
    /// 共享 git 目录（plain 为 None）
    pub common_dir: Option<String>,
    /// 当前 checkout 的 git 目录
    pub git_dir: Option<String>,
    /// 子模块的父工作树根
    pub superproject: Option<String>,
    /// 当前 HEAD commit
    pub head_commit: Option<String>,
    /// 当前 HEAD 的符号引用（`refs/heads/main`）
    pub head_ref: Option<String>,
    /// `sha1` / `sha256`
    pub hash_algo: Option<String>,
    /// 归一化后的 origin url（非唯一属性；无 remote 时为 None）
    pub origin_key: Option<String>,
}

/// 探测 `path` 的 git 信息。
///
/// `path` 必须是**已存在**的路径（调用方通常传入 [`canonicalize_root`] 的结果）。
/// 非 git 目录返回全 `None` 的 [`GitProbe`]；仓库损坏 / 裸仓库（无工作树）返回
/// `E_GIT_PROBE_FAILED`。
pub fn probe_git(path: &str) -> Result<GitProbe, PathError> {
    let info = match git_repo::open_repo(std::path::Path::new(path)) {
        Ok(info) => info,
        // 唯一的允许“全 NULL”的失败：path 及其祖先都不是 git 仓库
        Err(err) if err.code() == git_repo::E_GIT_REPO_NOT_FOUND => {
            return Ok(GitProbe::default())
        }
        Err(err) => return Err(probe_failed(path, format_args!("{err}"))),
    };
    // 裸仓库没有工作树：与 `git rev-parse --show-toplevel` 的失败语义保持一致
    // （旧实现整条命令退出码 128 ⇒ E_GIT_PROBE_FAILED），不降级为 plain。
    if info.shape == RepoShape::Bare {
        return Err(probe_failed(
            path,
            format_args!("裸仓库没有工作树，无法作为 workspace 根"),
        ));
    }

    let common_dir = canonicalize_path(path, &info.common_dir)?;
    if common_dir.is_none() {
        return Err(probe_failed(
            path,
            format_args!("未能解析 git common dir"),
        ));
    }

    let toplevel = match info.toplevel.as_deref() {
        Some(dir) => canonicalize_path(path, dir)?,
        None => {
            return Err(probe_failed(
                path,
                format_args!("git 仓库缺少工作树顶层路径"),
            ))
        }
    };

    Ok(GitProbe {
        toplevel,
        common_dir,
        git_dir: canonicalize_path(path, &info.git_dir)?,
        superproject: match info.superproject.as_deref() {
            Some(dir) => canonicalize_path(path, dir)?,
            None => None,
        },
        head_commit: info.head_oid,
        head_ref: info.head_ref,
        hash_algo: Some(info.object_format),
        origin_url: info.origin_url,
    })
}

/// 识别 `canonical_path` 所属的 repo 身份。
///
/// - git：`identity_key = canonical(realpath(git common dir))`，主仓 / worktree / 子目录
///   因此收敛到同一 repo；
/// - plain：`identity_key = canonical_path`。
///
/// 调用方须先经 [`canonicalize_root`] 规范化（本函数只做绝对路径守卫，不重复 realpath）。
pub fn identify_repo(canonical_path: &str) -> Result<RepoIdentity, PathError> {
    if canonical_path.is_empty() || !std::path::Path::new(canonical_path).is_absolute() {
        return Err(PathError::new(
            super::path_canon::E_PATH_NOT_ABSOLUTE,
            format!("identify_repo 需要已规范化的绝对路径: {:?}", canonical_path),
        ));
    }
    let probe = probe_git(canonical_path)?;
    if let Some(common_dir) = probe.common_dir.clone() {
        return Ok(RepoIdentity {
            kind: RepoKind::Git,
            identity_key: common_dir.clone(),
            toplevel: probe.toplevel,
            common_dir: Some(common_dir),
            git_dir: probe.git_dir,
            superproject: probe.superproject,
            head_commit: probe.head_commit,
            head_ref: probe.head_ref,
            hash_algo: probe.hash_algo,
            origin_key: probe
                .origin_url
                .as_deref()
                .and_then(super::super::workspace::normalize_remote_url),
        });
    }
    Ok(RepoIdentity {
        kind: RepoKind::Plain,
        identity_key: canonical_path.to_string(),
        toplevel: Some(canonical_path.to_string()),
        common_dir: None,
        git_dir: None,
        superproject: None,
        head_commit: None,
        head_ref: None,
        hash_algo: None,
        origin_key: None,
    })
}

fn probe_failed(path: &str, reason: std::fmt::Arguments<'_>) -> PathError {
    PathError::new(
        E_GIT_PROBE_FAILED,
        format!("git probe failed for {:?}: {}", path, reason),
    )
}

/// 把探测得到的路径规范化（与旧实现一致：所有 git 路径输出都要过 canonicalize）。
fn canonicalize_path(context: &str, raw: &std::path::Path) -> Result<Option<String>, PathError> {
    canonicalize_root(&raw.to_string_lossy())
        .map(Some)
        .map_err(|err| {
            probe_failed(
                context,
                format_args!("路径无法规范化（{}）: {}", err, raw.display()),
            )
        })
}


#[cfg(test)]
mod tests {
    use super::*;

    /// 本 crate 所在 git 工作树顶层（= `rust_ext/..`，测试运行时不依赖 cwd）。
    fn source_worktree_root() -> String {
        let manifest_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let parent = manifest_dir.parent().expect("rust_ext 有父目录");
        canonicalize_root(&parent.to_string_lossy()).expect("工作树根可规范化")
    }

    /// 用真实 git 造夹具（**仅测试**；生产探测路径零子进程）。
    fn git_in(dir: &std::path::Path, args: &[&str]) {
        let out = std::process::Command::new("git")
            .args(args)
            .current_dir(dir)
            .env("GIT_AUTHOR_NAME", "cg-g2")
            .env("GIT_AUTHOR_EMAIL", "cg-g2@example.invalid")
            .env("GIT_COMMITTER_NAME", "cg-g2")
            .env("GIT_COMMITTER_EMAIL", "cg-g2@example.invalid")
            .output()
            .expect("git 可执行（本仓测试依赖 git）");
        assert!(
            out.status.success(),
            "git {args:?} 失败: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    #[test]
    fn probe_temp_repo_maps_all_metadata_fields() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let root = tmp.path().join("repo");
        std::fs::create_dir_all(&root).expect("建目录");
        git_in(&root, &["init", "-q"]);
        git_in(&root, &["commit", "-q", "--allow-empty", "-m", "cg-g2 fixture"]);
        git_in(
            &root,
            &["remote", "add", "origin", "https://example.invalid/r.git"],
        );

        let canonical = canonicalize_root(&root.to_string_lossy()).expect("canonical");
        let probe = probe_git(&canonical).expect("临时仓库应可探测");
        assert!(probe.is_git());
        assert_eq!(probe.toplevel.as_deref(), Some(canonical.as_str()));
        assert!(probe.common_dir.is_some());
        assert!(probe.git_dir.is_some());
        assert_eq!(probe.head_commit.as_deref().map(str::len), Some(40));
        assert!(
            probe
                .head_ref
                .as_deref()
                .is_some_and(|r| r.starts_with("refs/heads/")),
            "分支上应返回 refs/heads/*: {:?}",
            probe.head_ref
        );
        assert_eq!(probe.hash_algo.as_deref(), Some("sha1"));
        assert_eq!(
            probe.origin_url.as_deref(),
            Some("https://example.invalid/r.git")
        );
        assert_eq!(probe.superproject, None, "非子模块没有 superproject");
    }

    #[test]
    fn probe_bare_repo_fails_closed() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let root = tmp.path().join("bare.git");
        std::fs::create_dir_all(&root).expect("建目录");
        git_in(&root, &["init", "-q", "--bare"]);

        let canonical = canonicalize_root(&root.to_string_lossy()).expect("canonical");
        let err = probe_git(&canonical).expect_err("裸仓库没有工作树，必须 fail-closed");
        assert_eq!(
            err.code(),
            E_GIT_PROBE_FAILED,
            "与旧实现 `git rev-parse --show-toplevel` 失败语义一致"
        );
    }

    #[test]
    fn probe_source_tree_finds_git_repo() {
        let manifest_dir = canonicalize_root(env!("CARGO_MANIFEST_DIR")).expect("源码目录可规范化");
        let worktree_root = source_worktree_root();
        let probe = probe_git(&manifest_dir).expect("源码目录应可探测");
        assert!(probe.is_git(), "源码目录在 git 工作树内");
        assert_eq!(
            probe.toplevel.as_deref(),
            Some(worktree_root.as_str()),
            "toplevel 是工作树顶层，不是传入的子目录"
        );
        assert!(probe.common_dir.is_some());
        assert!(probe.git_dir.is_some());
        assert!(probe.head_commit.is_some(), "测试仓库应有 HEAD");
        assert!(probe.head_ref.is_some(), "测试仓库应处于分支上");
        let algo = probe.hash_algo.expect("object format");
        let expected_len = match algo.as_str() {
            "sha1" => 40,
            "sha256" => 64,
            other => panic!("未知 object format: {other}"),
        };
        assert_eq!(
            probe.head_commit.as_deref().map(str::len),
            Some(expected_len),
            "HEAD 长度与 object format 一致"
        );
    }

    #[test]
    fn probe_subdir_shares_repo_identity() {
        let root = source_worktree_root();
        let nested = format!("{}/rust_ext/src/daemon", root);
        let root_id = identify_repo(&root).expect("root identity");
        let nested_id = identify_repo(&nested).expect("nested identity");
        assert_eq!(root_id.kind, RepoKind::Git);
        assert_eq!(nested_id.kind, RepoKind::Git);
        assert_eq!(
            root_id.identity_key, nested_id.identity_key,
            "同一 common dir 下任意路径必须收敛到同一 identity_key（Req 5.1）"
        );
        assert_eq!(
            nested_id.toplevel.as_deref(),
            Some(root.as_str()),
            "子目录的 toplevel 仍指向工作树顶层"
        );
    }

    #[test]
    fn probe_non_git_dir_is_plain() {
        let dir = tempfile::tempdir().expect("tempdir");
        let canonical = canonicalize_root(&dir.path().to_string_lossy()).expect("canonical");
        let probe = probe_git(&canonical).expect("非 git 目录不应探测失败");
        assert!(!probe.is_git(), "临时目录不在 git 工作树内");
        assert!(probe.toplevel.is_none());
        assert!(probe.head_commit.is_none());

        let identity = identify_repo(&canonical).expect("plain identity");
        assert_eq!(identity.kind, RepoKind::Plain);
        assert_eq!(identity.identity_key, canonical);
        assert_eq!(identity.toplevel.as_deref(), Some(canonical.as_str()));
        assert_eq!(identity.origin_key, None);
    }

    #[test]
    fn identify_repo_rejects_relative_path() {
        for raw in ["", ".", "rust_ext"] {
            let err = identify_repo(raw).expect_err(raw);
            assert_eq!(
                err.code(),
                super::super::path_canon::E_PATH_NOT_ABSOLUTE,
                "input={raw}"
            );
        }
    }

    #[test]
    fn origin_key_is_normalized_when_remote_present() {
        let root = source_worktree_root();
        let identity = identify_repo(&root).expect("identity");
        if identity.origin_key.is_some() {
            let key = identity.origin_key.clone().unwrap();
            assert!(!key.contains(".git"), "origin_key 剥离 .git 后缀: {key}");
            assert!(
                !key.starts_with("http://") && !key.starts_with("https://"),
                "origin_key 不含 scheme: {key}"
            );
        }
    }
}
