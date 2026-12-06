# 20.6-C5 证据：tests/ CW_TASK_WRITE_POLICY 残留清理与 local 模式断言退役

- 任务：T-1796110768178-3a8e23cc（20.6）
- 步骤：S-1796110768207-3c3e57f0（20.6）
- 提交：Commit 5（C5/5）
- 执行者：trae-executor / inst-1793414579172-exec / sess-1793414579172 / DeepSeek-V4.1-Flash
- 日期：2026-12-06

## 改动

### 1. `CW_TASK_WRITE_POLICY` 环境变量残留（10 文件 16 处）

`config.TASK_WRITE_POLICY` / `get_task_write_policy()` 已在 C4 删除（daemon 单轨后
Python 不再决定任务写入策略），测试侧的注入/剔除随之失效，统一清理：

- 直接注入删行：`test_cli_task_claim_recover.py`（2）、`test_cli_task_lease_parity.py`、
  `test_task_create_subtask_steps.py`、`test_task_next_action_e2e.py`、
  `test_task_step_resolve_e2e.py`、`test_task_supersede.py`、
  `test_task_supersede_daemon.py`、`test_phase4_daemon_client.py`（monkeypatch.setenv）。
- `_CLI_ENV_KEYS` 剔除项：`test_task_close_gate.py`、`test_task_split_steps.py`。
- 子进程 env 字典项：同两文件的 `_CLI_ENV` 映射。
- env 白名单元组：`test_task_create_subtask_steps.py:392`。
- `_cli_env(..., extra={"CW_TASK_WRITE_POLICY": "isolated"})`：`test_task_step_resolve_e2e.py`。
- 保留 `test_shared_task_writer.py:4` 的 docstring 说明（"无 ``CW_TASK_WRITE_POLICY``
  分桶"），该描述正是当前事实。

### 2. local 模式专属文案断言退役（C1 行为变更的遗留断言）

C1 已删除 CLI local/auto 分支（daemon 单轨 fail-closed），以下用例仍断言错误消息含
「local 模式」：

- `test_task_next_action_e2e.py::TestNextActionCliProcess::test_cli_local_mode_fail_closed`
- `test_task_step_resolve_e2e.py::TestStepResolveCliProcess::test_cli_local_mode_fail_closed`

改为断言 `code == E_DAEMON_UNAVAILABLE` 且消息含 `daemon`（fail-closed 语义不变），
docstring 说明 C1 后的统一行为。

## 验证结果

- py_compile：10 个改动测试文件全部 exit 0。
- `pytest -k "local_mode_fail_closed"`（2 用例）：2 passed。
- `pytest test_cli_task_claim_recover.py -k "daemon_unavailable_fail_closed"`：1 passed。
- 其余 10 文件合集：102 passed / 4 skipped / 0 failed。

## 已知既有 flaky（非本次引入）

`test_cli_task_claim_recover.py::TestCliClaimRecover::test_daemon_unavailable_fail_closed`
在**同文件顺序执行**时，CLI 子进程 daemon 自愈（ensure/spawn）超时 90s；单独 `-k`
执行通过。已在 C4 提交（`ef92162`）的独立 worktree 复跑同一命令，**同样复现超时**
→ 属既有环境性 flaky（daemon 自愈中介在沙箱内卡住），与 C5 改动无关，未放宽该用例。
