//! 登记与路径错误码单元测试（tasks.md 4.11）。
//!
//! 覆盖：`E_PATH_NOT_ABSOLUTE`、`E_PATH_NOT_FOUND`、`E_ROOT_NOT_ELIGIBLE`、
//! `E_GIT_PROBE_FAILED`、`E_REL_PATH_ABSOLUTE`、`E_REL_PATH_TRAVERSAL`、
//! `E_REL_PATH_EMPTY`、`E_REL_PATH_INVALID`，并验证它们经 `From` 转换后错误码
//! 原样透传给 JSON-RPC 客户端（fail-closed，无静默降级）。
//!
//! **Validates: Requirements 9.4, 9.6, 9.8, 10.7, 11.3**

use std::path::Path;

use callwarden_core::daemon::dispatch::DaemonRpcError;
use callwarden_core::daemon::identity::git_probe::{
    probe_git, E_GIT_PROBE_FAILED,
};
use callwarden_core::daemon::identity::path_canon::{
    canonicalize_rel_path, canonicalize_root, E_PATH_NOT_ABSOLUTE, E_PATH_NOT_FOUND,
    E_REL_PATH_ABSOLUTE, E_REL_PATH_EMPTY, E_REL_PATH_TRAVERSAL,
};
use callwarden_core::daemon::identity::register_decision::{
    decide_registration, EligibilityPolicy, E_ROOT_NOT_ELIGIBLE, E_WORKSPACE_CONTAINS_REPOS,
};
use callwarden_core::daemon::identity::rel_path_guard::{
    scan_rel_path, validate_write_rel_path, E_REL_PATH_INVALID,
};
use callwarden_core::daemon::identity::IdentityError;

fn policy(data_root: &str) -> EligibilityPolicy {
    EligibilityPolicy {
        temp_dirs: Vec::new(),
        program_dirs: Vec::new(),
        data_root: data_root.to_string(),
    }
}

fn canonical(path: &Path) -> String {
    canonicalize_root(&path.to_string_lossy()).expect("夹具目录可规范化")
}

/// 断言错误码经 `From<IdentityError>` 原样传递到 RPC 层。
fn assert_rpc_code(err: &IdentityError, expected: &str) {
    assert_eq!(err.code(), expected);
    let rpc: DaemonRpcError = err.clone().into();
    assert_eq!(rpc.code, expected, "错误码必须在 RPC 边界保持不变");
    assert!(
        !rpc.message.is_empty(),
        "错误必须携带可定位的消息（{}）",
        expected
    );
}

#[test]
fn e_path_not_absolute_covers_relative_and_empty_roots() {
    for raw in ["", ".", "relative/dir", "./x", "../x"] {
        let err = canonicalize_root(raw).expect_err(raw);
        assert_rpc_code(&err, E_PATH_NOT_ABSOLUTE);
    }
    // 判定层同样拒绝：绝不用 daemon cwd 解析
    let err = decide_registration("relative/dir", "owner", &policy("/__x__"), &[], false)
        .expect_err("相对 root");
    assert_rpc_code(&err, E_PATH_NOT_ABSOLUTE);
}

#[test]
fn e_path_not_found_for_missing_roots() {
    let base = tempfile::tempdir().expect("tempdir");
    let missing = base.path().join("definitely-missing-dir");
    let err = canonicalize_root(&missing.to_string_lossy()).expect_err("不存在");
    assert_rpc_code(&err, E_PATH_NOT_FOUND);

    // 扫描结果的路径不存在同样 fail-closed
    let root = canonical(base.path());
    let err = scan_rel_path(&root, &missing.to_string_lossy()).expect_err("扫描不存在路径");
    assert_rpc_code(&err, E_PATH_NOT_FOUND);
}

#[test]
fn e_root_not_eligible_for_temp_program_and_data_root() {
    let root_dir = tempfile::tempdir().expect("root dir");
    let root = canonical(root_dir.path());

    // root 位于临时目录
    let under_temp = EligibilityPolicy {
        temp_dirs: vec![root.clone()],
        program_dirs: Vec::new(),
        data_root: "/__x__".to_string(),
    };
    let err = decide_registration(&root, "owner", &under_temp, &[], false)
        .expect_err("临时目录下的 root");
    assert_rpc_code(&err, E_ROOT_NOT_ELIGIBLE);

    // root 位于程序目录
    let under_program = EligibilityPolicy {
        temp_dirs: Vec::new(),
        program_dirs: vec![root.clone()],
        data_root: "/__x__".to_string(),
    };
    let err = decide_registration(&root, "owner", &under_program, &[], false)
        .expect_err("程序目录下的 root");
    assert_rpc_code(&err, E_ROOT_NOT_ELIGIBLE);

    // root 等于数据根
    let is_data_root = EligibilityPolicy {
        temp_dirs: Vec::new(),
        program_dirs: Vec::new(),
        data_root: root.clone(),
    };
    let err = decide_registration(&root, "owner", &is_data_root, &[], false)
        .expect_err("数据根本身");
    assert_rpc_code(&err, E_ROOT_NOT_ELIGIBLE);

    // root 是数据根的祖先（会吞掉 daemon 自身数据）
    let contains_data_root = EligibilityPolicy {
        temp_dirs: Vec::new(),
        program_dirs: Vec::new(),
        data_root: format!("{}/daemon", root),
    };
    let err = decide_registration(&root, "owner", &contains_data_root, &[], false)
        .expect_err("包含数据根");
    assert_rpc_code(&err, E_ROOT_NOT_ELIGIBLE);

    // allow_external 时才放行（放行后因容器/身份判定继续，不再报资格错误）
    let decision = decide_registration(&root, "owner", &under_temp, &[], true)
        .expect("allow_external 放行");
    assert_eq!(decision.canonical_root, root);
}

#[test]
fn e_git_probe_failed_when_repository_is_corrupt() {
    // 构造损坏的 git 目录：`.git` 文件内容不是合法 gitfile。
    // `git rev-parse` 会以非零码退出且 stderr 不含 "not a git repository"，
    // 因此必须 fail-closed 返回 E_GIT_PROBE_FAILED，而不是静默降级为 plain
    // （Req 10.7）。
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(dir.path().join(".git"), b"this-is-not-a-gitfile\n").expect("write .git");
    let root = canonical(dir.path());

    let err = probe_git(&root).expect_err("损坏仓库必须探测失败");
    assert_rpc_code(&err, E_GIT_PROBE_FAILED);

    let err = decide_registration(&root, "owner", &policy("/__x__"), &[], false)
        .expect_err("畸形仓库不得当作 plain 登记");
    assert_rpc_code(&err, E_GIT_PROBE_FAILED);
}

#[test]
fn e_rel_path_codes_are_stable() {
    let cases: [(&str, &str); 4] = [
        ("/etc/passwd", E_REL_PATH_ABSOLUTE),
        ("C:/Windows", E_REL_PATH_ABSOLUTE),
        ("a/../b", E_REL_PATH_TRAVERSAL),
        ("", E_REL_PATH_EMPTY),
    ];
    for (raw, expected) in cases {
        let err = canonicalize_rel_path(raw).expect_err(raw);
        assert_rpc_code(&err, expected);
        let err = validate_write_rel_path(raw).expect_err(raw);
        assert_rpc_code(&err, expected);
    }
    // 段内 `:`（Windows 盘符 / ADS 形式）：只在写入校验层升级为绝对路径错误；
    // 纯规范化层保留该段（它不是路径前缀，不违反 P1）。
    let err = validate_write_rel_path("a/b:c").expect_err("段内冒号");
    assert_rpc_code(&err, E_REL_PATH_ABSOLUTE);
    let err = validate_write_rel_path("src/\0main.rs").expect_err("NUL");
    assert_rpc_code(&err, E_REL_PATH_INVALID);
}

#[test]
fn container_error_surfaces_with_repo_ids() {
    // 与 4.11 相关但独立的错误码：容器拒绝同样必须在 RPC 边界保持稳定
    let dir = tempfile::tempdir().expect("tempdir");
    let root = canonical(dir.path());
    let registered = vec![callwarden_core::daemon::identity::register_decision::RegisteredRepo {
        repo_id: 99,
        owner_key: "owner".to_string(),
        identity_key: format!("{}/inner", root),
        toplevel: format!("{}/inner", root),
        kind: callwarden_core::daemon::identity::git_probe::RepoKind::Git,
    }];
    let err = decide_registration(&root, "owner", &policy("/__x__"), &registered, false)
        .expect_err("容器必须拒绝");
    assert_rpc_code(&err, E_WORKSPACE_CONTAINS_REPOS);
    assert!(err.message().contains("99"));
}
