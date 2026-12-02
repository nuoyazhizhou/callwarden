//! 遗留 workspace 合并去重计划 `dedupe_legacy_workspaces`（tasks.md 7.3 / design §6.4、§8.3）
//!
//! 设计基线：`.kiro/specs/architecture-adr-convergence/design.md` §6.4（纯函数过程）
//! 与 §8.3（合并去重策略）。Requirements 覆盖：17.1、17.3、17.4、17.5、17.6、17.7、
//! 17.9、17.10、17.11（17.2 由 CP-21 确定性保证，17.12 由 tasks.md 7.4 确认门承接）。
//!
//! **纯函数契约**（§6.4）：只读输入、输出计划、不写库、不改写任何治理行
//! （Requirement 17.7 的前提：治理外键值无需改写，非存活 id 以 tombstone +
//! `workspace_aliases` 承接）。真实 FS/git 探测通过 [`MergeEnvironment`] 注入：
//! 测试用固定闭包，生产用 [`MergeEnvironment::production`]（接线 S1 的
//! `identity::path_canon` / `identity::git_probe` / `register_decision::EligibilityPolicy`）。
//!
//! 判定顺序（§6.4 循环 + Requirement 17.9 的容器优先）：
//!
//! 1. 规范化失败（相对路径且无记录 cwd）→ tombstone `relative_path`；
//! 2. 容器目录（其他行的根严格位于其下）→ tombstone `nested_scope`（Req 17.9：
//!    path_missing 只在「不存在且不是容器」时使用，容器即使不存在也归 nested_scope）；
//! 3. 根不存在 → 不合格（temp/program/data_root/`*_ws`）时 `test_residue`，
//!    否则 `path_missing`；
//! 4. 根存在但不合格 → `test_residue`（§8.3：Temp、`*_ws`、无关安装目录；
//!    安装目录由调用方扩展 `EligibilityPolicy.program_dirs` 表达）；
//! 5. 否则 identify → 按 `scope_prefix` 与 git_dir/common_dir 分派
//!    `nested_scope`（scoped_view）/`worktree_of`（worktree）/`path_alias`；
//! 6. `testcode/` 下的行：repo 标记 `data_class=external`（Req 17.11），
//!    分派流程不变；
//! 7. 每 view 桶选存活 id：治理引用最多者，并列取最小 id（Req 17.3）；
//!    非存活行 → `workspace_aliases` 条目 + tombstone 行（`alias_of` 指向存活 id，
//!    §6.4 说明段）；
//! 8. 被治理引用但两源都不存在的 id → tombstone `dangling_reference`（Req 17.5）。
//!
//! 输出全表排序，与输入排列无关（CP-21 / Requirement 17.2）。

use std::collections::{BTreeMap, BTreeSet};

use crate::daemon::identity::git_probe::{identify_repo, RepoIdentity};
use crate::daemon::identity::path_canon::{canonicalize_root, PathError};
use crate::daemon::identity::register_decision::{is_under, relative_under, EligibilityPolicy};

// ============================================
// 输入
// ============================================

/// 遗留 workspace 的来源表（design §8.3：主库 `workspaces` 30 行 +
/// daemon 注册表 `daemon_workspaces` 250 行）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum LegacySource {
    /// 主库 `workspaces`（旧 id 即治理外键曾经指向的 id 空间）
    MainDbWorkspaces,
    /// daemon 注册表 `daemon_workspaces`
    DaemonRegistry,
}

impl LegacySource {
    /// 与 `workspace_aliases.legacy_source` 列一致的字符串。
    pub fn as_str(self) -> &'static str {
        match self {
            LegacySource::MainDbWorkspaces => "main_db_workspaces",
            LegacySource::DaemonRegistry => "daemon_registry",
        }
    }
}

/// 一条遗留 workspace 行（§6.4 `LegacyWorkspaceRow`）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LegacyWorkspaceRow {
    /// 旧 id（主库 `workspaces.id` 或注册表 id；永不改变）
    pub id: i64,
    /// 来源表
    pub source: LegacySource,
    /// 旧写法原样（`raw_root`，供审计与 `raw_root` 列）
    pub raw_root: String,
    /// 相对路径的解析参照（旧记录的 cwd；无则规范化失败）
    pub recorded_cwd: Option<String>,
    /// OS 用户键
    pub owner_key: String,
}

/// 治理引用计数（§6.4 存活 id 选择与 M-09 悬空检测的输入）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GovernanceReferences {
    /// legacy id → 治理表（绑定/外键）引用数
    pub counts: BTreeMap<i64, u64>,
    /// 被治理表引用但两张来源表都不存在的 id（M-09）
    pub dangling_ids: BTreeSet<i64>,
}

impl GovernanceReferences {
    /// 某 legacy id 的治理引用数（未收录为 0）。
    pub fn refs_of(&self, id: i64) -> u64 {
        self.counts.get(&id).copied().unwrap_or(0)
    }
}

// ============================================
// 环境注入
// ============================================

/// 合并计划的环境探测（纯函数与真实 FS/git 的唯一交界面）。
pub struct MergeEnvironment<'a> {
    /// 根资格策略（temp/program/data_root；无关安装目录由调用方扩展 program_dirs）
    pub policy: &'a EligibilityPolicy,
    /// 路径规范化（生产：[`canonicalize_root`]）
    pub canonicalize: &'a dyn Fn(&str) -> Result<String, PathError>,
    /// 目录存在性（生产：`std::fs::metadata(..).map(|m| m.is_dir())`）
    pub exists: &'a dyn Fn(&str) -> bool,
    /// repo 身份探测（生产：[`identify_repo`]）
    pub identify: &'a dyn Fn(&str) -> Result<RepoIdentity, PathError>,
}

impl<'a> MergeEnvironment<'a> {
    /// 生产环境：接线 S1 的路径规范化 / git 探测 / 资格策略。
    pub fn production(policy: &'a EligibilityPolicy) -> Self {
        Self {
            policy,
            canonicalize: &canonicalize_root,
            exists: &|root| std::fs::metadata(root).map(|m| m.is_dir()).unwrap_or(false),
            identify: &identify_repo,
        }
    }
}

// ============================================
// 输出
// ============================================

/// 终局 tombstone 的 reason（Requirement 17.4/17.5/17.9 的五种）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum TombstoneReason {
    /// 测试残留（temp/`*_ws`/无关安装目录）；治理行原样保留（Req 17.6/17.7）
    TestResidue,
    /// 相对路径（如旧 id 908 的 root `.`）
    RelativePath,
    /// 根不存在且不是容器
    PathMissing,
    /// 容器目录（如 `C:\git_work`；用户需要时改建 project，§8.3）
    NestedScope,
    /// 被治理引用但两源都不存在（M-09，恢复外键完整性）
    DanglingReference,
}

impl TombstoneReason {
    /// 与迁移证据/`workspace_aliases.reason` 词汇一致的字符串。
    pub fn as_str(self) -> &'static str {
        match self {
            TombstoneReason::TestResidue => "test_residue",
            TombstoneReason::RelativePath => "relative_path",
            TombstoneReason::PathMissing => "path_missing",
            TombstoneReason::NestedScope => "nested_scope",
            TombstoneReason::DanglingReference => "dangling_reference",
        }
    }
}

/// 非存活行进入 `workspace_aliases` 的 reason（§6.4 分派三值）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum AliasReason {
    /// 同一 checkout 的路径别名
    PathAlias,
    /// 嵌套子目录（scoped_view）
    NestedScope,
    /// worktree
    WorktreeOf,
}

impl AliasReason {
    /// 与 `workspace_aliases.reason` 列一致的字符串。
    pub fn as_str(self) -> &'static str {
        match self {
            AliasReason::PathAlias => "path_alias",
            AliasReason::NestedScope => "nested_scope",
            AliasReason::WorktreeOf => "worktree_of",
        }
    }
}

/// view 桶中的一条成员行（存活行或别名行）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedViewMember {
    /// 旧 id
    pub id: i64,
    /// 来源表
    pub source: LegacySource,
    /// 旧写法原样
    pub raw_root: String,
    /// 非存活行进入 `workspace_aliases` 的 reason（存活行同样记录其分派依据）
    pub alias_reason: AliasReason,
}

/// 合并后的存活 view（§5.1 WorkspaceView 的迁移投影）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedView {
    /// `(canonical_root, scope_prefix)`（active 行唯一键，Req 10.9）
    pub canonical_root: String,
    pub scope_prefix: String,
    /// 存活 id（治理引用最多、并列最小）
    pub survivor_id: i64,
    /// 存活行来源
    pub survivor_source: LegacySource,
    /// repo 身份键（同一 identity_key 的行映射到同一 repo，§6.4 POSTCONDITION）
    pub repo_identity_key: String,
    /// repo 种类（`git` / `plain`）
    pub repo_kind: String,
    /// 是否 worktree（git_dir ≠ common_dir；独立 view，repo 与主仓相同，§8.3）
    pub worktree: bool,
    /// repo 数据类别（`production`；`testcode/` 下为 `external`，Req 17.11）
    pub repo_data_class: String,
    /// 桶内全部成员（存活行在内，按 id、来源排序）
    pub members: Vec<PlannedViewMember>,
}

/// 终局 tombstone 行（§5.1 kind=tombstone / status=tombstone）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedTombstone {
    /// 旧 id
    pub id: i64,
    /// 来源表；`dangling_reference` 行不在任何来源表中，为 `None`
    pub source: Option<LegacySource>,
    /// tombstone reason
    pub reason: TombstoneReason,
    /// 别名指向的存活 id；终局 tombstone 为 `None`
    pub alias_of: Option<i64>,
    /// 规范化根（`relative_path` 与 `dangling_reference` 为 `None`）
    pub canonical_root: Option<String>,
    /// 是否被治理表引用（M-09：test_residue / dangling 治理行原样保留，Req 17.6）
    pub referenced_by_governance: bool,
}

/// 合并计划（§6.4 `MergePlan`）。所有列表已排序，与输入排列无关。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MergePlan {
    /// 存活 view（按 canonical_root、scope_prefix 排序）
    pub views: Vec<PlannedView>,
    /// 终局 tombstone（按 source、id 排序；dangling 的 source 为 None 排最前）
    pub tombstones: Vec<PlannedTombstone>,
    /// `testcode/` 下的 repo 身份键 → `data_class=external`（Req 17.11）
    pub external_repo_identity_keys: Vec<String>,
    /// 测试残留 id 清单（M-09：记入迁移证据，查询层标记来源，Req 17.6）
    pub test_residue_ids: Vec<i64>,
}

impl MergePlan {
    /// 某行是否已归入计划的一个桶（CP-20 完备性的自查入口）。
    pub fn contains_row(&self, source: LegacySource, id: i64) -> bool {
        self.views.iter().any(|v| {
            v.members
                .iter()
                .any(|m| m.id == id && m.source == source)
        }) || self.tombstones.iter().any(|t| t.id == id && t.source == Some(source))
    }

    /// 非存活行派生的 `workspace_aliases` 条目（§6.4：写入别名表 + 保留 tombstone 行）。
    pub fn aliases(&self) -> Vec<(LegacySource, String, i64, String, String)> {
        // (legacy_source, legacy_key, workspace_id=survivor, raw_root, reason)
        let mut out = Vec::new();
        for view in &self.views {
            for m in &view.members {
                if m.id == view.survivor_id && m.source == view.survivor_source {
                    continue;
                }
                out.push((
                    m.source,
                    m.id.to_string(),
                    view.survivor_id,
                    m.raw_root.clone(),
                    m.alias_reason.as_str().to_string(),
                ));
            }
        }
        out.sort_by(|a, b| (a.0, a.1.clone(), a.2).cmp(&(b.0, b.1.clone(), b.2)));
        out
    }

    /// 非存活行派生的别名 tombstone 行（`kind=tombstone`、`alias_of` 指向存活 id）。
    pub fn alias_tombstones(&self) -> Vec<PlannedTombstone> {
        let mut out = Vec::new();
        for view in &self.views {
            for m in &view.members {
                if m.id == view.survivor_id && m.source == view.survivor_source {
                    continue;
                }
                out.push(PlannedTombstone {
                    id: m.id,
                    source: Some(m.source),
                    reason: TombstoneReason::RelativePath, // 占位：reason 由 aliases 承载
                    alias_of: Some(view.survivor_id),
                    canonical_root: Some(view.canonical_root.clone()),
                    referenced_by_governance: false,
                });
            }
        }
        out.sort_by(|a, b| (a.source, a.id).cmp(&(b.source, b.id)));
        out
    }

    /// 治理引用的每个 id 是否都映射到 view（含成员）或 dangling tombstone
    /// （§6.4 POSTCONDITION / Requirement 17.1 后半句）。返回未映射 id 列表，应为空。
    pub fn unmapped_referenced_ids(&self, refs: &GovernanceReferences) -> Vec<i64> {
        let mut mapped: BTreeSet<i64> = BTreeSet::new();
        for view in &self.views {
            for m in &view.members {
                mapped.insert(m.id);
            }
        }
        for t in &self.tombstones {
            if t.source.is_some() {
                mapped.insert(t.id);
            }
        }
        refs.dangling_ids.iter().for_each(|id| {
            mapped.insert(*id);
        });
        refs.counts
            .keys()
            .filter(|id| !mapped.contains(id))
            .copied()
            .collect()
    }
}

// ============================================
// 核心：dedupe_legacy_workspaces
// ============================================

/// 生成遗留 workspace 合并计划（§6.4 纯函数）。
///
/// POSTCONDITION（CP-20 / Requirement 17.1）：
/// - 每条输入行恰好出现在一个桶中（view 成员或终局 tombstone）；
/// - 同一 `identity_key` 的行映射到同一 repo；
/// - 被治理引用的每个 id 都映射到某个 view（含成员）或 `dangling_reference`
///   tombstone。
///
/// 确定性（CP-21 / Requirement 17.2/17.3）：输出全排序；存活 id = 治理引用最多者，
/// 并列取最小 id（再并列按来源 `main_db_workspaces` < `daemon_registry`）。
pub fn dedupe_legacy_workspaces(
    rows: &[LegacyWorkspaceRow],
    refs: &GovernanceReferences,
    env: &MergeEnvironment<'_>,
) -> MergePlan {
    // ---- Pass 1：规范化 + 存在性（§6.4 root ← try_canonicalize）----
    struct Resolved {
        row_index: usize,
        canonical: Option<String>,
        exists: bool,
    }
    let mut resolved = Vec::with_capacity(rows.len());
    for (index, row) in rows.iter().enumerate() {
        let raw = row.raw_root.trim();
        // 相对路径：有记录 cwd 才能解析（§6.4），否则直接归 relative_path
        let candidate = if is_relative(raw) {
            match &row.recorded_cwd {
                Some(cwd) => Some(format!("{}/{}", cwd.trim_end_matches('/'), raw)),
                None => None,
            }
        } else {
            Some(raw.to_string())
        };
        let canonical = candidate.and_then(|c| (env.canonicalize)(&c).ok());
        let exists = canonical
            .as_deref()
            .map(|c| (env.exists)(c))
            .unwrap_or(false);
        resolved.push(Resolved {
            row_index: index,
            canonical,
            exists,
        });
    }

    // ---- 容器判定（Req 17.9：nested_scope for a container directory）----
    // 某行规范化成功、本身不是 git 仓根，且任何其他行的根严格位于其下 → 容器
    // （§8.3 `C:\git_work` 案例）。git 仓根永不判容器：其下的嵌套行走 scoped_view；
    // 不可探测的根（不存在 / 探测失败）有子根时按容器处理（保守方向，确定性不变）。
    let mut identify_results: Vec<Option<RepoIdentity>> = rows
        .iter()
        .enumerate()
        .map(|(index, _)| {
            let r = &resolved[index];
            match (&r.canonical, r.exists) {
                (Some(canonical), true) => (env.identify)(canonical).ok(),
                _ => None,
            }
        })
        .collect();
    let mut is_container = vec![false; rows.len()];
    for a in &resolved {
        let Some(root_a) = &a.canonical else { continue };
        // git 仓根不是容器（identify 成功且 kind=Git）
        if matches!(
            identify_results[a.row_index].as_ref().map(|r| r.kind),
            Some(crate::daemon::identity::git_probe::RepoKind::Git)
        ) {
            continue;
        }
        for b in &resolved {
            if a.row_index == b.row_index {
                continue;
            }
            let Some(root_b) = &b.canonical else { continue };
            if is_under(root_a, root_b) {
                is_container[a.row_index] = true;
                break;
            }
        }
    }

    // ---- Pass 2：分桶（§6.4 判定顺序）----
    enum Bucket {
        View {
            canonical: String,
            prefix: String,
            repo: RepoIdentity,
            alias_reason: AliasReason,
            external: bool,
        },
        Tombstone {
            reason: TombstoneReason,
            canonical: Option<String>,
        },
    }
    let mut buckets: Vec<Bucket> = Vec::with_capacity(rows.len());
    let mut external_keys: BTreeSet<String> = BTreeSet::new();

    for item in &resolved {
        let row = &rows[item.row_index];
        let Some(canonical) = &item.canonical else {
            buckets.push(Bucket::Tombstone {
                reason: TombstoneReason::RelativePath,
                canonical: None,
            });
            continue;
        };
        // 容器优先（Req 17.9：path_missing 只给「不存在且非容器」的根）
        if is_container[item.row_index] {
            buckets.push(Bucket::Tombstone {
                reason: TombstoneReason::NestedScope,
                canonical: Some(canonical.clone()),
            });
            continue;
        }
        let eligible = env.policy.root_eligible(canonical) && !is_test_residue_name(canonical);
        if !item.exists {
            buckets.push(Bucket::Tombstone {
                reason: if eligible {
                    TombstoneReason::PathMissing
                } else {
                    TombstoneReason::TestResidue
                },
                canonical: Some(canonical.clone()),
            });
            continue;
        }
        if !eligible {
            buckets.push(Bucket::Tombstone {
                reason: TombstoneReason::TestResidue,
                canonical: Some(canonical.clone()),
            });
            continue;
        }
        let repo = match identify_results[item.row_index].take() {
            Some(repo) => repo,
            // fail-closed：身份探测失败按不可用根处理（保留治理绑定的 tombstone），
            // 计划呈现层（7.4）会把该行列入需人工核对项
            None => {
                buckets.push(Bucket::Tombstone {
                    reason: TombstoneReason::PathMissing,
                    canonical: Some(canonical.clone()),
                });
                continue;
            }
        };
        let prefix = match repo.toplevel.as_deref() {
            Some(toplevel) if toplevel == canonical => String::new(),
            Some(toplevel) => relative_under(toplevel, canonical).unwrap_or_default(),
            None => String::new(),
        };
        let alias_reason = if !prefix.is_empty() {
            AliasReason::NestedScope
        } else if matches!(
            (&repo.git_dir, &repo.common_dir),
            (Some(git_dir), Some(common_dir)) if git_dir != common_dir
        ) {
            AliasReason::WorktreeOf
        } else {
            AliasReason::PathAlias
        };
        let external = is_under_testcode(canonical);
        if external {
            external_keys.insert(repo.identity_key.clone());
        }
        buckets.push(Bucket::View {
            canonical: canonical.clone(),
            prefix,
            repo,
            alias_reason,
            external,
        });
    }

    // ---- view 分组与存活 id 选择（§6.4 choose_survivor）----
    fn source_rank(source: LegacySource) -> u8 {
        match source {
            LegacySource::MainDbWorkspaces => 0,
            LegacySource::DaemonRegistry => 1,
        }
    }

    let mut grouped: BTreeMap<(String, String), Vec<usize>> = BTreeMap::new();
    for (index, bucket) in buckets.iter().enumerate() {
        if let Bucket::View { canonical, prefix, .. } = bucket {
            grouped
                .entry((canonical.clone(), prefix.clone()))
                .or_default()
                .push(index);
        }
    }

    let mut views = Vec::new();
    for ((canonical, prefix), mut indexes) in grouped {
        // 排序保证确定性：引用数降序 → id 升序 → 来源次序
        indexes.sort_by(|&a, &b| {
            let (ia, sa) = (rows[a].id, source_rank(rows[a].source));
            let (ib, sb) = (rows[b].id, source_rank(rows[b].source));
            refs.refs_of(ib)
                .cmp(&refs.refs_of(ia))
                .then(ia.cmp(&ib))
                .then(sa.cmp(&sb))
        });
        let survivor_index = indexes[0];
        let survivor_row = &rows[survivor_index];
        let (survivor_repo, survivor_reason, external) = match &buckets[survivor_index] {
            Bucket::View { repo, alias_reason, external, .. } => (repo, *alias_reason, *external),
            _ => unreachable!("分组键只收 View 桶"),
        };
        let mut members: Vec<PlannedViewMember> = indexes
            .iter()
            .map(|&i| PlannedViewMember {
                id: rows[i].id,
                source: rows[i].source,
                raw_root: rows[i].raw_root.clone(),
                alias_reason: match &buckets[i] {
                    Bucket::View { alias_reason, .. } => *alias_reason,
                    _ => unreachable!(),
                },
            })
            .collect();
        members.sort_by(|a, b| (a.id, source_rank(a.source)).cmp(&(b.id, source_rank(b.source))));
        views.push(PlannedView {
            scope_prefix: prefix,
            survivor_id: survivor_row.id,
            survivor_source: survivor_row.source,
            repo_identity_key: survivor_repo.identity_key.clone(),
            repo_kind: survivor_repo.kind.as_str().to_string(),
            worktree: survivor_reason == AliasReason::WorktreeOf,
            repo_data_class: if external { "external" } else { "production" }.to_string(),
            members,
            canonical_root: canonical,
        });
    }

    // ---- 终局 tombstone（按 source、id 排序；dangling source=None 排最前）----
    let mut tombstones = Vec::new();
    for (index, bucket) in buckets.iter().enumerate() {
        if let Bucket::Tombstone { reason, canonical } = bucket {
            let row = &rows[index];
            tombstones.push(PlannedTombstone {
                id: row.id,
                source: Some(row.source),
                reason: *reason,
                alias_of: None,
                canonical_root: canonical.clone(),
                referenced_by_governance: refs.counts.contains_key(&row.id),
            });
        }
    }
    for id in &refs.dangling_ids {
        tombstones.push(PlannedTombstone {
            id: *id,
            source: None,
            reason: TombstoneReason::DanglingReference,
            alias_of: None,
            canonical_root: None,
            referenced_by_governance: true,
        });
    }
    tombstones.sort_by(|a, b| (a.source, a.id).cmp(&(b.source, b.id)));

    let test_residue_ids = tombstones
        .iter()
        .filter(|t| t.reason == TombstoneReason::TestResidue)
        .map(|t| t.id)
        .collect();

    MergePlan {
        views,
        tombstones,
        external_repo_identity_keys: external_keys.into_iter().collect(),
        test_residue_ids,
    }
}

// ============================================
// 辅助
// ============================================

/// Windows / POSIX 相对路径判断（有根：盘符路径或以 `/`、`\\` 开头；`is_absolute`
/// 在 Windows 上要求盘符前缀，会把 `/repo` 这类根相对路径误判为相对）。
fn is_relative(raw: &str) -> bool {
    !std::path::Path::new(raw).has_root()
}

/// `*_ws` 测试残留命名（design §8.3 M-07：「Temp 目录与 `*_ws` 测试残留」）。
fn is_test_residue_name(canonical_root: &str) -> bool {
    std::path::Path::new(canonical_root)
        .file_name()
        .and_then(|n| n.to_str())
        .map(|n| n.ends_with("_ws"))
        .unwrap_or(false)
}

/// 路径是否位于 `testcode/` 目录之下（Req 17.11）。
fn is_under_testcode(canonical_root: &str) -> bool {
    std::path::Path::new(canonical_root)
        .components()
        .any(|c| c.as_os_str().to_str() == Some("testcode"))
}

// ============================================
// 测试（注入固定闭包，不触碰真实 FS/git）
// ============================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::daemon::identity::git_probe::RepoKind;
    use crate::daemon::identity::path_canon::PathError;
    use crate::daemon::identity::register_decision::EligibilityPolicy;
    use std::collections::HashMap;

    const E_PROBE: &str = "E_TEST_PROBE";

    /// repo 探测 fixture：(identity_key, is_worktree, toplevel, error_code_ignored)。
    type RepoFixture = (String, bool, Option<String>, Option<String>);

    fn make_identify<'a>(
        repos: &'a HashMap<String, RepoFixture>,
    ) -> impl Fn(&str) -> Result<RepoIdentity, PathError> + 'a {
        move |root: &str| match repos.get(root) {
            Some((identity_key, is_worktree, toplevel, _error)) => Ok(RepoIdentity {
                kind: if toplevel.is_some() {
                    RepoKind::Git
                } else {
                    RepoKind::Plain
                },
                identity_key: identity_key.clone(),
                toplevel: toplevel.clone(),
                common_dir: Some(format!("{}/.git", toplevel.as_deref().unwrap_or(root))),
                git_dir: Some(if *is_worktree {
                    format!(
                        "{}/.git/worktrees/wt",
                        toplevel.as_deref().unwrap_or(root)
                    )
                } else {
                    format!("{}/.git", toplevel.as_deref().unwrap_or(root))
                }),
                superproject: None,
                head_commit: None,
                head_ref: None,
                hash_algo: None,
                origin_key: None,
            }),
            None => Err(PathError::new(E_PROBE, "unknown root fixture")),
        }
    }

    fn row(id: i64, source: LegacySource, raw_root: &str) -> LegacyWorkspaceRow {
        LegacyWorkspaceRow {
            id,
            source,
            raw_root: raw_root.to_string(),
            recorded_cwd: None,
            owner_key: "SID-1".to_string(),
        }
    }

    fn repo_of<'a>(plan: &'a MergePlan, identity_key: &str) -> &'a PlannedView {
        plan.views
            .iter()
            .find(|v| v.repo_identity_key == identity_key)
            .unwrap_or_else(|| panic!("应有 identity_key={identity_key} 的 view"))
    }

    /// CP-20 / Req 17.1：每行恰好入一个桶；治理引用 id 全部有映射。
    #[test]
    fn test_cp20_completeness() {
        let exists_map = HashMap::from([
            ("/repo/main".to_string(), true),
            ("/repo/alias_copy".to_string(), true),
            ("/repo/rust_ext".to_string(), true),
            ("/container".to_string(), true),
            ("/gone".to_string(), false),
        ]);
        let repos = HashMap::from([
            (
                "/repo/main".to_string(),
                ("gitmain".to_string(), false, Some("/repo/main".to_string()), None),
            ),
            (
                "/repo/alias_copy".to_string(),
                ("gitmain".to_string(), false, Some("/repo/main".to_string()), None),
            ),
            (
                "/repo/rust_ext".to_string(),
                ("gitmain".to_string(), false, Some("/repo/main".to_string()), None),
            ),
            ("/gone".to_string(), ("gone".to_string(), false, Some("/gone".to_string()), None)),
        ]);
        let policy = EligibilityPolicy {
            temp_dirs: vec!["/tmp".to_string()],
            program_dirs: vec!["/prog".to_string()],
            data_root: "/data_root".to_string(),
        };
        let canon = |s: &str| Ok::<String, PathError>(s.to_string());
        let exists_fn = |root: &str| exists_map.get(root).copied().unwrap_or(false);
        let identify_fn = make_identify(&repos);
        let env = MergeEnvironment {
            policy: &policy,
            canonicalize: &canon,
            exists: &exists_fn,
            identify: &identify_fn,
        };
        let rows = vec![
            row(1, LegacySource::MainDbWorkspaces, "/repo/main"),
            row(2, LegacySource::DaemonRegistry, "/repo/main"),
            row(3, LegacySource::MainDbWorkspaces, "/repo/alias_copy"),
            row(4, LegacySource::MainDbWorkspaces, "/repo/rust_ext"),
            row(5, LegacySource::MainDbWorkspaces, "/repo"),
            row(6, LegacySource::DaemonRegistry, "/gone"),
        ];
        let refs = GovernanceReferences {
            counts: HashMap::from([(1i64, 7u64), (3i64, 2u64), (999i64, 1u64)])
                .into_iter()
                .collect(),
            dangling_ids: BTreeSet::from([999i64]),
        };
        let plan = dedupe_legacy_workspaces(&rows, &refs, &env);
        // 每行恰好一个桶
        for r in &rows {
            assert!(plan.contains_row(r.source, r.id), "行 {:?}#{} 未入桶", r.source, r.id);
        }
        // 恰好一次：view 成员 + tombstone 总数 = 行数
        let member_count: usize = plan.views.iter().map(|v| v.members.len()).sum();
        let tomb_count = plan.tombstones.iter().filter(|t| t.source.is_some()).count();
        assert_eq!(member_count + tomb_count, rows.len());
        // 治理引用 id 全部有映射
        assert!(plan.unmapped_referenced_ids(&refs).is_empty());
        // 容器目录 tombstone
        let container = plan
            .tombstones
            .iter()
            .find(|t| t.id == 5)
            .expect("容器行应入 tombstone");
        assert_eq!(container.reason, TombstoneReason::NestedScope);
        // 不存在的根 → path_missing（存在但不合格才 test_residue）
        let gone = plan.tombstones.iter().find(|t| t.id == 6).unwrap();
        assert_eq!(gone.reason, TombstoneReason::PathMissing);
    }

    /// CP-21 / Req 17.2：输入排列不影响输出计划。
    #[test]
    fn test_cp21_permutation_invariance() {
        let exists_map = HashMap::from([
            ("/repo/main".to_string(), true),
            ("/repo/alt".to_string(), true),
            ("/tmp/t_ws".to_string(), true),
        ]);
        let repos = HashMap::from([
            ("/repo/main".to_string(), ("k1".to_string(), false, Some("/repo/main".to_string()), None)),
            ("/repo/alt".to_string(), ("k1".to_string(), false, Some("/repo/main".to_string()), None)),
            ("/tmp/t_ws".to_string(), ("k2".to_string(), false, Some("/tmp/t_ws".to_string()), None)),
        ]);
        let policy = EligibilityPolicy {
            temp_dirs: vec!["/tmp".to_string()],
            program_dirs: vec!["/prog".to_string()],
            data_root: "/data_root".to_string(),
        };
        let canon = |s: &str| Ok::<String, PathError>(s.to_string());
        let exists_fn = |root: &str| exists_map.get(root).copied().unwrap_or(false);
        let identify_fn = make_identify(&repos);
        let env = MergeEnvironment {
            policy: &policy,
            canonicalize: &canon,
            exists: &exists_fn,
            identify: &identify_fn,
        };
        let rows = vec![
            row(10, LegacySource::MainDbWorkspaces, "/repo/main"),
            row(11, LegacySource::DaemonRegistry, "/repo/main"),
            row(12, LegacySource::MainDbWorkspaces, "/repo/alt"),
            row(13, LegacySource::MainDbWorkspaces, "/tmp/t_ws"),
            row(14, LegacySource::MainDbWorkspaces, "relative/no/cwd"),
        ];
        let refs = GovernanceReferences {
            counts: HashMap::from([(11i64, 5u64), (12i64, 9u64)]).into_iter().collect(),
            dangling_ids: BTreeSet::new(),
        };
        let plan_a = dedupe_legacy_workspaces(&rows, &refs, &env);
        let mut permuted = rows.clone();
        permuted.reverse();
        permuted.swap(0, 2);
        let plan_b = dedupe_legacy_workspaces(&permuted, &refs, &env);
        assert_eq!(plan_a, plan_b, "排列不变性（CP-21）");
    }

    /// Req 17.3：存活 id = 治理引用最多者；并列取最小 id。
    #[test]
    fn test_survivor_most_refs_then_smallest_id() {
        let exists_map = HashMap::from([("/repo".to_string(), true)]);
        let repos = HashMap::from([
            ("/repo".to_string(), ("k".to_string(), false, Some("/repo".to_string()), None)),
        ]);
        let policy = EligibilityPolicy {
            temp_dirs: vec![],
            program_dirs: vec![],
            data_root: "/data_root".to_string(),
        };
        let canon = |s: &str| Ok::<String, PathError>(s.to_string());
        let exists_fn = |root: &str| exists_map.get(root).copied().unwrap_or(false);
        let identify_fn = make_identify(&repos);
        let env = MergeEnvironment {
            policy: &policy,
            canonicalize: &canon,
            exists: &exists_fn,
            identify: &identify_fn,
        };
        let rows = vec![
            row(7, LegacySource::MainDbWorkspaces, "/repo"),
            row(3, LegacySource::DaemonRegistry, "/repo"),
            row(9, LegacySource::MainDbWorkspaces, "/repo"),
        ];
        // 并列引用数 → 最小 id 3 存活
        let refs = GovernanceReferences {
            counts: HashMap::from([(7i64, 2u64), (3i64, 2u64), (9i64, 2u64)])
                .into_iter()
                .collect(),
            dangling_ids: BTreeSet::new(),
        };
        let plan = dedupe_legacy_workspaces(&rows, &refs, &env);
        assert_eq!(plan.views.len(), 1);
        assert_eq!(plan.views[0].survivor_id, 3);
        // 引用最多者胜出：9 行 10 次
        let refs2 = GovernanceReferences {
            counts: HashMap::from([(9i64, 10u64)]).into_iter().collect(),
            dangling_ids: BTreeSet::new(),
        };
        let plan2 = dedupe_legacy_workspaces(&rows, &refs2, &env);
        assert_eq!(plan2.views[0].survivor_id, 9);
    }

    /// Req 17.4：非存活行 → aliases 条目 + alias_of tombstone。
    #[test]
    fn test_non_survivors_get_aliases_and_tombstones() {
        let exists_map = HashMap::from([("/repo".to_string(), true)]);
        let repos = HashMap::from([
            ("/repo".to_string(), ("k".to_string(), false, Some("/repo".to_string()), None)),
        ]);
        let policy = EligibilityPolicy {
            temp_dirs: vec![],
            program_dirs: vec![],
            data_root: "/data_root".to_string(),
        };
        let canon = |s: &str| Ok::<String, PathError>(s.to_string());
        let exists_fn = |root: &str| exists_map.get(root).copied().unwrap_or(false);
        let identify_fn = make_identify(&repos);
        let env = MergeEnvironment {
            policy: &policy,
            canonicalize: &canon,
            exists: &exists_fn,
            identify: &identify_fn,
        };
        let rows = vec![
            row(1, LegacySource::MainDbWorkspaces, "/repo"),
            row(2, LegacySource::DaemonRegistry, "/repo"),
        ];
        let refs = GovernanceReferences::default();
        let plan = dedupe_legacy_workspaces(&rows, &refs, &env);
        let aliases = plan.aliases();
        assert_eq!(aliases.len(), 1);
        assert_eq!(aliases[0].2, 1, "alias 指向存活 id 1");
        assert_eq!(aliases[0].4, "path_alias");
        let tstones = plan.alias_tombstones();
        assert_eq!(tstones.len(), 1);
        assert_eq!(tstones[0].id, 2);
        assert_eq!(tstones[0].alias_of, Some(1));
    }

    /// Req 17.5：两源都不存在的治理引用 id → dangling_reference tombstone。
    #[test]
    fn test_dangling_reference_tombstone() {
        let exists_map: HashMap<String, bool> = HashMap::new();
        let repos = HashMap::new();
        let policy = EligibilityPolicy {
            temp_dirs: vec![],
            program_dirs: vec![],
            data_root: "/data_root".to_string(),
        };
        let canon = |s: &str| Ok::<String, PathError>(s.to_string());
        let exists_fn = |root: &str| exists_map.get(root).copied().unwrap_or(false);
        let identify_fn = make_identify(&repos);
        let env = MergeEnvironment {
            policy: &policy,
            canonicalize: &canon,
            exists: &exists_fn,
            identify: &identify_fn,
        };
        let rows: Vec<LegacyWorkspaceRow> = vec![];
        let refs = GovernanceReferences {
            counts: HashMap::from([(1769i64, 3u64)]).into_iter().collect(),
            dangling_ids: BTreeSet::from([1769i64]),
        };
        let plan = dedupe_legacy_workspaces(&rows, &refs, &env);
        let t = plan.tombstones.iter().find(|t| t.id == 1769).unwrap();
        assert_eq!(t.reason, TombstoneReason::DanglingReference);
        assert_eq!(t.source, None);
        assert_eq!(t.canonical_root, None);
        assert!(t.referenced_by_governance);
    }

    /// Req 17.6 / 17.9：相对路径 → relative_path；temp 与 `*_ws` → test_residue。
    #[test]
    fn test_relative_and_test_residue_tombstones() {
        let exists_map = HashMap::from([
            ("/tmp/t_ws".to_string(), true),
            ("/data_root/inner".to_string(), true),
        ]);
        let repos = HashMap::from([
            ("/tmp/t_ws".to_string(), ("t".to_string(), false, Some("/tmp/t_ws".to_string()), None)),
        ]);
        let policy = EligibilityPolicy {
            temp_dirs: vec!["/tmp".to_string()],
            program_dirs: vec![],
            data_root: "/data_root".to_string(),
        };
        let canon = |s: &str| Ok::<String, PathError>(s.to_string());
        let exists_fn = |root: &str| exists_map.get(root).copied().unwrap_or(false);
        let identify_fn = make_identify(&repos);
        let env = MergeEnvironment {
            policy: &policy,
            canonicalize: &canon,
            exists: &exists_fn,
            identify: &identify_fn,
        };
        let rows = vec![
            LegacyWorkspaceRow {
                id: 908,
                source: LegacySource::MainDbWorkspaces,
                raw_root: ".".to_string(),
                recorded_cwd: None,
                owner_key: "SID-1".to_string(),
            },
            LegacyWorkspaceRow {
                id: 900,
                source: LegacySource::MainDbWorkspaces,
                raw_root: ".".to_string(),
                recorded_cwd: Some("/cwdx".to_string()),
                owner_key: "SID-1".to_string(),
            },
            row(1769, LegacySource::DaemonRegistry, "/tmp/t_ws"),
            row(42, LegacySource::DaemonRegistry, "/data_root/inner"),
        ];
        let refs = GovernanceReferences {
            counts: HashMap::from([(1769i64, 4u64), (42i64, 1u64)]).into_iter().collect(),
            dangling_ids: BTreeSet::new(),
        };
        let plan = dedupe_legacy_workspaces(&rows, &refs, &env);
        let reason_of = |id: i64| {
            plan.tombstones
                .iter()
                .find(|t| t.id == id)
                .map(|t| t.reason)
                .unwrap_or_else(|| panic!("id {id} 应为 tombstone"))
        };
        assert_eq!(reason_of(908), TombstoneReason::RelativePath, "无 cwd 的相对路径");
        assert_eq!(reason_of(900), TombstoneReason::PathMissing, "cwd 下不存在的相对路径");
        assert_eq!(reason_of(1769), TombstoneReason::TestResidue, "`*_ws` 测试残留");
        assert_eq!(reason_of(42), TombstoneReason::TestResidue, "数据根内部不合格");
        // M-09 test_residue 清单 + 治理引用标记（Req 17.6/17.7：治理行原样保留）
        assert!(plan.test_residue_ids.contains(&1769));
        assert!(plan.test_residue_ids.contains(&42));
        let t1769 = plan.tombstones.iter().find(|t| t.id == 1769).unwrap();
        assert!(t1769.referenced_by_governance);
    }

    /// Req 17.10：worktree 目录存在 → 独立 view（worktree=true）；不存在 → path_missing。
    #[test]
    fn test_worktree_exists_view_missing_tombstone() {
        let exists_map = HashMap::from([
            ("/repo/main".to_string(), true),
            ("/repo/wt1".to_string(), true),
            ("/repo/wt2".to_string(), false),
        ]);
        let repos = HashMap::from([
            ("/repo/main".to_string(), ("k".to_string(), false, Some("/repo/main".to_string()), None)),
            ("/repo/wt1".to_string(), ("k".to_string(), true, Some("/repo/wt1".to_string()), None)),
            ("/repo/wt2".to_string(), ("k".to_string(), true, Some("/repo/wt2".to_string()), None)),
        ]);
        let policy = EligibilityPolicy {
            temp_dirs: vec![],
            program_dirs: vec![],
            data_root: "/data_root".to_string(),
        };
        let canon = |s: &str| Ok::<String, PathError>(s.to_string());
        let exists_fn = |root: &str| exists_map.get(root).copied().unwrap_or(false);
        let identify_fn = make_identify(&repos);
        let env = MergeEnvironment {
            policy: &policy,
            canonicalize: &canon,
            exists: &exists_fn,
            identify: &identify_fn,
        };
        let rows = vec![
            row(17, LegacySource::MainDbWorkspaces, "/repo/main"),
            row(18, LegacySource::DaemonRegistry, "/repo/wt1"),
            row(19, LegacySource::DaemonRegistry, "/repo/wt2"),
        ];
        let refs = GovernanceReferences {
            counts: HashMap::from([(19i64, 7u64)]).into_iter().collect(),
            dangling_ids: BTreeSet::new(),
        };
        let plan = dedupe_legacy_workspaces(&rows, &refs, &env);
        // wt1 存在 → 独立 view（worktree=true，repo 与主仓相同）
        let wt1 = plan
            .views
            .iter()
            .find(|v| v.canonical_root == "/repo/wt1")
            .expect("wt1 应为独立 view");
        // 主仓与 wt1 是两个 view，同 repo identity_key
        let main_view = plan.views.iter().find(|v| v.survivor_id == 17).unwrap();
        let wt_view = plan.views.iter().find(|v| v.survivor_id == 18).unwrap();
        assert_eq!(main_view.repo_identity_key, wt_view.repo_identity_key);
        assert!(wt_view.worktree);
        assert!(!main_view.worktree);
        assert_eq!(plan.views.len(), 2);
        assert_eq!(wt1.survivor_id, 18);
        // wt2 不存在 → tombstone（保留治理绑定：referenced_by_governance=true）
        let wt2 = plan.tombstones.iter().find(|t| t.id == 19).unwrap();
        assert_eq!(wt2.reason, TombstoneReason::PathMissing);
        assert!(wt2.referenced_by_governance);
    }

    /// Req 17.11：`testcode/` 下的行 → repo data_class=external。
    #[test]
    fn test_testcode_marked_external() {
        let exists_map = HashMap::from([
            ("/repo".to_string(), true),
            ("/repo/testcode/third".to_string(), true),
        ]);
        let repos = HashMap::from([
            ("/repo".to_string(), ("main".to_string(), false, Some("/repo".to_string()), None)),
            ("/repo/testcode/third".to_string(), ("third".to_string(), false, Some("/repo/testcode/third".to_string()), None)),
        ]);
        let policy = EligibilityPolicy {
            temp_dirs: vec![],
            program_dirs: vec![],
            data_root: "/data_root".to_string(),
        };
        let canon = |s: &str| Ok::<String, PathError>(s.to_string());
        let exists_fn = |root: &str| exists_map.get(root).copied().unwrap_or(false);
        let identify_fn = make_identify(&repos);
        let env = MergeEnvironment {
            policy: &policy,
            canonicalize: &canon,
            exists: &exists_fn,
            identify: &identify_fn,
        };
        let rows = vec![
            row(1, LegacySource::MainDbWorkspaces, "/repo"),
            row(2, LegacySource::DaemonRegistry, "/repo/testcode/third"),
        ];
        let refs = GovernanceReferences::default();
        let plan = dedupe_legacy_workspaces(&rows, &refs, &env);
        assert_eq!(plan.external_repo_identity_keys, vec!["third".to_string()]);
        let third = repo_of(&plan, "third");
        assert_eq!(third.repo_data_class, "external");
        let main = repo_of(&plan, "main");
        assert_eq!(main.repo_data_class, "production");
    }

    /// §6.4 POSTCONDITION：嵌套子目录 → scoped_view（prefix 非空）。
    #[test]
    fn test_nested_subdir_becomes_scoped_view() {
        let exists_map = HashMap::from([
            ("/repo".to_string(), true),
            ("/repo/rust_ext".to_string(), true),
        ]);
        let repos = HashMap::from([
            ("/repo".to_string(), ("k".to_string(), false, Some("/repo".to_string()), None)),
            ("/repo/rust_ext".to_string(), ("k".to_string(), false, Some("/repo".to_string()), None)),
        ]);
        let policy = EligibilityPolicy {
            temp_dirs: vec![],
            program_dirs: vec![],
            data_root: "/data_root".to_string(),
        };
        let canon = |s: &str| Ok::<String, PathError>(s.to_string());
        let exists_fn = |root: &str| exists_map.get(root).copied().unwrap_or(false);
        let identify_fn = make_identify(&repos);
        let env = MergeEnvironment {
            policy: &policy,
            canonicalize: &canon,
            exists: &exists_fn,
            identify: &identify_fn,
        };
        let rows = vec![
            row(1, LegacySource::MainDbWorkspaces, "/repo"),
            row(2, LegacySource::DaemonRegistry, "/repo/rust_ext"),
        ];
        let plan = dedupe_legacy_workspaces(&rows, &refs_default(), &env);
        let nested = plan.views.iter().find(|v| v.scope_prefix == "rust_ext").unwrap();
        assert_eq!(nested.survivor_id, 2);
        assert!(nested.members[0].alias_reason == AliasReason::NestedScope);
    }

    fn refs_default() -> GovernanceReferences {
        GovernanceReferences::default()
    }
}
