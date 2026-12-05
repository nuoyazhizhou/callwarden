# AC-3 required（31 条 test_daemon_autostart.py，core 批）（脚本生成自 junit 解析产物）

| nodeid | outcome |
|---|---|
| `tests.test_daemon_autostart.TestEnsureDaemonBoundedWindow::test_returns_none_when_window_expires` | passed |
| `tests.test_daemon_autostart.TestEnsureDaemonBoundedWindow::test_returns_socket_when_daemon_available` | passed |
| `tests.test_daemon_autostart.TestEnsureDaemonBoundedWindow::test_connects_after_delayed_daemon_start` | passed |
| `tests.test_daemon_autostart.TestEnsureDaemonBoundedWindow::test_protocol_readiness_probe_retries_connected_but_unready_endpoint` | passed |
| `tests.test_daemon_autostart.TestEnsureDaemonBoundedWindow::test_backoff_is_exponential` | passed |
| `tests.test_daemon_autostart.TestEnsureDaemonBoundedWindow::test_window_is_configurable` | passed |
| `tests.test_daemon_autostart.TestEnsureDaemonBoundedWindow::test_tcp_bridge_does_not_start_local_daemon` | passed |
| `tests.test_daemon_autostart.TestEnsureDaemonBoundedWindow::test_uses_client_clock_not_authoritative` | passed |
| `tests.test_daemon_autostart.TestTryConnect::test_returns_none_for_non_http_endpoint` | passed |
| `tests.test_daemon_autostart.TestTryConnect::test_returns_socket_for_listening_endpoint` | passed |
| `tests.test_daemon_autostart.TestStartDaemonWindows::test_starts_detached_process` | passed |
| `tests.test_daemon_autostart.TestStartDaemonWindows::test_returns_false_when_binary_not_found` | passed |
| `tests.test_daemon_autostart.TestStartDaemonMacos::test_activates_launchd_label` | passed |
| `tests.test_daemon_autostart.TestStartDaemonMacos::test_returns_false_on_failure` | passed |
| `tests.test_daemon_autostart.TestStartDaemonMacos::test_handles_missing_launchctl` | passed |
| `tests.test_daemon_autostart.TestStartDaemonLinux::test_activates_systemd_user_unit` | passed |
| `tests.test_daemon_autostart.TestStartDaemonLinux::test_returns_false_on_failure` | passed |
| `tests.test_daemon_autostart.TestStartDaemonLinux::test_handles_missing_systemctl` | passed |
| `tests.test_daemon_autostart.TestFindDaemonBinary::test_env_var_takes_priority` | passed |
| `tests.test_daemon_autostart.TestFindDaemonBinary::test_returns_none_when_not_found` | passed |
| `tests.test_daemon_autostart.TestFindDaemonBinary::test_finds_via_path` | passed |
| `tests.test_daemon_autostart.TestGetDefaultEndpoint::test_uses_manifest_endpoint` | passed |
| `tests.test_daemon_autostart.TestGetDefaultEndpoint::test_falls_back_to_default_https_endpoint` | passed |
| `tests.test_daemon_autostart.TestConfigConstants::test_default_window_is_10_seconds` | passed |
| `tests.test_daemon_autostart.TestConfigConstants::test_backoff_parameters_reasonable` | passed |
| `tests.test_daemon_autostart.TestDaemonClientAutoRoute::test_delayed_daemon_serves_real_client_query` | passed |
| `tests.test_daemon_autostart.TestDaemonClientAutoRoute::test_unavailable_auto_client_returns_local_result` | passed |
| `tests.test_daemon_autostart.TestEnsureHttpDaemonBoundedWindow::test_succeeds_on_nth_probe_within_window` | passed |
| `tests.test_daemon_autostart.TestEnsureHttpDaemonBoundedWindow::test_single_probe_failure_does_not_give_up_immediately` | passed |
| `tests.test_daemon_autostart.TestEnsureHttpDaemonBoundedWindow::test_returns_none_when_window_expires` | passed |
| `tests.test_daemon_autostart.TestEnsureHttpDaemonBoundedWindow::test_default_probe_uses_try_http_connect` | passed |
