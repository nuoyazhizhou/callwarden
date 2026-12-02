//! tombstone reason 单元测试（tasks.md 7.6 [可选] / design §8.3、§6.4；
//! Requirements 17.4、17.5、17.6、17.9、17.10、17.11）
//!
//! 被测对象：`callwarden_core::daemon::migration::workspace_merge::dedupe_legacy_workspaces`。
//!
//! 与 `workspace_merge_props.rs`（随机属性）互补：本文件对五种终局
//! tombstone reason 与 worktree / `testcode/` 两个分派分支做**逐原因定点用例**，
//! 每条用例对应一条 Requirement 验收标准的 WHEN/THEN。
//!
//! FS/git 探测用固定闭包表（不触碰真实环境）。

use std::collections::{BTreeMap, BTreeSet, HashMap};

use callwarden_core::daemon::identity::git_probe::{RepoIdentity, RepoKind};
use callwarden_core::daemon::identity::path_canon::PathError;
use callwarden_core::daemon::identity::register_decision::EligibilityPolicy;
use callwarden_core::daemon::migration::workspace_merge::{
    dedupe_legacy_workspaces, GovernanceReferences, LegacySource, LegacyWorkspaceRow,
    MergeEnvironment, TombstoneReason,
};

// ============================================
// 注入式环境
// ============================================

fn policy() -> EligibilityPolicy {
    EligibilityPolicy {
        temp_dirs: vec!["/tmp".to_string()],
        program_dirs: vec!["/prog".to_string()],
        data_root: "/data_root".to_string(),
    }
}

/// repo 探测表：identity_key, is_worktree, toplevel。
fn probe_table() -> HashMap<String, (String, bool, Option<String>)> {
    HashMap::from([
        (
            "/repo/main".to_string(),
            ("gitmain".to_string(), false, Some("/repo/main".to_string())),
        ),
        (
            "/repo/wt".to_string(),
            ("gitmain".to_string(), true, Some("/repo/wt".to_string())),
        ),
        (
            "/repo/testcode/third".to_string(),
            ("third".to_string(), false, Some("/repo/testcode/third".to_string())),
        ),
        (
            "/plainworld".to_string(),
            ("plainworld".to_string(), false, None),
        ),
        (
            "/plainworld2".to_string(),
            ("plainworld2".to_string(), false, None),
        ),
    ])
}

fn exists(root: &str) -> bool {
    matches!(
        root,
        "/repo/main" | "/repo/wt" | "/repo/testcode/third" | "/plainworld" | "/plainworld2"
    )
}

fn make_env() -> MergeEnvironment<'static> {
    let policy: &'static EligibilityPolicy = Box::leak(Box::new(policy()));
    let canonicalize: &'static dyn Fn(&str) -> Result<String, PathError> =
        &|s: &str| Ok(s.to_string());
    let exists_fn: &'static dyn Fn(&str) -> bool = &|root: &str| exists(root);
    let identify: &'static dyn Fn(&str) -> Result<RepoIdentity, PathError> = &|root: &str| {
        probe_table().get(root).map_or_else(
            || Err(PathError::new("E_TEST_PROBE", "fixture missing")),
            |(identity_key, is_worktree, toplevel)| Ok(RepoIdentity {
                kind: if toplevel.is_some() { RepoKind::Git } else { RepoKind::Plain },
                identity_key: identity_key.clone(),
                toplevel: toplevel.clone(),
                common_dir: Some(format!("{root}/.git")),
                git_dir: Some(if *is_worktree {
                    format!("{root}/.git/worktrees/wt")
                } else {
                    format!("{root}/.git")
                }),
                superproject: None,
                head_commit: None,
                head_ref: None,
                hash_algo: None,
                origin_key: None,
            }),
        )
    };
    MergeEnvironment {
        policy,
        canonicalize,
        exists: exists_fn,
        identify,
    }
}

fn row(id: i64, source: LegacySource, raw_root: &str) -> LegacyWorkspaceRow {
    LegacyWorkspaceRow {
        id,
        source,
        raw_root: raw_root.to_string(),
        recorded_cwd: None,
        owner_key: "SID-R".to_string(),
    }
}

fn refs_of(pairs: &[(i64, u64)], dangling: &[i64]) -> GovernanceReferences {
    GovernanceReferences {
        counts: pairs.iter().copied().collect::<BTreeMap<i64, u64>>(),
        dangling_ids: dangling.iter().copied().collect::<BTreeSet<i64>>(),
    }
}

fn reason_of(plan: &callwarden_core::daemon::migration::workspace_merge::MergePlan, id: i64) -> TombstoneReason {
    plan.tombstones
        .iter()
        .find(|t| t.id == id)
        .map(|t| t.reason)
        .unwrap_or_else(|| panic!("id {id} 应为终局 tombstone"))
}

// ============================================
// 五种 reason（Req 17.9 主线 + 17.5/17.6）
// ============================================

/// Req 17.9：相对路径（如旧 id 908 的 root `.`）→ `relative_path`；
/// 有 recorded_cwd 时按 cwd 解析后再判定。
#[test]
fn reason_relative_path() {
    let env = make_env();
    let rows = vec![
        row(908, LegacySource::MainDbWorkspaces, "."),                       // 无 cwd
        LegacyWorkspaceRow { id: 909, source: LegacySource::MainDbWorkspaces, raw_root: ".".into(), recorded_cwd: Some("/cwd".into()), owner_key: "SID-R".into() },
        LegacyWorkspaceRow { id: 910, source: LegacySource::DaemonRegistry, raw_root: "sub/dir".into(), recorded_cwd: Some("/cwd".into()), owner_key: "SID-R".into() },
    ];
    let plan = dedupe_legacy_workspaces(&rows, &refs_of(&[], &[]), &env);
    assert_eq!(reason_of(&plan, 908), TombstoneReason::RelativePath);
    // "/cwd/." 不存在且非容器 → path_missing（已解析出绝对路径，不再是 relative_path）
    assert_eq!(reason_of(&plan, 909), TombstoneReason::PathMissing);
    assert_eq!(reason_of(&plan, 910), TombstoneReason::PathMissing);
    // canonical 为 None（相对路径无根）
    let t = plan.tombstones.iter().find(|t| t.id == 908).unwrap();
    assert_eq!(t.canonical_root, None);
}

/// Req 17.9：根不存在且非容器 → `path_missing`（含曾经存在的 git 根）。
#[test]
fn reason_path_missing() {
    let env = make_env();
    let rows = vec![
        row(10, LegacySource::MainDbWorkspaces, "/repo/gone_repo"),  // 不在探测表
        row(11, LegacySource::DaemonRegistry, "/nowhere/plain"),     // 未知根
    ];
    let plan = dedupe_legacy_workspaces(&rows, &refs_of(&[(10, 2)], &[]), &env);
    assert_eq!(reason_of(&plan, 10), TombstoneReason::PathMissing);
    assert_eq!(reason_of(&plan, 11), TombstoneReason::PathMissing);
    // 治理绑定保留标记
    let t = plan.tombstones.iter().find(|t| t.id == 10).unwrap();
    assert!(t.referenced_by_governance);
    assert!(t.canonical_root.as_deref().is_some());
}

/// Req 17.9：容器目录（其他登记根严格位于其下）→ `nested_scope`，
/// 且优先于 exists 判定（容器即使不存在也归 nested_scope）。
#[test]
fn reason_nested_scope_container() {
    let env = make_env();
    let rows = vec![
        row(20, LegacySource::DaemonRegistry, "/plainworld"),        // plain 容器（有子根）
        row(21, LegacySource::MainDbWorkspaces, "/plainworld/gone"), // 容器内缺失根
        row(22, LegacySource::MainDbWorkspaces, "/plainworld2"),     // 无子根的 plain 目录 → 正常 view
    ];
    let plan = dedupe_legacy_workspaces(&rows, &refs_of(&[(22, 1)], &[]), &env);
    assert_eq!(reason_of(&plan, 20), TombstoneReason::NestedScope);
    // 子根行本身：不存在且其下无根 → path_missing
    assert_eq!(reason_of(&plan, 21), TombstoneReason::PathMissing);
    // 无子根的 plain 目录不是容器 → 正常 view（kind=plain）
    let v22 = plan.views.iter().find(|v| v.survivor_id == 22).expect("plain view");
    assert_eq!(v22.repo_kind, "plain");
    assert_eq!(v22.scope_prefix, "");
}

/// Req 17.6：temp 目录、`*_ws` 命名、数据根内部 → `test_residue`；
/// 治理行原样保留（计划不产生任何治理行改写，仅标记清单）。
#[test]
fn reason_test_residue() {
    let env = make_env();
    let rows = vec![
        row(30, LegacySource::DaemonRegistry, "/tmp/build_ws"),     // `*_ws` 命名
        row(31, LegacySource::MainDbWorkspaces, "/tmp/plain"),      // temp 目录
        row(32, LegacySource::DaemonRegistry, "/data_root/inner"),  // 数据根内部
        row(33, LegacySource::MainDbWorkspaces, "/prog/install"),   // 程序目录（无关安装目录）
    ];
    let refs = refs_of(&[(30, 4), (31, 1)], &[]);
    let plan = dedupe_legacy_workspaces(&rows, &refs, &env);
    for id in [30, 31, 32, 33] {
        assert_eq!(reason_of(&plan, id), TombstoneReason::TestResidue, "id {id}");
    }
    // M-09 test_residue 清单 + 治理引用标记（Req 17.6/17.7：不改写治理行）
    let residue: std::collections::BTreeSet<i64> =
        plan.test_residue_ids.iter().copied().collect();
    assert_eq!(residue, [30, 31, 32, 33].into_iter().collect());
    let t30 = plan.tombstones.iter().find(|t| t.id == 30).unwrap();
    assert!(t30.referenced_by_governance);
    let t31 = plan.tombstones.iter().find(|t| t.id == 31).unwrap();
    assert!(t31.referenced_by_governance);
}

/// Req 17.5：被治理引用但两源都不存在的 id → `dangling_reference`
/// （M-09：补建 tombstone 恢复外键完整性）。
#[test]
fn reason_dangling_reference() {
    let env = make_env();
    let rows = vec![row(1, LegacySource::MainDbWorkspaces, "/repo/main")];
    let refs = refs_of(&[(1, 3), (1769, 7)], &[1769]);
    let plan = dedupe_legacy_workspaces(&rows, &refs, &env);
    let t = plan.tombstones.iter().find(|t| t.id == 1769).expect("dangling tombstone");
    assert_eq!(t.reason, TombstoneReason::DanglingReference);
    assert_eq!(t.source, None);
    assert_eq!(t.alias_of, None);
    assert_eq!(t.canonical_root, None);
    assert!(t.referenced_by_governance);
    // 引用 id 全映射（17.1 后半句）
    assert!(plan.unmapped_referenced_ids(&refs).is_empty());
}

// ============================================
// worktree 分支（Req 17.10）
// ============================================

/// Req 17.10：worktree 目录仍存在 → 独立 view（与主仓同 repo、worktree=true）；
/// 目录不存在 → tombstone（保留治理绑定）。
#[test]
fn worktree_branch_both_outcomes() {
    let env = make_env();
    let rows = vec![
        row(40, LegacySource::MainDbWorkspaces, "/repo/main"),
        row(41, LegacySource::DaemonRegistry, "/repo/wt"),      // 存在 → 独立 view
        row(42, LegacySource::DaemonRegistry, "/repo/wt_gone"), // 不存在 → tombstone
    ];
    let refs = refs_of(&[(42, 7)], &[]);
    let plan = dedupe_legacy_workspaces(&rows, &refs, &env);

    // 存在：独立 view，与主仓同 identity_key，worktree=true
    let wt = plan
        .views
        .iter()
        .find(|v| v.canonical_root == "/repo/wt")
        .expect("wt view");
    assert!(wt.worktree);
    assert_eq!(wt.repo_identity_key, "gitmain");
    assert_eq!(wt.survivor_id, 41);
    let main = plan.views.iter().find(|v| v.survivor_id == 40).unwrap();
    assert!(!main.worktree);
    assert_eq!(main.repo_identity_key, "gitmain");

    // 不存在：tombstone（path_missing），治理绑定保留
    let t42 = plan.tombstones.iter().find(|t| t.id == 42).expect("wt_gone tombstone");
    assert_eq!(t42.reason, TombstoneReason::PathMissing);
    assert!(t42.referenced_by_governance);
}

// ============================================
// testcode/ 分支（Req 17.11）
// ============================================

/// Req 17.11：`testcode/` 下的 legacy workspace → repo `data_class=external`，
/// 移出生产图谱；分派流程本身不变。
#[test]
fn testcode_branch_marks_external() {
    let env = make_env();
    let rows = vec![
        row(50, LegacySource::MainDbWorkspaces, "/repo/main"),
        row(51, LegacySource::DaemonRegistry, "/repo/testcode/third"),
    ];
    let refs = refs_of(&[(51, 2)], &[]);
    let plan = dedupe_legacy_workspaces(&rows, &refs, &env);
    let view = plan
        .views
        .iter()
        .find(|v| v.canonical_root == "/repo/testcode/third")
        .expect("testcode view");
    assert_eq!(view.repo_data_class, "external");
    assert_eq!(plan.external_repo_identity_keys, vec!["third".to_string()]);
    // 主仓保持 production
    let main = plan.views.iter().find(|v| v.survivor_id == 50).unwrap();
    assert_eq!(main.repo_data_class, "production");
    // testcode 行不是 test_residue（分派正常，只是 repo 数据类别不同）
    assert!(!plan.test_residue_ids.contains(&51));
}

// ============================================
// Req 17.4：非存活行 alias_of 指向存活 id（tombstone 承接外键）
// ============================================

/// Req 17.4：同根多行合并 → 非存活行进 `workspace_aliases` 且保留为
/// tombstone 行（alias_of=存活 id）；治理外键无需改写。
#[test]
fn alias_rows_map_to_survivor_with_alias_of() {
    let env = make_env();
    let rows = vec![
        row(60, LegacySource::MainDbWorkspaces, "/repo/main"),
        row(61, LegacySource::DaemonRegistry, "/repo/main"),
        row(62, LegacySource::DaemonRegistry, "/repo/main"),
    ];
    let refs = refs_of(&[(61, 5)], &[]);
    let plan = dedupe_legacy_workspaces(&rows, &refs, &env);
    assert_eq!(plan.views.len(), 1);
    assert_eq!(plan.views[0].survivor_id, 61, "引用最多者存活（Req 17.3）");
    let alias_tombs = plan.alias_tombstones();
    assert_eq!(alias_tombs.len(), 2);
    for t in &alias_tombs {
        assert_eq!(t.alias_of, Some(61));
        assert_eq!(t.canonical_root.as_deref(), Some("/repo/main"));
    }
    let aliases = plan.aliases();
    assert_eq!(aliases.len(), 2);
    assert!(aliases.iter().all(|(_, _, survivor, _, reason)| *survivor == 61 && reason == "path_alias"));
}
