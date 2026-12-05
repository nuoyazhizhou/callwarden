# AC-3 · 既有 test_daemon_autostart.py 不回归（31 条）

- 派工：tester-acceptance-f4 / task `T-1795947804163-364dfa60`（contract r1，sha256:88bd231a…）
- AC 来源：合同 `objective.description` 冻结验收语句（见 evidence-AC-1.md 偏离声明 1）
- run_revision / code_revision：`b6ffad414b3cd0c2d17fdd243df64b7099588ab2` / `b6ffad414b3cd0c2d17fdd243df64b7099588ab2` · branch：master（detached 执行）
- 证据时间：2026-11-30 20:16 +0800

## 2 环境指纹

- OS：Windows 11 x64（MINGW64_NT-10.0-26300，内核 26300）
- Python：CPython 3.14.3（`py -3` → C:\Python314\python.exe）
- pytest：9.0.2（pluggy 1.6.0；插件：pytest-timeout 2.4.0、pytest-xdist 3.8.0、anyio 4.12.1）
- rootdir：pyproject.toml（仓库自带 pytest 配置）
- CW_TEST_MODE=1；PYTHONPATH=宿主注入的 WorkBuddy CLI shim（继承环境，未手工修改）；CARGO_TARGET_DIR 不涉及（纯 Python 批次）
- run_revision = code_revision = `b6ffad414b3cd0c2d17fdd243df64b7099588ab2`（master 快进后 HEAD，detached 执行）
- 改动文件零漂移：`git diff --stat b6ffad4..HEAD -- server/daemon_autostart.py tests/test_daemon_autostart_windows.py scripts/refresh_shared_runtime.ps1` 为空；`9d63fb8` 仅增 tests/test_daemon_autostart_windows.py 100 行，`b6ffad4` 仅登记 cw_task_commit_ledger.json，生产代码零改动
- **执行工作区**：`../cw_accept_f4`（隔离 worktree，自 b6ffad4 新建）
- **工作区 HEAD**：`b6ffad414b3cd0c2d17fdd243df64b7099588ab2`；`git status --porcelain` = 0 条（干净）

## 3 命令原文

- `CW_TEST_MODE=1 py -3 -m pytest tests/test_daemon_autostart_windows.py tests/test_daemon_autostart.py --junitxml=C:/git_work/callwarden/evidence/T-1795947804163-364dfa60/reports/junit-core.xml -v`（cwd=`C:\git_work\cw_accept_f4`）

## 4 统计

**core 批（必判批）**：collected=88 passed=88 failed=0 error=0 skipped=0 xfail=0 deselected=0，rc=0，耗时 5.19s（junit-core.xml）

- 批次③判据：failures=0、errors=0、collection_errors=0（junit suite 属性核验）
- 批次④判据：required 集 skipped=0、xfail=0

## 5 必需 nodeid 完成表（脚本生成）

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

## 6 关键输出

```
============================= 88 passed in 5.50s ==============================  （console-core.txt）
```
覆盖面：TestEnsureDaemonBoundedWindow / TestEnsureHttpDaemonBoundedWindow 有界探活窗口、降级路径与超时放弃语义等既有 daemon autostart 行为。

## 7 判读

**PASS。** ① 同 AC-1 ✓；② required 31/31 passed ✓；③ 0 失败 0 错误 ✓；④ required 集 skip/xfail=0 ✓；⑤ core 批无 deselect ✓；⑥ rc=0、collected=88>0、57+31=88 对账一致 ✓。

### 取证过程偏离声明（如实记录）

1. **AC 来源降级**：contract r1 的 `acceptance_clauses` 为空数组；本组 AC 依据同一合同 `objective.description` 内冻结的验收语句派生（AC-1..AC-4，派生映射见各文件头部），并经主理人派工确认。
2. **检索降级**：仓内无 ac-map.md / test-plan.md / symbol-anchor.md 工件；三源反查降级为「AC 冻结语句 + 符号锚定（grep server/daemon_autostart.py 实证 `_build_broker_spec`/`_quote_win32_arg`/`_ps_single_quoted`/`:419` cmd.exe /c 包装/`schtasks_tr`）+ 测试文件 collect 反查」。
3. **首次执行环境事故**：初次在目录名含连字符的 worktree `../cw-accept-f4` 执行，仓库根 `__init__.py` 包化布局使根包无法作为合法标识符导入，88 条用例在 setup 阶段全部 error（`ImportError: attempted relative import with no known parent package`，自根 `__init__.py:17`）。属环境准备缺陷而非代码缺陷；该 worktree 已废弃删除，在合法标识符目录 `../cw_accept_f4` 重建后重跑。原始错误控制台输出因复用同一路径被覆盖，未能留档（操作失误，如实声明）；失败签名全文引自当次记录，全程未改任何代码或断言。
4. **console-smoke.txt 摘要行缺失**：`-q` 输出重定向后文件仅含 3 行进度点（pytest 摘要行未落盘，原因未查）；统计以 junit-smoke.xml 为权威源（167 passed），junit 由 pytest 同进程生成，可信度不受控制台缺行影响。
5. 冻结冒烟集（references/smoke.txt r2，6 文件 167 例）按 test-cw §2 强制并入，作为批次 3 独立 junit 判读，全绿。

## 8 附件指针

- `reports/junit-core.xml`
- `reports/nodeids-core.txt`
- `reports/required-AC-3.md`
- `reports/console-core.txt`

