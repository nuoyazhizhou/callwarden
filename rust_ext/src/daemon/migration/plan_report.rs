//! 迁移计划呈现与确认门（tasks.md 7.4 / design §8.3）
//!
//! 设计基线：`.kiro/specs/architecture-adr-convergence/design.md` §8.3
//! 「处理由 `dedupe_legacy_workspaces` 生成计划，用户确认计划后执行」。
//! Requirement 覆盖：17.12——计划生成后呈现给用户，未经确认不执行。
//!
//! 组成：
//! - [`render_merge_plan`]：把 [`MergePlan`](super::workspace_merge::MergePlan)
//!   渲染为确定性的人读报告（同一计划两次渲染逐字节相同，供证据落档与 diff）；
//! - [`PlanConfirmation`] + [`require_confirmation`]：确认门——执行侧
//!   （tasks.md 8.1 `split_governance` 及任务 11 前置）必须先通过本门，
//!   `Unconfirmed` 一律 fail-closed 返回 [`E_PLAN_NOT_CONFIRMED`]。
//!
//! 本模块只读、纯函数，不写库。

use std::fmt::Write as _;

use super::workspace_merge::{MergePlan, PlannedTombstone, TombstoneReason};
use super::workspace_merge::GovernanceReferences;

/// 未确认即执行时返回的稳定错误码（Requirement 17.12 fail-closed）。
pub const E_PLAN_NOT_CONFIRMED: &str = "E_PLAN_NOT_CONFIRMED";

// ============================================
// 确认门
// ============================================

/// 用户确认状态（Req 17.12：未确认不执行）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlanConfirmation {
    /// 尚未确认（默认态；执行侧 fail-closed）
    Unconfirmed,
    /// 已确认（记录确认人与确认说明，供迁移证据）
    Confirmed {
        /// 确认人（用户标识 / 会话身份）
        confirmed_by: String,
        /// 确认说明（如「按呈现计划执行」）
        note: String,
    },
}

/// 确认门错误。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{E_PLAN_NOT_CONFIRMED}: 迁移计划未经用户确认，禁止执行（Requirement 17.12）")]
pub struct PlanGateError;

/// 确认门：`Unconfirmed` 一律拒绝执行；`Confirmed` 放行。
pub fn require_confirmation(confirmation: &PlanConfirmation) -> Result<(), PlanGateError> {
    match confirmation {
        PlanConfirmation::Unconfirmed => Err(PlanGateError),
        PlanConfirmation::Confirmed { .. } => Ok(()),
    }
}

// ============================================
// 渲染
// ============================================

/// 把合并计划渲染为人读报告（确定性：同一计划两次渲染逐字节相同）。
///
/// 报告分节：视图 / 别名 / 终局 tombstone / 测试残留清单 / external repo /
/// 治理引用缺口 / 确认提示。计划为空时输出明确说明而非空串。
pub fn render_merge_plan(
    plan: &MergePlan,
    refs: &GovernanceReferences,
) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "=== 遗留 workspace 合并计划（dedupe_legacy_workspaces）===");
    let _ = writeln!(
        out,
        "输入行：{}（view 桶 {} 个 / 终局 tombstone {} 条）",
        plan.views.iter().map(|v| v.members.len()).sum::<usize>() + plan.tombstones.len(),
        plan.views.len(),
        plan.tombstones.len()
    );

    // 视图
    let _ = writeln!(out, "\n--- 存活 view（{} 个）---", plan.views.len());
    for view in &plan.views {
        let _ = writeln!(
            out,
            "view #{} [{}] {}|{} repo={} kind={} worktree={} data_class={}",
            view.survivor_id,
            view.survivor_source.as_str(),
            view.canonical_root,
            view.scope_prefix,
            view.repo_identity_key,
            view.repo_kind,
            view.worktree,
            view.repo_data_class
        );
        for m in &view.members {
            if m.id == view.survivor_id && m.source == view.survivor_source {
                continue;
            }
            let _ = writeln!(
                out,
                "  alias #{} [{}] raw={} reason={}",
                m.id,
                m.source.as_str(),
                m.raw_root,
                m.alias_reason.as_str()
            );
        }
    }

    // 别名条目（派生）
    let aliases = plan.aliases();
    let _ = writeln!(out, "\n--- workspace_aliases 条目（{} 条）---", aliases.len());
    for (source, key, survivor, raw_root, reason) in &aliases {
        let _ = writeln!(
            out,
            "alias legacy=({},{}) -> workspace #{} raw={} reason={}",
            source.as_str(),
            key,
            survivor,
            raw_root,
            reason
        );
    }

    // 终局 tombstone（按 reason 分组计数 + 逐行）
    let mut by_reason: Vec<(TombstoneReason, Vec<&PlannedTombstone>)> = Vec::new();
    for t in &plan.tombstones {
        match by_reason.iter_mut().find(|(r, _)| *r == t.reason) {
            Some((_, list)) => list.push(t),
            None => by_reason.push((t.reason, vec![t])),
        }
    }
    let _ = writeln!(out, "\n--- 终局 tombstone（{} 条）---", plan.tombstones.len());
    for (reason, list) in &by_reason {
        let _ = writeln!(out, "{} x{}", reason.as_str(), list.len());
        for t in list {
            let _ = writeln!(
                out,
                "  tomb #{} source={} canonical={} referenced={}",
                t.id,
                t.source.map(|s| s.as_str()).unwrap_or("-"),
                t.canonical_root.as_deref().unwrap_or("-"),
                t.referenced_by_governance
            );
        }
    }

    // 测试残留清单（M-09 → 迁移证据）
    let _ = writeln!(
        out,
        "\n--- test_residue 清单（{} 个，治理行原样保留，查询层标记来源）---",
        plan.test_residue_ids.len()
    );
    let _ = writeln!(out, "{}", plan.test_residue_ids.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(", "));

    // external repo
    let _ = writeln!(
        out,
        "\n--- data_class=external repo（{} 个，testcode/，移出生产图谱）---",
        plan.external_repo_identity_keys.len()
    );
    for key in &plan.external_repo_identity_keys {
        let _ = writeln!(out, "external repo={key}");
    }

    // 治理引用缺口（应为空；非空时执行侧必须先人工核对）
    let unmapped = plan.unmapped_referenced_ids(refs);
    if unmapped.is_empty() {
        let _ = writeln!(out, "\n治理引用映射：全部 id 已映射（view 成员或 tombstone）");
    } else {
        let _ = writeln!(
            out,
            "\n[需人工核对] 以下治理引用 id 未映射到任何桶：{}",
            unmapped.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(", ")
        );
    }

    let _ = writeln!(out, "\n[确认门] 本计划未经用户确认不得执行（Requirement 17.12 / E_PLAN_NOT_CONFIRMED）。");
    out
}

// ============================================
// 测试
// ============================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::daemon::migration::workspace_merge::{
        dedupe_legacy_workspaces, AliasReason, LegacySource, LegacyWorkspaceRow, PlannedView,
        PlannedViewMember,
    };
    use std::collections::HashMap;

    /// 直接构造一个小计划（不依赖 7.3 的环境注入）。
    fn small_plan() -> MergePlan {
        MergePlan {
            views: vec![PlannedView {
                canonical_root: "/repo/main".to_string(),
                scope_prefix: String::new(),
                survivor_id: 1,
                survivor_source: LegacySource::MainDbWorkspaces,
                repo_identity_key: "gitmain".to_string(),
                repo_kind: "git".to_string(),
                worktree: false,
                repo_data_class: "production".to_string(),
                members: vec![
                    PlannedViewMember {
                        id: 1,
                        source: LegacySource::MainDbWorkspaces,
                        raw_root: "/repo/main".to_string(),
                        alias_reason: AliasReason::PathAlias,
                    },
                    PlannedViewMember {
                        id: 2,
                        source: LegacySource::DaemonRegistry,
                        raw_root: "/repo/main".to_string(),
                        alias_reason: AliasReason::PathAlias,
                    },
                ],
            }],
            tombstones: vec![PlannedTombstone {
                id: 1769,
                source: Some(LegacySource::DaemonRegistry),
                reason: TombstoneReason::TestResidue,
                alias_of: None,
                canonical_root: Some("/tmp/t_ws".to_string()),
                referenced_by_governance: true,
            }],
            external_repo_identity_keys: vec!["third".to_string()],
            test_residue_ids: vec![1769],
        }
    }

    #[test]
    fn test_confirmation_gate_fail_closed() {
        // Req 17.12：未确认不执行
        let err = require_confirmation(&PlanConfirmation::Unconfirmed).unwrap_err();
        assert_eq!(err.to_string(), format!("{E_PLAN_NOT_CONFIRMED}: 迁移计划未经用户确认，禁止执行（Requirement 17.12）"));
        require_confirmation(&PlanConfirmation::Confirmed {
            confirmed_by: "user".to_string(),
            note: "按呈现计划执行".to_string(),
        })
        .expect("Confirmed 应放行");
    }

    #[test]
    fn test_render_is_deterministic_and_complete() {
        let plan = small_plan();
        let refs = GovernanceReferences {
            counts: HashMap::from([(1i64, 7u64), (2i64, 3u64), (1769i64, 4u64)])
                .into_iter()
                .collect(),
            dangling_ids: Default::default(),
        };
        let a = render_merge_plan(&plan, &refs);
        let b = render_merge_plan(&plan, &refs);
        assert_eq!(a, b, "同一计划两次渲染必须逐字节相同");
        // 关键信息全部出现
        assert!(a.contains("view #1 [main_db_workspaces] /repo/main|"));
        assert!(a.contains("alias #2 [daemon_registry]"));
        assert!(a.contains("test_residue x1"));
        assert!(a.contains("tomb #1769"));
        assert!(a.contains("external repo=third"));
        assert!(a.contains("全部 id 已映射"));
        assert!(a.contains("E_PLAN_NOT_CONFIRMED"));
    }

    #[test]
    fn test_render_reports_unmapped_ids() {
        let plan = small_plan();
        let refs = GovernanceReferences {
            counts: HashMap::from([(999i64, 1u64)]).into_iter().collect(),
            dangling_ids: Default::default(),
        };
        let rendered = render_merge_plan(&plan, &refs);
        assert!(rendered.contains("[需人工核对]"));
        assert!(rendered.contains("999"));
    }

    #[test]
    fn test_render_empty_plan() {
        let plan = MergePlan::default();
        let refs = GovernanceReferences::default();
        let rendered = render_merge_plan(&plan, &refs);
        assert!(rendered.contains("view 桶 0 个 / 终局 tombstone 0 条"));
        assert!(rendered.contains("全部 id 已映射"));
    }

    #[test]
    fn test_render_of_7_3_plan_end_to_end() {
        // 端到端：7.3 计划直接进渲染器（利用 workspace_merge 测试同款注入环境）
        let exists_map = HashMap::from([
            ("/repo/main".to_string(), true),
            ("/tmp/t_ws".to_string(), true),
        ]);
        let repos = HashMap::from([
            (
                "/repo/main".to_string(),
                ("k".to_string(), false, Some("/repo/main".to_string()), None::<String>),
            ),
            (
                "/tmp/t_ws".to_string(),
                ("t".to_string(), false, Some("/tmp/t_ws".to_string()), None::<String>),
            ),
        ]);
        let policy = crate::daemon::identity::register_decision::EligibilityPolicy {
            temp_dirs: vec!["/tmp".to_string()],
            program_dirs: vec![],
            data_root: "/data_root".to_string(),
        };
        let canon = |s: &str| Ok::<String, crate::daemon::identity::path_canon::PathError>(s.to_string());
        let exists_fn = |root: &str| exists_map.get(root).copied().unwrap_or(false);
        let identify_fn = |root: &str| match repos.get(root) {
            Some((identity_key, _w, toplevel, _e)) => {
                Ok(crate::daemon::identity::git_probe::RepoIdentity {
                    kind: crate::daemon::identity::git_probe::RepoKind::Git,
                    identity_key: identity_key.clone(),
                    toplevel: toplevel.clone(),
                    common_dir: Some(format!("{}/.git", toplevel.as_deref().unwrap_or(root))),
                    git_dir: Some(format!("{}/.git", toplevel.as_deref().unwrap_or(root))),
                    superproject: None,
                    head_commit: None,
                    head_ref: None,
                    hash_algo: None,
                    origin_key: None,
                })
            }
            None => Err(crate::daemon::identity::path_canon::PathError::new(
                "E_TEST_PROBE",
                "fixture",
            )),
        };
        let env = crate::daemon::migration::workspace_merge::MergeEnvironment {
            policy: &policy,
            canonicalize: &canon,
            exists: &exists_fn,
            identify: &identify_fn,
        };
        let rows = vec![
            LegacyWorkspaceRow {
                id: 1,
                source: LegacySource::MainDbWorkspaces,
                raw_root: "/repo/main".to_string(),
                recorded_cwd: None,
                owner_key: "SID-1".to_string(),
            },
            LegacyWorkspaceRow {
                id: 1769,
                source: LegacySource::DaemonRegistry,
                raw_root: "/tmp/t_ws".to_string(),
                recorded_cwd: None,
                owner_key: "SID-1".to_string(),
            },
        ];
        let refs = GovernanceReferences {
            counts: HashMap::from([(1769i64, 3u64)]).into_iter().collect(),
            dangling_ids: Default::default(),
        };
        let plan = dedupe_legacy_workspaces(&rows, &refs, &env);
        let rendered = render_merge_plan(&plan, &refs);
        assert!(rendered.contains("view #1"));
        assert!(rendered.contains("test_residue x1"));
        assert!(rendered.contains("全部 id 已映射"));
    }
}
