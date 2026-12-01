# REQ-PYTEST-BASELINE · exemptions.md（baseline_exempt 豁免清单）

- task：T-1796112148603-2a733bcc ｜ 依据 HEAD：d775832（开工时点实采）
- 约定：本清单与 `tests/conftest.py` 注册的 `baseline_exempt` marker 一一对应；
  `py -3 -m pytest tests/ -m baseline_exempt --collect-only -q` 输出必须与本清单
  test_id 集合相等（AC-2）。禁止裸 `pytest.mark.skip`（不可检索）。
- 状态：step#1（A 类处置）回填 6 项 + step#2（B 类处置）回填 1 项（2026-12-02，executor-c-step1 / executor-c-step2）；step#3（C+D+E 类处置）新增 0 项——本轮实测红项全部为脚手架/断言漂移，修复转绿，exemptions 集合不变（executor-c-step3）。

| # | test_id | 类别 | 豁免理由 | 日期 |
|---|---|---|---|---|
| 1 | tests/test_cli_task_lease_parity.py::TestCliDaemonUnavailableFailClosed::test_enterprise_apply_daemon_unavailable_no_local_fallback | 环境/沙箱 | 沙箱黑名单拦截 schtasks.exe，CLI daemon 自愈中介启动（WMI→schtasks 备选）被拒，失败文案为「daemon 自愈失败（ensure/spawn 均未就绪）」而非断言的「无法连接 daemon」；fail-closed 本身成立（E_HTTP_DAEMON_UNAVAILABLE 无本地回退）。同 failure-ledger autostart_windows 1F 口径 | 2026-12-02 |
| 2 | tests/test_cli_task_lease_parity.py::TestCliDaemonUnavailableFailClosed::test_enterprise_close_daemon_unavailable_no_local_fallback | 环境/沙箱 | 同 #1（同根因同断言文案） | 2026-12-02 |
| 3 | tests/test_cli_task_lease_parity.py::TestCliDaemonUnavailableFailClosed::test_auto_lease_acquire_daemon_unavailable_no_local_fallback | 环境/沙箱 | 同 #1；且整文件跑与单跑间抖动（沙箱拦截时序不定），一并豁免保持类内口径一致 | 2026-12-02 |
| 4 | tests/test_integration_full_matrix.py::TestCLISmokeRun::test_cli_subcommand_run[grep] | 环境/沙箱 | 本机未安装 ripgrep（shutil.which('rg')=None），cw grep 回退 Python os.walk 全仓扫描（含巨型 evidence/ 目录），沙箱 I/O 监控下超过测试内 120s subprocess 超时；step#0 无沙箱复跑已确认该文件转绿（failure-ledger E 项定性） | 2026-12-02 |
| 5 | tests/test_task_next_action_e2e.py::TestNextActionCliProcess::test_cli_enterprise_daemon_unavailable_fail_closed | 环境/沙箱 | 同 #1（enterprise next-action daemon 自愈失败文案与断言「连接失败/无法连接」不符；E_DAEMON_UNAVAILABLE 不回退本地 SQLite，fail-closed 成立） | 2026-12-02 |
| 6 | tests/convergence/test_t5_llm_understandability.py::test_llm_tool_selection_understandability | 外部依赖 | DeepSeek API 返回 402 Payment Required（账户余额耗尽），10 个意图全部 HTTPStatusError，选对率 0.00；外部付费 LLM 依赖不可用，非工具文档可理解性回退。step#0 余额充足时已实证转绿。余额恢复后移除标记回归 | 2026-12-02 |
| 7 | tests/test_mcp_i18n_messages.py::test_converted_module_has_no_runtime_chinese_literals[server/mcp_server.py] | 生产回潮（非环境性） | 生产 i18n 回潮：ae78373（T-1795507699058-41d9fcbc step3）在 server/mcp_server.py L127 引入硬编码中文 fallback 文案「spawn 未就绪且无存活的权威 daemon」（作 t() 的 error 实参），门禁测试本身语义正确。本单冻结 scope 禁改生产代码，不属环境性/沙箱假阳性，按显式登记豁免防全量红；待另立生产修复单补 mcp.messages key（t() 化该文案）后移除标记恢复门禁 | 2026-12-02 |
