# nodeid 完成表 — batchA-next_action_test

来源日志: `logs/test-batchA-next_action_test.log`

| # | nodeid | status |
|---|---|---|
| 1 | `daemon::task_loop::next_action_test::from_params_requires_both_fields` | ok |
| 2 | `daemon::task_loop::next_action_test::applied_with_adjudicator_lease_yields_adjudicate_not_waiting` | ok |
| 3 | `daemon::task_loop::next_action_test::applied_without_lease_yields_adjudicate_original_path` | ok |
| 4 | `daemon::task_loop::next_action_test::applied_with_non_adjudicator_lease_still_waiting` | ok |
| 5 | `daemon::task_loop::next_action_test::evaluate_is_strictly_read_only` | ok |
| 6 | `daemon::task_loop::next_action_test::completed_provenance_bound_remediation_returns_to_reviewer` | ok |
| 7 | `daemon::task_loop::next_action_test::in_progress_with_adjudicator_lease_still_waiting` | ok |
| 8 | `daemon::task_loop::next_action_test::missing_binding_yields_blocked_none` | ok |
| 9 | `daemon::task_loop::next_action_test::capture_chain_discontinuity_rejected_fail_closed` | ok |
| 10 | `daemon::task_loop::next_action_test::binding_capture_recompute_mismatch_rejected_fail_closed` | ok |
| 11 | `daemon::task_loop::next_action_test::missing_task_returns_non_leaking_error` | ok |
| 12 | `daemon::task_loop::next_action_test::historical_binding_capture_same_identity_is_accepted` | ok |
| 13 | `daemon::task_loop::next_action_test::handoff_for_another_report_does_not_consume_pass` | ok |
| 14 | `daemon::task_loop::next_action_test::closed_task_complete_none` | ok |
| 15 | `daemon::task_loop::next_action_test::caller_root_hash_instance_resolves_to_binding_workspace` | ok |
| 16 | `daemon::task_loop::next_action_test::active_lease_from_another_workspace_does_not_block_bound_task` | ok |
| 17 | `daemon::task_loop::next_action_test::adjudicator_returned_pass_with_completed_remediation_returns_to_reviewer` | ok |
| 18 | `daemon::task_loop::next_action_test::closed_without_contract_or_binding_is_terminal_complete` | ok |
| 19 | `daemon::task_loop::next_action_test::active_non_reviewer_lease_still_waits_despite_consumed_pass` | ok |
| 20 | `daemon::task_loop::next_action_test::historical_binding_capture_identity_change_is_rejected` | ok |
| 21 | `daemon::task_loop::next_action_test::incomplete_remediation_step_does_not_consume_pass` | ok |
| 22 | `daemon::task_loop::next_action_test::fresh_claimed_assignment_keeps_in_progress_step_waiting` | ok |
| 23 | `daemon::task_loop::next_action_test::next_action_prerequisites_empty_array_when_no_dependency` | ok |
| 24 | `daemon::task_loop::next_action_test::active_lease_yields_waiting_without_token` | ok |
| 25 | `daemon::task_loop::next_action_test::next_action_prerequisites_empty_when_provider_completed` | ok |
| 26 | `daemon::task_loop::next_action_test::next_action_prerequisites_empty_when_task_closed_terminal` | ok |
| 27 | `daemon::task_loop::next_action_test::new_independent_pass_with_different_snapshot_projects_adjudicate` | ok |
| 28 | `daemon::task_loop::next_action_test::next_action_prerequisite_engine_failure_fails_whole_evaluation` | ok |
| 29 | `daemon::task_loop::next_action_test::new_independent_pass_with_same_snapshot_projects_adjudicate` | ok |
| 30 | `daemon::task_loop::next_action_test::reviewer_blocked_yields_revise_with_readonly_hint` | ok |
| 31 | `daemon::task_loop::next_action_test::orphan_task_without_binding_authority_unavailable` | ok |
| 32 | `daemon::task_loop::next_action_test::reviewer_pass_yields_adjudicate_with_reviewer_lease_role` | ok |
| 33 | `daemon::task_loop::next_action_test::orphaned_in_progress_step_without_claimed_assignment_is_ready_to_reclaim` | ok |
| 34 | `daemon::task_loop::next_action_test::second_adjudicator_return_consumes_new_pass_and_returns_to_reviewer` | ok |
| 35 | `daemon::task_loop::next_action_test::non_terminal_without_binding_still_fails_closed` | ok |
| 36 | `daemon::task_loop::next_action_test::no_pointer_missing_task_contract_still_governance_blocked` | ok |
| 37 | `daemon::task_loop::next_action_test::next_action_prerequisites_empty_when_task_reverted_terminal` | ok |
| 38 | `daemon::task_loop::next_action_test::review_wait_card_carries_contract_projection` | ok |
| 39 | `daemon::task_loop::next_action_test::reverted_without_contract_or_binding_is_terminal` | ok |
| 40 | `daemon::task_loop::next_action_test::next_action_prerequisites_lists_multiple_unmet_hard_dependencies` | ok |
| 41 | `daemon::task_loop::next_action_test::report_without_handoff_does_not_consume_pass` | ok |
| 42 | `daemon::task_loop::next_action_test::remediation_bound_to_other_verdict_does_not_consume_pass` | ok |
| 43 | `daemon::task_loop::next_action_test::review_with_non_reviewer_lease_projects_review_pending` | ok |
| 44 | `daemon::task_loop::next_action_test::review_without_contract_still_governance_blocked` | ok |
| 45 | `daemon::task_loop::next_action_test::next_action_prerequisites_lists_unmet_hard_dependency` | ok |
| 46 | `daemon::task_loop::next_action_test::review_wait_card_marks_truncated_projection_when_role_contract_missing` | ok |
| 47 | `daemon::task_loop::next_action_test::review_with_reviewer_lease_yields_review_not_waiting` | ok |
| 48 | `daemon::task_loop::next_action_test::remediation_done_without_resolution_stays_revise` | ok |
| 49 | `daemon::task_loop::next_action_test::review_without_verdict_ready_review` | ok |
| 50 | `daemon::task_loop::next_action_test::reviewer_blocked_remediation_does_not_shadow_later_pass_adjudicate` | ok |
| 51 | `daemon::task_loop::next_action_test::reviewer_blocked_outcome_remediation_does_not_consume_pass` | ok |
| 52 | `daemon::task_loop::next_action_test::supersede_pointer_yields_superseded_terminal_projection` | ok |
| 53 | `daemon::task_loop::next_action_test::stale_claimed_assignment_is_ready_for_atomic_takeover` | ok |
| 54 | `daemon::task_loop::next_action_test::stepless_task_with_forged_step_id_verdict_stays_governance_blocked` | ok |
| 55 | `daemon::task_loop::next_action_test::supersede_pointer_takes_precedence_over_binding_and_contract` | ok |
| 56 | `daemon::task_loop::next_action_test::stepless_pass_verdict_yields_adjudicate_not_governance_blocked` | ok |
| 57 | `daemon::task_loop::next_action_test::two_instances_same_workspace_chain_continuity_per_instance` | ok |
| 58 | `daemon::task_loop::next_action_test::supersede_pointer_query_failure_is_infra_error_not_blocked` | ok |
| 59 | `daemon::task_loop::next_action_test::unclaimed_executor_step_ready_claim` | ok |
| 60 | `daemon::task_loop::next_action_test::supersede_pointer_reason_transfers_non_ascii_id_verbatim` | ok |
| 61 | `daemon::task_loop::next_action_test::workspace_instance_mismatch_authority_mismatch` | ok |
| 62 | `daemon::task_loop::next_action_test::unresolvable_caller_instance_rejected` | ok |
| 63 | `daemon::task_loop::next_action_test::unresolved_failed_returns_only_remediation_step` | ok |
| 64 | `daemon::task_loop::next_action_test::unrelated_task_remediation_does_not_consume_pass` | ok |

共 64 行；交叉校验: PASS
