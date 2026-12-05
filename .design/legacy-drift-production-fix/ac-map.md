# REQ-PYTEST-BASELINE · ac-map.md（legacy-drift-production-fix）

- feature：legacy-drift-production-fix ｜ R 阶段：R3 基线冻结 ｜ 生成时间：2026-12-02 13:05 +0800 ｜ 依据 HEAD：`f17c6286ed5138a21d47cc5689376d5e044a40b2`
- AC 方法与判据在冻结时写明；证据由 executor 采集、tester 复核、reviewer 审定。

| AC | Given / When / Then | 证据采集方式 | 绑定 step |
|---|---|---|---|
| AC-1 | Given GAP #1（cli/journal.py sqlite3 违例），When 实施方案 b' 搬移收口，Then `py -3 scripts/check_client_purity.py` rc=0，且 tests/convergence/test_m2_client_purity.py::test_check_client_purity_script_exit_zero 转绿，journal CLI 行为与并发语义零回归 | closure-evidence.md 记录 gate rc + pytest nodeid 输出贴段 | S0 |
| AC-2 | Given GAP #2（query_write_audit_events rust 侧已就位、python 侧缺失），When 补 facade + TOOL_MODULES/ROUTE_OVERRIDES 登记 + --emit-json 重生成，Then `py -3 scripts/verify_route_matrix.py` rc=0；tests/test_route_matrix_generation.py（3 测）与 tests/convergence/test_m1_route_matrix.py（1 测）转绿；--emit-json 二次运行 diff 为空（disk==build_matrix 幂等） | closure-evidence.md 记录 verify rc + 4 nodeid 绿 + 幂等 diff 输出 | S1 |
| AC-3 | Given GAP #3（mcp_server.py 硬编码中文回潮，豁免 #7 挂账），When t() 化 + 双 catalog 补 key + 撤豁免，Then tests/test_mcp_i18n_messages.py::test_converted_module_has_no_runtime_chinese_literals[server/mcp_server.py] 转绿；`.design/pytest-baseline-reconciliation/exemptions.md` 不再含 #7；`py -3 -m pytest tests/ -m baseline_exempt --collect-only -q` 与 exemptions.md 集合一致 | closure-evidence.md 记录 nodeid 绿 + collect-only 与清单 diff 输出 | S2 |
| AC-4 | Given 本单全部 git diff，When 对账，Then 触面限于 envelope allowed_edit_scope；rust_ext/** 与权威审计链（db/db_audit_chain.py 等）零改动；tests/test_route_matrix_generation.py、tests/convergence/test_m1_route_matrix.py、tests/convergence/test_m2_client_purity.py 断言本体零改动 | closure-evidence.md 附 git diff --stat + 违例文件核查说明 | S3 |
| AC-5 | Given 开工与收尾时点，When HEAD 对账，Then 双 HEAD（开工时点与 f17c6286ed5138a21d47cc5689376d5e044a40b2 规划基线）登记于 closure-evidence.md；锚点行号漂移逐项甄别（按符号名复核）；不得覆盖并行提交 | closure-evidence.md 双 HEAD 段落 + 逐项甄别记录 | S0/S3 |

人工复核判据：AC-1/2/3 的 gate rc=0 与测试全绿为硬判据；AC-4 触面越界即 fail；AC-5 HEAD 漂移不阻塞但须如实登记。豁免一致性（AC-3 末条）以两侧集合相等为判据。
