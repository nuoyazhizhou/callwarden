# AC-2 required（18 条既有 windows 用例，core 批）（脚本生成自 junit 解析产物）

| nodeid | outcome |
|---|---|
| `tests.test_daemon_autostart_windows::test_start_daemon_windows_injects_authority_task_db` | passed |
| `tests.test_daemon_autostart_windows::test_winerror_5_goes_to_broker_never_degrade` | passed |
| `tests.test_daemon_autostart_windows::test_winerror_5_broker_unavailable_fails_closed` | passed |
| `tests.test_daemon_autostart_windows::test_winerror_801_degrade_compat_with_event` | passed |
| `tests.test_daemon_autostart_windows::test_breakaway_fallback_errors_narrowed_to_801` | passed |
| `tests.test_daemon_autostart_windows::test_broker_wmi_success_returns_popen_like` | passed |
| `tests.test_daemon_autostart_windows::test_broker_falls_back_to_schtasks_when_wmi_fails` | passed |
| `tests.test_daemon_autostart_windows::test_broker_both_unavailable_raises_structured` | passed |
| `tests.test_daemon_autostart_windows::test_broker_ps_scripts_are_ascii_with_placeholders` | passed |
| `tests.test_daemon_autostart_windows::test_broker_spec_quotes_cmdline_and_filters_env` | passed |
| `tests.test_daemon_autostart_windows::test_refresh_script_broker_and_logpath_wiring` | passed |
| `tests.test_daemon_autostart_windows::test_breakaway_fallback_set_only_801_regression_lock` | passed |
| `tests.test_daemon_autostart_windows::test_quote_win32_arg_escapes_embedded_quote` | passed |
| `tests.test_daemon_autostart_windows::test_quote_win32_arg_matches_crt_reference_matrix` | passed |
| `tests.test_daemon_autostart_windows::test_quote_win32_arg_leaves_cmd_metachars_unquoted` | passed |
| `tests.test_daemon_autostart_windows::test_broker_spec_wrapper_quotes_special_log_paths` | passed |
| `tests.test_daemon_autostart_windows::test_broker_env_pairs_reject_multiline_values` | passed |
| `tests.test_daemon_autostart_windows::test_ps_single_quoted_roundtrip` | passed |
