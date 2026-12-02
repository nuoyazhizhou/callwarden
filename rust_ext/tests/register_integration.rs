//! 登记集成测试（tasks.md 4.10）。
//!
//! 使用**真实 git 仓库**（主仓 + worktree + 子模块 + 两个分支）验证登记判定：
//!
//! - **Property 4: 注册去重（CP-04）** — 同一 canonical root 重复判定得到同一
//!   `(repo identity_key, canonical_root, scope_prefix)`，active 行唯一键不变；
//! - **Property 5: 同一 repo 唯一（CP-05）** — 主仓与它的 worktree 共用一个
//!   repo 身份（common dir），不产生第二个 repo；
//! - **Property 6: 嵌套不产生数据（CP-06）** — 工作树内子目录是 `scoped_view`，
//!   共享父 repo 身份，`scope_prefix` 为相对路径；
//! - **Property 7: 容器拒绝（CP-07）** — 非 git 根内部已有登记 repo 时返回
//!   `E_WORKSPACE_CONTAINS_REPOS`。
//!
//! **Validates: Requirements 5.2, 5.3, 10.1, 10.2, 10.3, 10.4, 10.5**
//!
//! 说明：本 step 依赖的 `tests/convergence/git_fixtures.py`（tasks.md 5.5）属于
//! 下一任务；为避免跨任务阻塞，这里用 Rust 原生 helper 构造**真实** git 拓扑
//! （不用 mock），字段语义与 5.5 的夹具一致，后续 E2E 层可直接复用同一约定：
//! 所有夹具仓库都建在系统临时目录下，绝不触碰生产数据根。
//!
//! # 当前实现边界（阶段 1）
//!
//! governance.db 的 `repos` / `workspaces` 表在阶段 2/3 才落地，因此「去重」在这里
//! 体现为**判定结果稳定 + 唯一键一致**（DB 侧的 partial unique index 与 upsert 由
//! 阶段 2 的 schema 任务实现）。

use std::path::{Path, PathBuf};
use std::process::Command;

use callwarden_core::daemon::identity::git_probe::RepoKind;
use callwarden_core::daemon::identity::path_canon::canonicalize_root;
use callwarden_core::daemon::identity::register_decision::{
    decide_registration, EligibilityPolicy, RegisterDecision, RegisteredRepo, ViewKind,
};
use callwarden_core::daemon::identity::IdentityError;

const OWNER: &str = "test-owner";

/// 基准（测试）资格策略：不启用任何「不合格根」目录，data_root 指向虚拟基准根。
fn benchmark_policy() -> EligibilityPolicy {
    EligibilityPolicy {
        temp_dirs: Vec::new(),
        program_dirs: Vec::new(),
        data_root: "/__cw_benchmark_data_root__".to_string(),
    }
}

/// 运行 git 命令（只在本测试构造夹具时使用写命令）。
fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_AUTHOR_NAME", "cw-test")
        .env("GIT_AUTHOR_EMAIL", "cw-test@example.invalid")
        .env("GIT_COMMITTER_NAME", "cw-test")
        .env("GIT_COMMITTER_EMAIL", "cw-test@example.invalid")
        .output()
        .expect("git 可执行");
    assert!(
        out.status.success(),
        "git {:?} 失败:\nstdout={}\nstderr={}",
        args,
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// 在 `dir` 初始化一个带首个提交的 git 仓库（默认分支 main）。
fn init_repo(dir: &Path) {
    std::fs::create_dir_all(dir).expect("mkdir repo");
    git(
        dir,
        &["-c", "init.defaultBranch=main", "init", "-q", "--initial-branch=main"],
    );
    git(dir, &["config", "commit.gpgsign", "false"]);
    std::fs::write(dir.join("README.md"), b"fixture\n").expect("write README");
    git(dir, &["add", "--", "README.md"]);
    git(dir, &["commit", "-q", "-m", "init"]);
}

fn canonical(path: &Path) -> String {
    canonicalize_root(&path.to_string_lossy()).expect("夹具目录可规范化")
}

fn decide(root: &Path, registered: &[RegisteredRepo]) -> Result<RegisterDecision, IdentityError> {
    decide_registration(
        &canonical(root),
        OWNER,
        &benchmark_policy(),
        registered,
        false,
    )
}

fn registered(repo_id: i64, toplevel: &Path) -> RegisteredRepo {
    let root = canonical(toplevel);
    RegisteredRepo {
        repo_id,
        owner_key: OWNER.to_string(),
        identity_key: root.clone(),
        toplevel: root,
        kind: RepoKind::Git,
    }
}

#[test]
fn cp04_cp05_worktree_shares_repo_identity() {
    let sandbox = tempfile::tempdir().expect("sandbox");
    let main_repo = sandbox.path().join("main-repo");
    init_repo(&main_repo);

    // 第二个分支 + 其 worktree
    git(&main_repo, &["branch", "feature/x"]);
    let worktree: PathBuf = sandbox.path().join("wt-feature");
    git(
        &main_repo,
        &["worktree", "add", "-q", &worktree.to_string_lossy(), "feature/x"],
    );

    let main_decision = decide(&main_repo, &[]).expect("主仓判定");
    let wt_decision = decide(&worktree, &[]).expect("worktree 判定");

    assert_eq!(main_decision.repo.kind, RepoKind::Git);
    assert_eq!(wt_decision.repo.kind, RepoKind::Git);
    assert_eq!(main_decision.view_kind, ViewKind::Checkout);
    assert_eq!(wt_decision.view_kind, ViewKind::Checkout);
    // CP-05：同一 repo（common dir 相同）→ 同一 repo 身份
    assert_eq!(
        main_decision.repo.identity_key, wt_decision.repo.identity_key,
        "主仓与 worktree 必须共享 repo 身份"
    );
    // CP-04：对同一 root 重复判定结果稳定（active 行唯一键不变）
    let again = decide(&main_repo, &[]).expect("重复判定");
    assert_eq!(again.repo.identity_key, main_decision.repo.identity_key);
    assert_eq!(again.view_key(), main_decision.view_key());
    // 两个分支的身份不受 head 影响
    assert_ne!(
        main_decision.repo.head_ref, wt_decision.repo.head_ref,
        "夹具应处于不同分支"
    );
}

#[test]
fn cp06_nested_view_shares_parent_repo() {
    let sandbox = tempfile::tempdir().expect("sandbox");
    let main_repo = sandbox.path().join("main-repo");
    init_repo(&main_repo);
    let nested = main_repo.join("src").join("deep");
    std::fs::create_dir_all(&nested).expect("mkdir nested");

    let repo_decision = decide(&main_repo, &[]).expect("主仓判定");
    let nested_decision = decide(&nested, &[]).expect("嵌套判定");

    assert_eq!(nested_decision.view_kind, ViewKind::ScopedView);
    assert_eq!(nested_decision.scope_prefix, "src/deep");
    assert_eq!(
        nested_decision.repo.identity_key, repo_decision.repo.identity_key,
        "CP-06：嵌套视图不得产生新 repo"
    );
    assert_eq!(
        nested_decision.repo.toplevel, repo_decision.repo.toplevel,
        "嵌套视图的 toplevel 仍是工作树顶层"
    );

    // 已登记父 repo 不影响嵌套视图（git 根不触发容器规则）
    let decision_with_registered =
        decide(&nested, &[registered(1, &main_repo)]).expect("嵌套视图仍需可登记");
    assert_eq!(decision_with_registered.view_kind, ViewKind::ScopedView);
}

#[test]
fn cp07_plain_container_with_registered_repo_is_rejected() {
    let sandbox = tempfile::tempdir().expect("sandbox");
    let container = sandbox.path().join("workspace-container");
    std::fs::create_dir_all(&container).expect("mkdir container");
    let inner_repo = container.join("repo-a");
    init_repo(&inner_repo);
    let inner_repo_b = container.join("repo-b");
    init_repo(&inner_repo_b);

    let err = decide(&container, &[registered(11, &inner_repo)])
        .expect_err("非 git 容器含已登记 repo 必须拒绝");
    assert_eq!(
        err.code(),
        callwarden_core::daemon::identity::register_decision::E_WORKSPACE_CONTAINS_REPOS
    );
    assert!(err.message().contains("11"), "错误需列出被包含的 repo_id");

    // 不同 owner 的登记不阻断（Req 10.8）
    let other_owner = RegisteredRepo {
        owner_key: "another-owner".to_string(),
        ..registered(12, &inner_repo_b)
    };
    let decision = decide(&container, &[other_owner]).expect("其他 owner 不阻断本 owner");
    assert_eq!(decision.view_kind, ViewKind::Plain);
    assert_eq!(decision.repo.identity_key, canonical(&container));
}

#[test]
fn cp07_container_rejection_is_deterministic_across_repeat() {
    let sandbox = tempfile::tempdir().expect("sandbox");
    let container = sandbox.path().join("plain-container");
    std::fs::create_dir_all(&container).expect("mkdir container");
    let inner = container.join("inner-repo");
    init_repo(&inner);
    let registry = vec![registered(21, &inner)];

    for _ in 0..16 {
        let err = decide(&container, &registry).expect_err("容器必须持续拒绝");
        assert_eq!(
            err.code(),
            callwarden_core::daemon::identity::register_decision::E_WORKSPACE_CONTAINS_REPOS
        );
    }
}

#[test]
fn submodule_is_independent_repo() {
    let sandbox = tempfile::tempdir().expect("sandbox");
    let upstream = sandbox.path().join("submodule-upstream");
    init_repo(&upstream);

    let super_project = sandbox.path().join("super-project");
    init_repo(&super_project);
    git(
        &super_project,
        &[
            "-c",
            "protocol.file.allow=always",
            "submodule",
            "add",
            "-q",
            &upstream.to_string_lossy(),
            "modules/lib",
        ],
    );
    git(&super_project, &["commit", "-q", "-m", "add submodule"]);

    let super_decision = decide(&super_project, &[]).expect("父仓判定");
    let submodule = super_project.join("modules").join("lib");
    let sub_decision = decide(&submodule, &[]).expect("子模块判定");

    assert_eq!(super_decision.repo.kind, RepoKind::Git);
    assert_eq!(sub_decision.repo.kind, RepoKind::Git);
    // Req 10.6 / Req 5.3：子模块是独立 repo（common dir 不同）
    assert_ne!(
        super_decision.repo.identity_key, sub_decision.repo.identity_key,
        "子模块必须拥有独立 repo 身份"
    );
    assert_eq!(
        sub_decision.view_kind,
        ViewKind::Checkout,
        "子模块根是其工作树顶层"
    );
    let super_toplevel = super_decision
        .repo
        .toplevel
        .clone()
        .expect("父仓应有 toplevel");
    assert_eq!(
        sub_decision.repo.superproject.as_deref(),
        Some(super_toplevel.as_str()),
        "子模块需记录父工作树"
    );
}
