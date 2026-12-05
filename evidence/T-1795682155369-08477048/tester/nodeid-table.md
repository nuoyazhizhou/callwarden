## 必需 nodeid 完成表（脚本生成 parse_cargo_output.py，非手工编辑）

- V1 run: {'result': 'ok', 'passed': 1, 'failed': 0, 'ignored': 0, 'measured': 0, 'filtered_out': 2148, 'seconds': 3.23}
- V2 run: {'result': 'ok', 'passed': 60, 'failed': 0, 'ignored': 1, 'measured': 0, 'filtered_out': 2088, 'seconds': 12.51}

- required 集合计: 61（其中 ok: 60, 非 ok: 1）

### daemon::fs_handlers（61 条）

| # | nodeid | 状态 |
|---|---|---|
| 1 | `daemon::fs_handlers::build_flight::tests::begin_single_flight_and_finish_records_last` | ok |
| 2 | `daemon::fs_handlers::build_flight::tests::env_bounds_default` | ok |
| 3 | `daemon::fs_handlers::build_flight::tests::finish_idempotent_no_second_receipt` | ok |
| 4 | `daemon::fs_handlers::build_flight::tests::finish_propagates_audit_error` | ok |
| 5 | `daemon::fs_handlers::build_flight::tests::finish_without_begin_is_noop_and_no_receipt` | ok |
| 6 | `daemon::fs_handlers::build_flight::tests::parse_env_helpers_missing_means_none` | ok |
| 7 | `daemon::fs_handlers::build_flight::tests::progress_and_last_absent_for_unknown_workspace` | ok |
| 8 | `daemon::fs_handlers::build_journal::tests::cleanup_removes_only_expired` | ok |
| 9 | `daemon::fs_handlers::build_journal::tests::corrupted_middle_line_fails` | ok |
| 10 | `daemon::fs_handlers::build_journal::tests::filename_parse_roundtrip` | ok |
| 11 | `daemon::fs_handlers::build_journal::tests::pipeline_config_build_table_and_partial` | ok |
| 12 | `daemon::fs_handlers::build_journal::tests::pipeline_config_defaults` | ok |
| 13 | `daemon::fs_handlers::build_journal::tests::pipeline_config_from_toml` | ok |
| 14 | `daemon::fs_handlers::build_journal::tests::pipeline_config_invalid_falls_back` | ok |
| 15 | `daemon::fs_handlers::build_journal::tests::roundtrip_events` | ok |
| 16 | `daemon::fs_handlers::build_journal::tests::truncated_tail_is_dropped` | ok |
| 17 | `daemon::fs_handlers::tests::normalize_root_short_and_long_form_share_one_workspace_row` | ok |
| 18 | `daemon::fs_handlers::tests::r2_full_build_probe` | ignored |
| 19 | `daemon::fs_handlers::tests::test_anchor_path_keeps_root_containment_fail_closed` | ok |
| 20 | `daemon::fs_handlers::tests::test_anchor_path_to_root_relative_and_absolute` | ok |
| 21 | `daemon::fs_handlers::tests::test_apply_file_events_empty_symbols_preserves_old_rows` | ok |
| 22 | `daemon::fs_handlers::tests::test_archive_ignored_file_graph_is_idempotent` | ok |
| 23 | `daemon::fs_handlers::tests::test_async_db_unconfigured_no_flight_leak` | ok |
| 24 | `daemon::fs_handlers::tests::test_async_open_failure_no_flight_leak` | ok |
| 25 | `daemon::fs_handlers::tests::test_build_receipt_audit_failure_no_partial` | ok |
| 26 | `daemon::fs_handlers::tests::test_build_receipt_failure_error_and_deny` | ok |
| 27 | `daemon::fs_handlers::tests::test_build_receipt_query_idempotent` | ok |
| 28 | `daemon::fs_handlers::tests::test_build_receipt_success_fields_and_chain` | ok |
| 29 | `daemon::fs_handlers::tests::test_classify_build_graph_file_matches_contract` | ok |
| 30 | `daemon::fs_handlers::tests::test_commit_batch_db_error_rolls_back_and_replays` | ok |
| 31 | `daemon::fs_handlers::tests::test_commit_batch_error_event_pending_and_err` | ok |
| 32 | `daemon::fs_handlers::tests::test_commit_batch_normal_multi_file` | ok |
| 33 | `daemon::fs_handlers::tests::test_equivalence_real_repo_sources_old_vs_new` | ok(v1+v2) |
| 34 | `daemon::fs_handlers::tests::test_glob_match` | ok |
| 35 | `daemon::fs_handlers::tests::test_import_shards_batch_boundary` | ok |
| 36 | `daemon::fs_handlers::tests::test_import_shards_file_group_reconciliation` | ok |
| 37 | `daemon::fs_handlers::tests::test_import_shards_normal_and_missing_shard` | ok |
| 38 | `daemon::fs_handlers::tests::test_import_shards_truncated_tail_dropped` | ok |
| 39 | `daemon::fs_handlers::tests::test_is_indexable_path` | ok |
| 40 | `daemon::fs_handlers::tests::test_is_mtime_cache_hit_contract` | ok |
| 41 | `daemon::fs_handlers::tests::test_load_ignore_dir_names` | ok |
| 42 | `daemon::fs_handlers::tests::test_module_path_of` | ok |
| 43 | `daemon::fs_handlers::tests::test_parser_lang_id` | ok |
| 44 | `daemon::fs_handlers::tests::test_pipeline_equivalence_old_vs_new` | ok |
| 45 | `daemon::fs_handlers::tests::test_purge_missing_file_graph_demotes_and_removes` | ok |
| 46 | `daemon::fs_handlers::tests::test_rebuild_demotes_dangling_resolved_edges` | ok |
| 47 | `daemon::fs_handlers::tests::test_refresh_file_incremental_resolve_cross_file_edges` | ok |
| 48 | `daemon::fs_handlers::tests::test_reparse_clears_restrictive_symbol_references` | ok |
| 49 | `daemon::fs_handlers::tests::test_resolve_raw_calls_cross_file` | ok |
| 50 | `daemon::fs_handlers::tests::test_resolve_raw_calls_for_names_prunes_unrelated` | ok |
| 51 | `daemon::fs_handlers::tests::test_resolve_raw_calls_scoped_to_workspace` | ok |
| 52 | `daemon::fs_handlers::tests::test_sha256_hex` | ok |
| 53 | `daemon::fs_handlers::tests::test_upsert_file_instance_and_symbol_store_roundtrip` | ok |
| 54 | `daemon::fs_handlers::tests::test_write_commit_content_hash_reconciliation` | ok |
| 55 | `daemon::fs_handlers::tests::test_write_containment_rejects_symlink_escape` | ok |
| 56 | `daemon::fs_handlers::tests::test_write_governance_db_workspace_id_correlation` | ok |
| 57 | `daemon::fs_handlers::tests::test_write_governance_fail_closed_matrix` | ok |
| 58 | `daemon::fs_handlers::tests::test_write_governance_schema_idempotent_lease_and_append_only` | ok |
| 59 | `daemon::fs_handlers::tests::test_write_grant_commit_end_to_end` | ok |
| 60 | `daemon::fs_handlers::tests::test_write_grant_scope_fail_closed` | ok |
| 61 | `daemon::fs_handlers::tests::test_write_path_normalization_rejects_escape` | ok |

## V3 算术复核（脚本计算）

- Amdahl: 1/(0.75+0.25/4) = 1.230769 ≈ 1.23x（与 log 声称一致）
- 239 文件: 33.4983451/29.2292062 = 1.146057 ≈ 1.15x
- 2530 文件: 201.6907511/159.498924 = 1.264527 ≈ 1.26x
- 2530/239 规模趋势: 1.1034（随规模略升，方向与 log 描述一致）