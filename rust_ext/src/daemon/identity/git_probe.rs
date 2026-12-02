//! git 探测与 repo 识别（design §6.2，Req 5.1, 5.5, 7.7, 10.7）。
//!
//! # 职责
//!
//! - [`probe_git`]：用只读 `git rev-parse` / `symbolic-ref` / `config --get` 取齐
//!   toplevel、common dir、git dir、superproject、HEAD、object format、origin url；
//! - [`identify_repo`]：以 **git common dir 的 canonical path** 作为仓库身份键
//!   （主仓、worktree、子目录收敛到同一 `identity_key`）；非 git 目录以自身 canonical
//!   path 作为 `plain` 身份。
//!
//! # 约束
//!
//! - 只用只读 git 命令，参数以数组传递，不经 shell 插值（Req 7.7）；
//! - 所有路径输出再经 [`canonicalize_root`] 规范化（R1–R6）；
//! - **探测失败不静默降级**：git 可执行文件缺失、命令异常退出（除明确的
//!   “not a git repository”）一律返回 `E_GIT_PROBE_FAILED`，绝不把路径当作 `plain`
//!   注册（Req 10.7）；
//! - `origin_key` 只是 repo 的非唯一属性（Req 5.5），不参与唯一约束。

use super::path_canon::{canonicalize_root, PathError};

/// git 探测失败（可执行文件缺失、异常退出、输出不可解析）。
pub const E_GIT_PROBE_FAILED: &str = "E_GIT_PROBE_FAILED";

/// `git rev-parse` 在非仓库目录下的 stderr 特征（这是唯一允许“全 NULL”的失败）。
const NOT_A_REPOSITORY_MARKER: &str = "not a git repository";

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
/// 非 git 目录返回全 `None` 的 [`GitProbe`]；git 不可用或异常退出返回
/// `E_GIT_PROBE_FAILED`。
pub fn probe_git(path: &str) -> Result<GitProbe, PathError> {
    let out = run_git(
        path,
        &[
            "rev-parse",
            "--path-format=absolute",
            "--show-toplevel",
            "--git-common-dir",
            "--git-dir",
            "--show-superproject-working-tree",
            "--show-object-format",
        ],
    )?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        if is_not_a_repository(&stderr) {
            return Ok(GitProbe::default());
        }
        return Err(probe_failed(
            path,
            format_args!("git rev-parse 异常退出: {}", stderr.trim()),
        ));
    }
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    // 输出顺序与参数一致；但 `--show-superproject-working-tree` 在非子模块时
    // 可能**不输出空行**（git 版本差异），因此按「前三行固定 + 最后一行 object
    // format + 中间可选 superproject」解析，而不是硬编码行号。
    let lines: Vec<&str> = stdout.split_terminator('\n').collect();
    if lines.len() != 4 && lines.len() != 5 {
        return Err(probe_failed(
            path,
            format_args!("git rev-parse 输出不可解析: {:?}", stdout),
        ));
    }
    let toplevel = canonicalize_opt(path, lines[0])?;
    let common_dir = canonicalize_opt(path, lines[1])?;
    let git_dir = canonicalize_opt(path, lines[2])?;
    let superproject = if lines.len() == 5 {
        canonicalize_opt(path, lines[3])?
    } else {
        None
    };
    let hash_algo = match lines[lines.len() - 1].trim() {
        "" => None,
        "sha1" => Some("sha1".to_string()),
        "sha256" => Some("sha256".to_string()),
        other => {
            return Err(probe_failed(
                path,
                format_args!("未知 object format: {:?}", other),
            ))
        }
    };
    if common_dir.is_none() {
        return Err(probe_failed(
            path,
            format_args!("git rev-parse 未返回 git common dir"),
        ));
    }

    let head_commit = rev_parse_head_commit(path)?;
    let head_ref = symbolic_ref_head(path)?;
    let origin_url = remote_origin_url(path)?;

    Ok(GitProbe {
        toplevel,
        common_dir,
        git_dir,
        superproject,
        head_commit,
        head_ref,
        hash_algo,
        origin_url,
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
    if canonical_path.is_empty()
        || !std::path::Path::new(canonical_path).is_absolute()
    {
        return Err(PathError::new(
            super::path_canon::E_PATH_NOT_ABSOLUTE,
            format!(
                "identify_repo 需要已规范化的绝对路径: {:?}",
                canonical_path
            ),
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

/// 执行只读 git 命令（参数数组，工作目录由 `-C` 指定）。
fn run_git(cwd: &str, args: &[&str]) -> Result<std::process::Output, PathError> {
    std::process::Command::new("git")
        .arg("-C")
        .arg(cwd)
        .args(args)
        .output()
        .map_err(|err| {
            probe_failed(
                cwd,
                format_args!("无法启动 git（未安装或不可执行）: {}", err),
            )
        })
}

fn probe_failed(path: &str, reason: std::fmt::Arguments<'_>) -> PathError {
    PathError::new(
        E_GIT_PROBE_FAILED,
        format!("git probe failed for {:?}: {}", path, reason),
    )
}

/// `git rev-parse` 的 stderr 是否表示“该路径不在任何 git 工作树内”。
fn is_not_a_repository(stderr: &str) -> bool {
    stderr.contains(NOT_A_REPOSITORY_MARKER)
}

/// 把 git 输出的路径规范化；空串视为 None。
fn canonicalize_opt(context: &str, raw: &str) -> Result<Option<String>, PathError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    canonicalize_root(trimmed).map(Some).map_err(|err| {
        probe_failed(
            context,
            format_args!("git 输出路径无法规范化（{}）: {}", err, trimmed),
        )
    })
}

/// HEAD commit：空仓库（或无 HEAD）返回 None，不视为探测失败。
fn rev_parse_head_commit(path: &str) -> Result<Option<String>, PathError> {
    let out = run_git(path, &["rev-parse", "--verify", "--quiet", "HEAD"])?;
    if out.status.success() {
        let sha = String::from_utf8_lossy(&out.stdout).trim().to_string();
        return Ok(if sha.is_empty() { None } else { Some(sha) });
    }
    // 空仓库 / 无 HEAD：`--verify --quiet` 以退出码 1 静默失败（stderr 为空）
    if out.stderr.is_empty() {
        return Ok(None);
    }
    Err(probe_failed(
        path,
        format_args!(
            "git rev-parse --verify HEAD 失败: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ),
    ))
}

/// 当前 HEAD 的符号引用；detached HEAD（退出码 1）返回 None。
fn symbolic_ref_head(path: &str) -> Result<Option<String>, PathError> {
    let out = run_git(path, &["symbolic-ref", "-q", "HEAD"])?;
    if out.status.success() {
        let name = String::from_utf8_lossy(&out.stdout).trim().to_string();
        return Ok(if name.is_empty() { None } else { Some(name) });
    }
    if out.status.code() == Some(1) {
        return Ok(None);
    }
    Err(probe_failed(
        path,
        format_args!(
            "git symbolic-ref HEAD 失败: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ),
    ))
}

/// `remote.origin.url`；未配置（退出码 1）返回 None。
fn remote_origin_url(path: &str) -> Result<Option<String>, PathError> {
    let out = run_git(path, &["config", "--get", "remote.origin.url"])?;
    if out.status.success() {
        let url = String::from_utf8_lossy(&out.stdout).trim().to_string();
        return Ok(if url.is_empty() { None } else { Some(url) });
    }
    if out.status.code() == Some(1) {
        return Ok(None);
    }
    Err(probe_failed(
        path,
        format_args!(
            "git config --get remote.origin.url 失败: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ),
    ))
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

    #[test]
    fn classifies_not_a_repository_stderr() {
        assert!(is_not_a_repository(
            "fatal: not a git repository (or any of the parent directories): .git"
        ));
        assert!(!is_not_a_repository("fatal: unable to read config file"));
        assert!(!is_not_a_repository(
            "error: index file smaller than expected"
        ));
    }

    #[test]
    fn probe_source_tree_finds_git_repo() {
        let manifest_dir =
            canonicalize_root(env!("CARGO_MANIFEST_DIR")).expect("源码目录可规范化");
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
