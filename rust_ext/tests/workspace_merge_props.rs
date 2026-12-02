//! 合并计划属性测试（tasks.md 7.5 / Property 20 CP-20、Property 21 CP-21，
//! Requirements 17.1、17.2、17.3）
//!
//! 被测对象：`callwarden_core::daemon::migration::workspace_merge::dedupe_legacy_workspaces`。
//!
//! - **CP-20 合并计划完备**：∀ 输入行集合 R，每行恰好分入一个桶；被治理引用的每个
//!   id 都映射到某个 view 或 tombstone（∀ 随机场景断言）；
//! - **CP-21 合并计划确定**：∀ R 的任意排列，输出相同计划（同一场景 ≥12 个随机排列
//!   两两相等，含存活 id 选择与输入顺序无关）；
//! - **Req 17.3 存活 id 规则**：每个 view 桶的存活 id = 治理引用最多者，并列取最小 id
//!   （由独立期望函数重算并与计划对照，防止实现与断言同源）。
//!
//! 本文件不引入 proptest 依赖（`Cargo.toml` 不在本 step 白名单），沿用
//! `digest_props.rs` 的固定种子确定性伪随机 + 多轮迭代模式：失败时可按种子与迭代号
//! 复现。FS/git 探测用固定闭包表（不触碰真实环境）。

use std::collections::{BTreeSet, HashMap};

use callwarden_core::daemon::identity::git_probe::{RepoIdentity, RepoKind};
use callwarden_core::daemon::identity::path_canon::PathError;
use callwarden_core::daemon::identity::register_decision::EligibilityPolicy;
use callwarden_core::daemon::migration::workspace_merge::{
    dedupe_legacy_workspaces, GovernanceReferences, LegacySource, LegacyWorkspaceRow,
    MergeEnvironment, MergePlan,
};

// ============================================
// 确定性伪随机（失败可复现）
// ============================================

struct Lcg(u64);

impl Lcg {
    fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(2862933555777941757).wrapping_add(3037000493))
    }

    fn next_u64(&mut self) -> u64 {
        // Numerical Recipes LCG 常量
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        self.0 >> 11
    }

    fn below(&mut self, upper: u64) -> usize {
        if upper == 0 { 0 } else { (self.next_u64() % upper) as usize }
    }
}

// ============================================
// 固定场景世界（注入闭包表）
// ============================================

/// 根池：覆盖 §8.3 的全部类别（路径别名组、worktree、嵌套子目录、容器、缺失、
/// temp 测试残留、`*_ws`、testcode 第三方仓、数据根内部）。
const ROOTS: [&str; 12] = [
    "/repo/main",        // git 主仓（别名组 anchor，id 1）
    "/repo/mirror",      // 同仓另一 checkout 写法（路径别名）
    "/repo/rust_ext",    // 嵌套子目录 → scoped_view
    "/repo/wt1",         // worktree，目录存在 → 独立 view
    "/repo/wt2",         // worktree，目录不存在 → tombstone
    "/plainworld",       // 非 git 目录（含已登记子仓）→ 容器 tombstone
    "/plainworld/gone",  // 容器内缺失根
    "/tmp/t_ws",         // `*_ws` 测试残留
    "/tmp/plain",        // temp 目录残留
    "/repo/testcode/third", // testcode/ 第三方仓 → external
    "/repo/lost",        // 存在过的 git 根，现在不存在 → path_missing
    "/data_root/inner",  // 数据根内部 → test_residue
];

/// 每个根的 repo 探测结果：(identity_key, is_worktree, toplevel)。
fn probe_result(root: &str) -> Option<(String, bool, Option<String>)> {
    match root {
        "/repo/main" => Some(("gitmain".into(), false, Some("/repo/main".into()))),
        "/repo/mirror" => Some(("gitmain".into(), false, Some("/repo/main".into()))),
        "/repo/rust_ext" => Some(("gitmain".into(), false, Some("/repo/main".into()))),
        "/repo/wt1" => Some(("gitmain".into(), true, Some("/repo/wt1".into()))),
        "/repo/wt2" => Some(("gitmain".into(), true, Some("/repo/wt2".into()))),
        "/repo/testcode/third" => Some(("third".into(), false, Some("/repo/testcode/third".into()))),
        // plainworld 是非 git 目录：真实 identify_repo 返回 plain 形态
        "/plainworld" => Some(("plainworld".into(), false, None)),
        // 其余根：不存在或不可探测 → Err
        _ => None,
    }
}

fn exists(root: &str) -> bool {
    matches!(
        root,
        "/repo/main"
            | "/repo/mirror"
            | "/repo/rust_ext"
            | "/repo/wt1"
            | "/plainworld"
            | "/tmp/t_ws"
            | "/tmp/plain"
            | "/repo/testcode/third"
            | "/data_root/inner"
    )
}

fn policy() -> EligibilityPolicy {
    EligibilityPolicy {
        temp_dirs: vec!["/tmp".to_string()],
        program_dirs: vec![],
        data_root: "/data_root".to_string(),
    }
}

/// 注入式环境（与 lib 单测同构；规范化为恒等）。策略与闭包 `Box::leak` 固定为
/// `'static`（一次性测试进程内可接受，进程退出即回收）。
fn make_env() -> MergeEnvironment<'static> {
    let policy: &'static EligibilityPolicy = Box::leak(Box::new(policy()));
    let canonicalize: &'static dyn Fn(&str) -> Result<String, PathError> =
        &|s: &str| Ok(s.to_string());
    let exists_fn: &'static dyn Fn(&str) -> bool = &|root: &str| exists(root);
    let identify: &'static dyn Fn(&str) -> Result<RepoIdentity, PathError> = &|root: &str| {
        probe_result(root).map_or_else(
            || Err(PathError::new("E_TEST_PROBE", "fixture missing")),
            |(identity_key, is_worktree, toplevel)| {
                Ok(RepoIdentity {
                    kind: if toplevel.is_some() { RepoKind::Git } else { RepoKind::Plain },
                    identity_key,
                    toplevel,
                    common_dir: Some(format!("{}/.git", root)),
                    git_dir: Some(if is_worktree {
                        format!("{root}/.git/worktrees/wt")
                    } else {
                        format!("{root}/.git")
                    }),
                    superproject: None,
                    head_commit: None,
                    head_ref: None,
                    hash_algo: None,
                    origin_key: None,
                })
            },
        )
    };
    MergeEnvironment {
        policy,
        canonicalize,
        exists: exists_fn,
        identify,
    }
}

/// 按种子生成随机行集合：每行从根池随机取根，id 唯一，来源随机。
fn gen_rows(rng: &mut Lcg, round: usize) -> Vec<LegacyWorkspaceRow> {
    let count = 8 + rng.below(8); // 8..15 行
    let mut used_ids: BTreeSet<i64> = BTreeSet::new();
    let mut rows = Vec::with_capacity(count);
    while rows.len() < count {
        let id = 1 + rng.below(60) as i64;
        if !used_ids.insert(id) {
            continue;
        }
        let source = if rng.below(2) == 0 {
            LegacySource::MainDbWorkspaces
        } else {
            LegacySource::DaemonRegistry
        };
        // 60% 概率直接用根池；40% 概率带 recorded_cwd 的相对路径或未知根
        let raw_root = if rng.below(10) < 6 {
            ROOTS[rng.below(ROOTS.len() as u64)].to_string()
        } else if rng.below(2) == 0 {
            format!("./rel_{round}_{}", rows.len())
        } else {
            format!("/nowhere/{}", rows.len())
        };
        let recorded_cwd = if raw_root.starts_with('.') {
            Some(ROOTS[rng.below(ROOTS.len() as u64)].to_string())
        } else {
            None
        };
        rows.push(LegacyWorkspaceRow {
            id,
            source,
            raw_root,
            recorded_cwd,
            owner_key: "SID-PROP".to_string(),
        });
    }
    rows
}

/// 按种子生成治理引用：随机挑行给引用数；随机补少量 dangling id。
fn gen_refs(rng: &mut Lcg, rows: &[LegacyWorkspaceRow]) -> GovernanceReferences {
    let mut counts: std::collections::BTreeMap<i64, u64> = Default::default();
    for row in rows {
        if rng.below(3) != 0 {
            counts.insert(row.id, rng.below(12) as u64);
        }
    }
    let mut dangling_ids = BTreeSet::new();
    if rng.below(2) == 0 {
        dangling_ids.insert(1000 + rng.below(100) as i64);
    }
    GovernanceReferences { counts, dangling_ids }
}

/// 确定性洗牌（Fisher–Yates，LCG 驱动）。
fn shuffle<T>(rng: &mut Lcg, items: &mut [T]) {
    for i in (1..items.len()).rev() {
        let j = rng.below((i + 1) as u64) as usize;
        items.swap(i, j);
    }
}

/// 期望存活 id 独立重算（Req 17.3）：桶内引用最多者，并列取最小 id，
/// 再并列按来源 main_db_workspaces < daemon_registry。
fn expected_survivor(
    members: &[&LegacyWorkspaceRow],
    refs: &GovernanceReferences,
) -> (i64, LegacySource) {
    let rank = |s: LegacySource| match s {
        LegacySource::MainDbWorkspaces => 0u8,
        LegacySource::DaemonRegistry => 1u8,
    };
    let mut best = members[0];
    for m in &members[1..] {
        let (ri, si) = (refs.refs_of(best.id), rank(best.source));
        let (rj, sj) = (refs.refs_of(m.id), rank(m.source));
        if rj > ri || (rj == ri && (m.id < best.id || (m.id == best.id && sj < si))) {
            best = m;
        }
    }
    (best.id, best.source)
}

// ============================================
// 属性测试
// ============================================

const SEED: u64 = 0xC0FFEE;
const ROUNDS: usize = 64;
const PERMUTATIONS: usize = 12;

#[test]
fn property_20_merge_plan_is_complete() {
    let mut rng = Lcg::new(SEED);
    for round in 0..ROUNDS {
        let rows = gen_rows(&mut rng, round);
        let refs = gen_refs(&mut rng, &rows);
        let env = make_env();
        let plan = dedupe_legacy_workspaces(&rows, &refs, &env);

        // (a) 每行恰好一个桶：contains_row 为真，且成员+tombstone 总数 = 行数
        for row in &rows {
            assert!(
                plan.contains_row(row.source, row.id),
                "round {round}: 行 {:?}#{} 未入任何桶",
                row.source,
                row.id
            );
        }
        let member_count: usize = plan.views.iter().map(|v| v.members.len()).sum();
        let tomb_count = plan
            .tombstones
            .iter()
            .filter(|t| t.source.is_some())
            .count();
        assert_eq!(
            member_count + tomb_count,
            rows.len(),
            "round {round}: 桶成员总数与行数不符"
        );

        // (b) 被治理引用的每个 id 都映射到 view 成员或 tombstone（含 dangling）
        let unmapped = plan.unmapped_referenced_ids(&refs);
        assert!(
            unmapped.is_empty(),
            "round {round}: 治理引用 id 未映射：{unmapped:?}"
        );

        // (c) 同一 view 桶成员的 (canonical_root, scope_prefix) 一致且唯一
        let mut view_keys: Vec<(String, String)> = plan
            .views
            .iter()
            .map(|v| (v.canonical_root.clone(), v.scope_prefix.clone()))
            .collect();
        view_keys.sort();
        let before = view_keys.len();
        view_keys.dedup();
        assert_eq!(before, view_keys.len(), "round {round}: view 键重复");
    }
}

#[test]
fn property_21_merge_plan_is_deterministic() {
    let mut rng = Lcg::new(SEED.wrapping_add(1));
    for round in 0..ROUNDS {
        let rows = gen_rows(&mut rng, round);
        let refs = gen_refs(&mut rng, &rows);
        let env = make_env();
        let baseline = dedupe_legacy_workspaces(&rows, &refs, &env);
        for perm in 0..PERMUTATIONS {
            let mut shuffled = rows.clone();
            shuffle(&mut rng, &mut shuffled);
            let plan = dedupe_legacy_workspaces(&shuffled, &refs, &env);
            assert_eq!(
                plan, baseline,
                "round {round} perm {perm}: 排列改变导致计划不同（CP-21）"
            );
        }
    }
}

#[test]
fn property_survivor_selection_follows_requirement_17_3() {
    let mut rng = Lcg::new(SEED.wrapping_add(2));
    for round in 0..ROUNDS {
        let rows = gen_rows(&mut rng, round);
        let refs = gen_refs(&mut rng, &rows);
        let env = make_env();
        let plan = dedupe_legacy_workspaces(&rows, &refs, &env);

        for view in &plan.views {
            // 反查桶内成员对应的输入行（计划成员只含 id/source/raw_root）
            let member_rows: Vec<LegacyWorkspaceRow> = view
                .members
                .iter()
                .map(|m| LegacyWorkspaceRow {
                    id: m.id,
                    source: m.source,
                    raw_root: m.raw_root.clone(),
                    recorded_cwd: None,
                    owner_key: String::new(),
                })
                .collect();
            let member_refs: Vec<&LegacyWorkspaceRow> = member_rows.iter().collect();
            let (expected_id, expected_source) = expected_survivor(&member_refs, &refs);
            assert_eq!(
                (view.survivor_id, view.survivor_source),
                (expected_id, expected_source),
                "round {round}: view {}/{} 存活 id 不符 Req 17.3",
                view.canonical_root,
                view.scope_prefix
            );
        }
    }
}

#[test]
fn property_merge_plan_invariants_hold_for_canonical_fixture() {
    // 固定典型场景的全量不变式（含 §8.3 各类别的处置正确性，与 lib 单测互补）：
    // 11 行覆盖根池全部类别；两行同根构成路径别名组（引用数差异）。
    let rows = vec![
        LegacyWorkspaceRow { id: 1, source: LegacySource::MainDbWorkspaces, raw_root: "/repo/main".into(), recorded_cwd: None, owner_key: "SID".into() },
        LegacyWorkspaceRow { id: 2, source: LegacySource::DaemonRegistry, raw_root: "/repo/main".into(), recorded_cwd: None, owner_key: "SID".into() },
        LegacyWorkspaceRow { id: 3, source: LegacySource::MainDbWorkspaces, raw_root: "/repo/main".into(), recorded_cwd: None, owner_key: "SID".into() },
        LegacyWorkspaceRow { id: 4, source: LegacySource::DaemonRegistry, raw_root: "/repo/rust_ext".into(), recorded_cwd: None, owner_key: "SID".into() },
        LegacyWorkspaceRow { id: 5, source: LegacySource::MainDbWorkspaces, raw_root: "/repo/wt1".into(), recorded_cwd: None, owner_key: "SID".into() },
        LegacyWorkspaceRow { id: 6, source: LegacySource::MainDbWorkspaces, raw_root: "/repo/wt2".into(), recorded_cwd: None, owner_key: "SID".into() },
        LegacyWorkspaceRow { id: 7, source: LegacySource::DaemonRegistry, raw_root: "/plainworld".into(), recorded_cwd: None, owner_key: "SID".into() },
        LegacyWorkspaceRow { id: 8, source: LegacySource::DaemonRegistry, raw_root: "/tmp/t_ws".into(), recorded_cwd: None, owner_key: "SID".into() },
        LegacyWorkspaceRow { id: 9, source: LegacySource::MainDbWorkspaces, raw_root: "/repo/testcode/third".into(), recorded_cwd: None, owner_key: "SID".into() },
        LegacyWorkspaceRow { id: 10, source: LegacySource::MainDbWorkspaces, raw_root: "/repo/lost".into(), recorded_cwd: None, owner_key: "SID".into() },
        LegacyWorkspaceRow { id: 11, source: LegacySource::DaemonRegistry, raw_root: "/data_root/inner".into(), recorded_cwd: None, owner_key: "SID".into() },
        LegacyWorkspaceRow { id: 12, source: LegacySource::MainDbWorkspaces, raw_root: "/plainworld/gone".into(), recorded_cwd: None, owner_key: "SID".into() },
    ];
    let refs = GovernanceReferences {
        counts: HashMap::from([
            (1i64, 9u64),
            (2i64, 4u64),
            (3i64, 1u64),
            (6i64, 7u64),
            (8i64, 3u64),
        ])
        .into_iter()
        .collect(),
        dangling_ids: BTreeSet::from([555i64]),
    };
    let env = make_env();
    let plan: MergePlan = dedupe_legacy_workspaces(&rows, &refs, &env);

    // CP-20
    for row in &rows {
        assert!(plan.contains_row(row.source, row.id));
    }
    assert!(plan.unmapped_referenced_ids(&refs).is_empty());

    // 存活 id：同根组（/repo/main 两行 + mirror 别名行同 view 桶）引用最多者 1
    let main_view = plan
        .views
        .iter()
        .find(|v| v.canonical_root == "/repo/main")
        .expect("主仓 view");
    assert_eq!(main_view.survivor_id, 1);

    // 别名行 + alias tombstone 派生（Req 17.4）：同根第三行 id 3 指向存活 id 1
    let aliases = plan.aliases();
    assert!(aliases.iter().any(|(s, k, w, _, _)| *w == 1 && k == "3" && *s == LegacySource::MainDbWorkspaces),
        "同根别名行应指向存活 id 1 的别名条目");

    // worktree 两分支（Req 17.10）：wt1 独立 view；wt2 tombstone 且引用保留
    assert!(plan.views.iter().any(|v| v.canonical_root == "/repo/wt1" && v.worktree));
    let wt2 = plan.tombstones.iter().find(|t| t.id == 6).expect("wt2 tombstone");
    assert_eq!(callwarden_core::daemon::migration::workspace_merge::TombstoneReason::PathMissing, wt2.reason);
    assert!(wt2.referenced_by_governance);

    // 容器（Req 17.9）：plainworld 为 plain 且有子根 → nested_scope
    let pw = plan
        .tombstones
        .iter()
        .find(|t| t.id == 7)
        .expect("plainworld tombstone");
    assert_eq!(
        callwarden_core::daemon::migration::workspace_merge::TombstoneReason::NestedScope,
        pw.reason
    );

    // testcode external（Req 17.11）
    assert_eq!(plan.external_repo_identity_keys, vec!["third".to_string()]);

    // test_residue 清单（Req 17.6）：t_ws + data_root/inner
    assert!(plan.test_residue_ids.contains(&8));
    assert!(plan.test_residue_ids.contains(&11));

    // dangling（Req 17.5）
    let dangling = plan.tombstones.iter().find(|t| t.id == 555).expect("dangling");
    assert_eq!(
        callwarden_core::daemon::migration::workspace_merge::TombstoneReason::DanglingReference,
        dangling.reason
    );
}


