# 20.6-C1 证据：cli local/auto 分支删除与 route_task_write/read daemon 单轨 fail-closed

- 任务：T-1796110768178-3a8e23cc（20.6 删除 Python 本地直连模式与 db/ 生产路径）
- 步骤：S-1796110768207-3c3e57f0（20.6）
- 提交：Commit 1（C1/5）
- 执行者：trae-executor / inst-1793414579172-exec / sess-1793414579172 / DeepSeek-V4.1-Flash
- 日期：2026-12-06

## 范围（用户批准的扩大白名单内）

生产代码 3 文件 + 回归修复 1 文件 + 测试适配 19 文件。

## 生产改动

### server/daemon_client.py

- `route_task_write` / `route_task_read` 重写为 2 参 daemon 单轨签名：
  request_id 注入 → task.report 走 snapshot publish（直接用
  `HttpDaemonRpcClient.get_instance()`）→ `_get_rpc_client_for_route()`
  → workspace 注入（supersede 方法与 task-scoped authority request 跳过
  inject）→ `call_with_autostart`（有则用，否则 `call`）。
- `DaemonRemoteError` 业务错误原样透传；其余连接级异常统一 fail-closed
  包装为 `DaemonUnavailableError`（消息「任务写/读操作 daemon 连接失败」）。
- `route_worker_call` / `_is_task_write` 整删；`get_task_write_policy`
  import 移除。
- `assert_supersede_no_local_fallback` 收紧为仅对
  `TASK_SUPERSEDE_ROUTE_POLICY` 声明的方法（fallback=forbidden）在非
  local 模式抛专用消息；其余方法保留原始连接错误原因（修复通用包装
  消息被政策文案覆盖的问题）。

### cli/main.py

- 删除 37 个 `_local*` 函数与 local/auto 模式分支；41 处 3 参调用改 2 参。
- `_fetch_contract_claim` 直接 `route_task_read("task.contract_get", ...)`；
  `_validate_identity_routed` 恒 True；`_governance_gate` 删 local 短路；
  `_route_lease_write` / `_route_has_blocking_findings` 2 参。
- local 路径仅 `CW_TEST_MODE=1` 兼容测试显式打开；生产配置下禁止打开
  任何本地数据库文件（后续 C2-C4 完成 server/、cicd/、db/ 残余清零）。

### server/web_gateway.py

- `_no_local_fallback` 删除，4 个调用点改 2 参。

### rust_ext/src/daemon/task_collab_shared.rs（既有回归修复）

- `TASK_CREATE_FROZEN_FIELDS` 增加 `client_class`。修复：pytest 环境下
  Python 客户端 `_apply_client_class` 注入 `client_class` 供 daemon
  data-class guard 审计，而 parent-aware create 严格字段校验将其判为
  `E_TASK_CREATE_UNKNOWN_FIELD`，导致 test_lease_gate_empirical 全部
  parent-aware 用例被拒（与本 commit Python 改动无关的既有集成回归）。

## 测试改动（19 文件）

- tests/conftest.py：RouteStub `_dispatch` 支持 callable payload
  （per-task 动态回包）；删除无人使用的 use_fallback 分支。
- tests/test_shared_task_writer.py：重写——删除 3 个 local 语义测试与
  subprocess 退出码测试（local 模式现真连 HTTP，无确定性失败环境变量，
  且有 spawn 真实 daemon 风险）；保留 autostart seam 测试去 3 参。
- tests/test_task_supersede_route_authority.py：8 处调用去 NO_FALLBACK
  第 3 参 + 删哨兵定义。
- tests/test_task_quality_cli.py：2 处 use_fallback 改为
  `task.has_blocking_findings` per-task reply。
- tests/test_cli_task_c9_subcommands.py：删除
  test_completion_review_handles_missing_db_method（local 回退路径已删）。
- tests/test_cli_task_next_remediation.py / test_cli_094_http_rpc.py /
  test_cli_075_http_rpc.py：fake 路由函数补默认参数。
- tests/test_http_compat_worker_batch.py：删除 TestRouteWorkerCall 类 +
  mock_route_env fixture + route_worker_call/DaemonUnavailableError/
  MagicMock/NOT_WHITELISTED 残留。
- tests/test_internal_stats_top_files_http_rpc.py：删除
  test_int001_route_worker_call_fail_closed_after_retirement。
- tests/test_task_create_parent_governance.py：local 测试改名
  test_local_governed_route_fails_closed（patch _get_rpc_client_for_route
  + _DeadClient，local 模式现真连 HTTP）。
- tests/test_windows_daemon_writer_e2e.py：enterprise/auto/local 三模式
  均 fail-closed 断言 DaemonUnavailableError。
- tests/test_lease_gate_empirical.py：_run_fail_closed_case 删除已删
  属性的 monkeypatch（get_task_write_policy / is_daemon_required）。
- tests/test_task_supersede_cli.py：supersede fail-closed 去 fallback。
- tests/test_http_core_bootstrap.py / test_task_report_snapshot_authority.py /
  test_cli_091_http_rpc.py / test_cli_092_http_rpc.py /
  test_cli_079_http_rpc.py / test_legacy_write_jobs_baseline.py：
  2 参签名适配。

## 验证结果

- py_compile：20 个生产/测试文件全部通过。
- 单测：test_shared_task_writer / test_task_supersede_route_authority /
  test_task_quality_cli / test_cli_task_c9_subcommands /
  test_cli_task_next_remediation / test_cli_094 / test_http_compat_worker_batch /
  test_internal_stats_top_files_http_rpc / test_task_create_parent_governance /
  test_http_core_bootstrap / test_cli_092 / test_task_supersede_cli =
  128 passed；test_cli_091 / test_cli_075 / test_cli_079 /
  test_legacy_write_jobs_baseline / test_task_report_snapshot_authority = 5 passed。
- e2e（真实 daemon，cargo build --release 11m53s 后重跑）：
  test_lease_gate_empirical + test_windows_daemon_writer_e2e = 22 passed
  （原 1 failed 的 test_close_keeps_child_gate 由 client_class frozen
  fields 修复后转绿）。
- 冒烟：`cw --help` / `cw stats` exit 0（symbol_count 941114）。
- cargo build：release profile 完成，2 warnings（既有，无错误）。
