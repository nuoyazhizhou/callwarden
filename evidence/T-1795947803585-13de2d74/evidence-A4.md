# A4 · 冻结范围全绿：pytest tests/test_daemon_autostart_windows.py tests/test_host_process_registry.py = 47 passed rc=0

- 结论：**PASS**
- Task：T-1795947803585-13de2d74 · AC 来源：contract r2 acceptance_clauses 第 4 条（逐字）
- run_revision：`7f8138e4f21ee64225b4f2fe91cb1925e549a984` · code_revision：同（本轮冻结评审版本，PASS verdict V-7dbee7e50aa17eb27e1b1ad5 所评版本）
- branch：detached（隔离 worktree）· 证据时间：2026-11-30 19:34 +0800

## 环境指纹

- OS：Windows-11-10.0.26300-SP0（x64）
- Python：CPython 3.14.3（`C:\Python314\python.exe`，经 `py -3`）· pytest 9.0.2
- 仓库依赖：pyproject `[tool.pytest.ini_options]` addopts=`-q --tb=short`（与主工作区逐字相同，同 commit）
- CW_TEST_MODE：未设置（与冻结命令原文一致，未注入任何环境变量）
- 执行工作区：`../cw_accept_t17959474`（隔离 worktree，`git worktree add --detach` 于 7f8138e4）
- 工作区 HEAD：`7f8138e4f21ee64225b4f2fe91cb1925e549a984`（= run_revision；执行前后 `git status --porcelain` 均为 0 行）
- 主工作区污染声明：`c:/git_work/callwarden` 有无关在途文件（deliverables 下一 JSON 修改 + 未跟踪目录），均不在 allowed_edit_scope 三文件内、不在测试导入路径；主工作区三份 scope 文件 `git status --porcelain` 为空。本轮全部在隔离 worktree 执行，不受影响。
- 取证环境记录（如实披露）：前两次执行因取证方环境误配失败——①注入 `PYTHONPATH=.` 触发包导入错位；②首建 worktree 目录名含连字符（`cw-accept-T17959474`），pytest 按包名解析目录名失败。两次均为 ERROR（收集/导入层，非断言失败），已由合规环境重建排除；两次原始输出未保留（被本轮权威运行覆盖），此处如实记录，不影响本轮判定的有效性——失败源于 harness 而非被测代码。

## 命令原文

```text
# 批次1（A4 required，即 contract r2 冻结命令原文 + junitxml + -q）
cd C:/git_work/cw_accept_t17959474
py -3 -m pytest tests/test_daemon_autostart_windows.py tests/test_host_process_registry.py --junitxml=C:/git_work/callwarden/evidence/T-1795947803585-13de2d74/reports/junit-batch1.xml -q
# PYTEST_EXIT=0
```

```text
# 批次2（test-cw 冻结冒烟集并入，smoke.txt r2 六文件，非 required）
cd C:/git_work/cw_accept_t17959474
py -3 -m pytest tests/test_abi_contract.py tests/test_i18n_key_existence.py tests/test_i18n_placeholder_consistency.py tests/test_cli_reference_sections.py tests/test_external_import_scope.py tests/convergence/test_db_retire_prod_purity.py --junitxml=C:/git_work/callwarden/evidence/T-1795947803585-13de2d74/reports/junit-batch2-smoke.xml -q
# SMOKE_EXIT=0
```

## 统计

| 批次 | collected | passed | failed | error | skipped | xfail | deselected | rc |
|---|---|---|---|---|---|---|---|---|
| batch1（required，A4 冻结范围） | 47 | 47 | 0 | 0 | 0 | 0 | 0 | 0 |
| batch2（冻结冒烟集，备查） | 167 | 167 | 0 | 0 | 0 | 0 | 0 | 0 |

junit testsuite attrs（batch1，脚本读取）：`tests=47 failures=0 errors=0 skipped=0 time=2.503s`；outcome counts：`{'passed': 47}`。

## 必需 nodeid 完成表

required 集（三源反查：源 A=contract r2 冻结命令两文件全集；源 B=符号 `_WIN32_BREAKAWAY_FALLBACK_ERRORS` 及 {5}/{801} 字面量在 tests/ 命中 5 处断言，分布于下列测试；源 C=changed_files 三文件同名测试种子；强制并入未触发——4889d8c/5e68c11 均未触 MCP 注册/RPC schema/pyproject/cicd/i18n/docs；冒烟兜底=batch2）。**A4 的 required 集 = batch1 全部 47 条**（contract r2 冻结命令即为两文件全集），下表由 `reports/parse_junit_evidence.py` 从 junit-batch1.xml 生成，全列未折叠（完整表含文件头见 `reports/batch1-nodeids.txt`，下表逐字复制该脚本输出）：

| nodeid | outcome | required |
|---|---|---|
| tests/test_daemon_autostart_windows.py::test_start_daemon_windows_injects_authority_task_db | passed |  |
| tests/test_daemon_autostart_windows.py::test_winerror_5_goes_to_broker_never_degrade | passed | Y |
| tests/test_daemon_autostart_windows.py::test_winerror_5_broker_unavailable_fails_closed | passed |  |
| tests/test_daemon_autostart_windows.py::test_winerror_801_degrade_compat_with_event | passed | Y |
| tests/test_daemon_autostart_windows.py::test_breakaway_fallback_errors_narrowed_to_801 | passed |  |
| tests/test_daemon_autostart_windows.py::test_broker_wmi_success_returns_popen_like | passed |  |
| tests/test_daemon_autostart_windows.py::test_broker_falls_back_to_schtasks_when_wmi_fails | passed |  |
| tests/test_daemon_autostart_windows.py::test_broker_both_unavailable_raises_structured | passed |  |
| tests/test_daemon_autostart_windows.py::test_broker_ps_scripts_are_ascii_with_placeholders | passed |  |
| tests/test_daemon_autostart_windows.py::test_broker_spec_quotes_cmdline_and_filters_env | passed |  |
| tests/test_daemon_autostart_windows.py::test_refresh_script_broker_and_logpath_wiring | passed |  |
| tests/test_daemon_autostart_windows.py::test_breakaway_fallback_set_only_801_regression_lock | passed | Y |
| tests/test_daemon_autostart_windows.py::test_quote_win32_arg_escapes_embedded_quote | passed |  |
| tests/test_daemon_autostart_windows.py::test_quote_win32_arg_matches_crt_reference_matrix | passed |  |
| tests/test_daemon_autostart_windows.py::test_quote_win32_arg_leaves_cmd_metachars_unquoted | passed |  |
| tests/test_daemon_autostart_windows.py::test_broker_spec_wrapper_quotes_special_log_paths | passed |  |
| tests/test_daemon_autostart_windows.py::test_broker_env_pairs_reject_multiline_values | passed |  |
| tests/test_daemon_autostart_windows.py::test_ps_single_quoted_roundtrip | passed |  |
| tests/test_host_process_registry.py::test_schema_and_atomic_publish | passed |  |
| tests/test_host_process_registry.py::test_pid_reuse_negative_is_not_alive | passed |  |
| tests/test_host_process_registry.py::test_pid_reuse_stale_entry_is_reconciled_and_not_counted | passed |  |
| tests/test_host_process_registry.py::test_missing_start_time_fails_closed | passed |  |
| tests/test_host_process_registry.py::test_webui_registration_does_not_trigger_daemon_guard | passed |  |
| tests/test_host_process_registry.py::test_daemon_restart_does_not_kill_webui_entry | passed |  |
| tests/test_host_process_registry.py::test_authority_partition_isolation | passed |  |
| tests/test_host_process_registry.py::test_manifest_authority_wins_when_registry_points_elsewhere | passed |  |
| tests/test_host_process_registry.py::test_manifest_dead_registry_alive_is_conflict_authority_manifest | passed |  |
| tests/test_host_process_registry.py::test_no_conflict_when_manifest_alone_is_authority | passed |  |
| tests/test_host_process_registry.py::test_authority_diagnostic_reuses_manifest_comparison | passed |  |
| tests/test_host_process_registry.py::test_spawn_refuses_second_daemon_when_authority_alive | passed |  |
| tests/test_host_process_registry.py::test_spawn_fail_closed_without_authoritative_bind | passed |  |
| tests/test_host_process_registry.py::test_spawn_uses_explicit_http_bind | passed |  |
| tests/test_host_process_registry.py::test_mcp_startup_reports_already_running_diagnostic | passed |  |
| tests/test_host_process_registry.py::test_acquire_host_daemon_mutex_real_no_unbound_error | passed |  |
| tests/test_host_process_registry.py::test_acquire_host_daemon_mutex_host_level_shared_lock | passed |  |
| tests/test_host_process_registry.py::test_spawn_alive_false_full_path_with_real_mutex | passed |  |
| tests/test_host_process_registry.py::test_concurrent_spawn_two_endpoints_only_one_daemon | passed |  |
| tests/test_host_process_registry.py::test_webui_registration_integration | passed |  |
| tests/test_host_process_registry.py::test_spawn_breakaway_job_flags_and_fallback | passed | Y |
| tests/test_host_process_registry.py::test_spawn_http_daemon_uses_breakaway_helper | passed |  |
| tests/test_host_process_registry.py::test_degrade_event_jsonl_persisted_on_fallback | passed |  |
| tests/test_host_process_registry.py::test_degrade_event_write_failure_does_not_block_spawn | passed |  |
| tests/test_host_process_registry.py::test_spawn_stderr_redirected_to_persistent_log | passed |  |
| tests/test_host_process_registry.py::test_reconcile_stale_records_death_metrics | passed |  |
| tests/test_host_process_registry.py::test_reconcile_stale_lifetime_null_when_start_time_missing | passed |  |
| tests/test_host_process_registry.py::test_reconcile_stale_startup_via_spawn | passed |  |
| tests/test_host_process_registry.py::test_reconcile_stale_helper_static_wiring | passed |  |

派工指定的四条关键用例（回归锁 + 三条不回归用例）脚本校验输出：

```text
# REQUIRED OK: tests/test_daemon_autostart_windows.py::test_breakaway_fallback_set_only_801_regression_lock -> passed
# REQUIRED OK: tests/test_daemon_autostart_windows.py::test_winerror_5_goes_to_broker_never_degrade -> passed
# REQUIRED OK: tests/test_daemon_autostart_windows.py::test_winerror_801_degrade_compat_with_event -> passed
# REQUIRED OK: tests/test_host_process_registry.py::test_spawn_breakaway_job_flags_and_fallback -> passed
```

## 关键输出

```text
...............................................                          [100%]
47 passed in 2.50s
```

（batch1 stdout 全文：`reports/batch1-stdout.txt`；无失败片段可摘——0 failed 0 error）

## 判读

六条件逐条结论：

1. **① revision 一致且零漂移**：run_revision = 工作区 HEAD = `7f8138e4f21ee64225b4f2fe91cb1925e549a984`（隔离 worktree detach 建立时与执行后两次 `git rev-parse` 一致）；code_revision 存在且与本轮冻结评审版本一致；`git diff --stat <code_revision>..HEAD -- <三份 changed_files>` 为空；冻结提交 4889d8c、5e68c11 均经 `git merge-base --is-ancestor` 验证为 HEAD 祖先。→ 满足
2. **② required 全部 passed**：required = batch1 全集 47 条，junit 中 47/47 outcome=passed（脚本生成表逐条核对）。→ 满足
3. **③ failures/errors/collection_errors = 0**：junit attrs `failures=0 errors=0`；收集错误 0（47 条全部收集并执行）。→ 满足
4. **④ required 集 skipped/xfail = 0**：junit `skipped=0`，outcome counts 无 skipped/xfail。→ 满足
5. **⑤ deselected ∩ required = ∅**：未使用 `-k`/`--deselect`，deselected=0。→ 满足
6. **⑥ rc=0 且 collected>0 且 collected==len(required)**：PYTEST_EXIT=0；collected=47；len(required)=47。→ 满足

附加：冻结冒烟集（batch2，167 例）rc=0 全绿，主链路无整仓级回归。任务描述原文的三条既有用例与新增回归锁均绿。

**结论：A4 = PASS，六条件全满足，无 GAP、无 BLOCKED、无 N/A。**

## 附件指针

- junit 原件（batch1）：`evidence/T-1795947803585-13de2d74/reports/junit-batch1.xml`
- junit 原件（batch2 冒烟）：`evidence/T-1795947803585-13de2d74/reports/junit-batch2-smoke.xml`
- batch1 stdout 原件：`evidence/T-1795947803585-13de2d74/reports/batch1-stdout.txt`
- batch2 stdout 原件：`evidence/T-1795947803585-13de2d74/reports/batch2-smoke-stdout.txt`
- 脚本生成 nodeid 表：`evidence/T-1795947803585-13de2d74/reports/batch1-nodeids.txt`（batch1）与 `reports/batch2-smoke-nodeids.txt`（batch2）
- 解析脚本（可复现 nodeid 表）：`evidence/T-1795947803585-13de2d74/reports/parse_junit_evidence.py`
