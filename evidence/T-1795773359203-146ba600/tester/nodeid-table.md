# REQ-07 Phase 4 必需 nodeid 完成表（脚本生成）

- summary: {'result': 'ok', 'passed': 60, 'failed': 0, 'ignored': 1, 'filtered': 2088, 'seconds': 5.23}
- collected: 61

## build_flight (7)
| # | nodeid | status |
|---|---|---|
| 1 | `daemon::fs_handlers::build_flight::tests::begin_single_flight_and_finish_records_last` | ok |
| 2 | `daemon::fs_handlers::build_flight::tests::env_bounds_default` | ok |
| 3 | `daemon::fs_handlers::build_flight::tests::finish_idempotent_no_second_receipt` | ok |
| 4 | `daemon::fs_handlers::build_flight::tests::finish_propagates_audit_error` | ok |
| 5 | `daemon::fs_handlers::build_flight::tests::finish_without_begin_is_noop_and_no_receipt` | ok |
| 6 | `daemon::fs_handlers::build_flight::tests::parse_env_helpers_missing_means_none` | ok |
| 7 | `daemon::fs_handlers::build_flight::tests::progress_and_last_absent_for_unknown_workspace` | ok |

## build_journal (9)
| # | nodeid | status |
|---|---|---|
| 1 | `daemon::fs_handlers::build_journal::tests::cleanup_removes_only_expired` | ok |
| 2 | `daemon::fs_handlers::build_journal::tests::corrupted_middle_line_fails` | ok |
| 3 | `daemon::fs_handlers::build_journal::tests::filename_parse_roundtrip` | ok |
| 4 | `daemon::fs_handlers::build_journal::tests::pipeline_config_build_table_and_partial` | ok |
| 5 | `daemon::fs_handlers::build_journal::tests::pipeline_config_defaults` | ok |
| 6 | `daemon::fs_handlers::build_journal::tests::pipeline_config_from_toml` | ok |
| 7 | `daemon::fs_handlers::build_journal::tests::pipeline_config_invalid_falls_back` | ok |
| 8 | `daemon::fs_handlers::build_journal::tests::roundtrip_events` | ok |
| 9 | `daemon::fs_handlers::build_journal::tests::truncated_tail_is_dropped` | ok |

## r2_full_build_probe(ignored) (1)
| # | nodeid | status |
|---|---|---|
| 1 | `daemon::fs_handlers::tests::r2_full_build_probe` | ignored |

## fs_handlers::tests (44)
| # | nodeid | status |
|---|---|---|
| 1 | `daemon::fs_handlers::tests::normalize_root_short_and_long_form_share_one_workspace_row` | ok |
| 2 | `daemon::fs_handlers::tests::test_anchor_path_keeps_root_containment_fail_closed` | ok |
| 3 | `daemon::fs_handlers::tests::test_anchor_path_to_root_relative_and_absolute` | ok |
| 4 | `daemon::fs_handlers::tests::test_apply_file_events_empty_symbols_preserves_old_rows` | ok |
| 5 | `daemon::fs_handlers::tests::test_archive_ignored_file_graph_is_idempotent` | ok |
| 6 | `daemon::fs_handlers::tests::test_async_db_unconfigured_no_flight_leak` | ok |
| 7 | `daemon::fs_handlers::tests::test_async_open_failure_no_flight_leak` | ok |
| 8 | `daemon::fs_handlers::tests::test_build_receipt_audit_failure_no_partial` | ok |
| 9 | `daemon::fs_handlers::tests::test_build_receipt_failure_error_and_deny` | ok |
| 10 | `daemon::fs_handlers::tests::test_build_receipt_query_idempotent` | ok |
| 11 | `daemon::fs_handlers::tests::test_build_receipt_success_fields_and_chain` | ok |
| 12 | `daemon::fs_handlers::tests::test_classify_build_graph_file_matches_contract` | ok |
| 13 | `daemon::fs_handlers::tests::test_commit_batch_db_error_rolls_back_and_replays` | ok |
| 14 | `daemon::fs_handlers::tests::test_commit_batch_error_event_pending_and_err` | ok |
| 15 | `daemon::fs_handlers::tests::test_commit_batch_normal_multi_file` | ok |
| 16 | `daemon::fs_handlers::tests::test_equivalence_real_repo_sources_old_vs_new` | ok |
| 17 | `daemon::fs_handlers::tests::test_glob_match` | ok |
| 18 | `daemon::fs_handlers::tests::test_import_shards_batch_boundary` | ok |
| 19 | `daemon::fs_handlers::tests::test_import_shards_file_group_reconciliation` | ok |
| 20 | `daemon::fs_handlers::tests::test_import_shards_normal_and_missing_shard` | ok |
| 21 | `daemon::fs_handlers::tests::test_import_shards_truncated_tail_dropped` | ok |
| 22 | `daemon::fs_handlers::tests::test_is_indexable_path` | ok |
| 23 | `daemon::fs_handlers::tests::test_is_mtime_cache_hit_contract` | ok |
| 24 | `daemon::fs_handlers::tests::test_load_ignore_dir_names` | ok |
| 25 | `daemon::fs_handlers::tests::test_module_path_of` | ok |
| 26 | `daemon::fs_handlers::tests::test_parser_lang_id` | ok |
| 27 | `daemon::fs_handlers::tests::test_pipeline_equivalence_old_vs_new` | ok |
| 28 | `daemon::fs_handlers::tests::test_purge_missing_file_graph_demotes_and_removes` | ok |
| 29 | `daemon::fs_handlers::tests::test_rebuild_demotes_dangling_resolved_edges` | ok |
| 30 | `daemon::fs_handlers::tests::test_refresh_file_incremental_resolve_cross_file_edges` | ok |
| 31 | `daemon::fs_handlers::tests::test_reparse_clears_restrictive_symbol_references` | ok |
| 32 | `daemon::fs_handlers::tests::test_resolve_raw_calls_cross_file` | ok |
| 33 | `daemon::fs_handlers::tests::test_resolve_raw_calls_for_names_prunes_unrelated` | ok |
| 34 | `daemon::fs_handlers::tests::test_resolve_raw_calls_scoped_to_workspace` | ok |
| 35 | `daemon::fs_handlers::tests::test_sha256_hex` | ok |
| 36 | `daemon::fs_handlers::tests::test_upsert_file_instance_and_symbol_store_roundtrip` | ok |
| 37 | `daemon::fs_handlers::tests::test_write_commit_content_hash_reconciliation` | ok |
| 38 | `daemon::fs_handlers::tests::test_write_containment_rejects_symlink_escape` | ok |
| 39 | `daemon::fs_handlers::tests::test_write_governance_db_workspace_id_correlation` | ok |
| 40 | `daemon::fs_handlers::tests::test_write_governance_fail_closed_matrix` | ok |
| 41 | `daemon::fs_handlers::tests::test_write_governance_schema_idempotent_lease_and_append_only` | ok |
| 42 | `daemon::fs_handlers::tests::test_write_grant_commit_end_to_end` | ok |
| 43 | `daemon::fs_handlers::tests::test_write_grant_scope_fail_closed` | ok |
| 44 | `daemon::fs_handlers::tests::test_write_path_normalization_rejects_escape` | ok |
