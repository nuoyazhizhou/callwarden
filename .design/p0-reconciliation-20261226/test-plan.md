# 证据计划

基线仅用于诊断。文件为 C:/Users/wanpi/.codex/visualizations/2026/12/26/01a2b01f-d32c-7843-883b-e8cfc17898ba/ 下 select.txt、current.xml、tests.csv 与 p0/ 下四份检查日志。收集 345，326 通过、5 失败、14 跳过。缺同版二进制导致 13 个跳过，另一个缺历史报告。并发 0 次启动单独验证，不能直接归咎生产锁。

1. 只在全新、固定提交工作树执行。分配隔离 CARGO_TARGET_DIR、HOME、CALLWARDEN_HOME、端点、证书、DB 和日志，禁复用共享 daemon。核 Rust 锁文件、工具链、二进制版本及文件 SHA，启动前解除继承的共享入口。Windows 下必须验证测试实际消费的路径与构建清单一致。
2. 三源反查按 contracts.md 的 AC、symbol-anchor.md 的代码位置、实际差异反向关联，加 ABI、i18n、文档、路由与六文件冒烟。先收集 required nodeid，再以同版运行。原 21 文件见下。另加 tests/acceptance/inventory/mcp/test_mcp_tools.py 和 docs/testing/manifests/frozen/test_frozen_inventory.py 及变更触发的用例。旧 173/206 报告不得拿现版伪造。
3. 运行 tokenslim run python -m pytest --collect-only -vv 和 tokenslim run python -m pytest -vv --import-mode=importlib --junitxml=<轮次文件>，均显式附文件集，TP-08M 按其隔离要求单独 --noconftest。Rust 先 cargo test --lib -- --list，按项目 cargo_test_evidence.py 分批产生 JUnit。单批 Python ≤800、Rust ≤300，命令均经 tokenslim run。不得删减节点刷绿。
4. 同一组合提交跑 scripts/gen_route_matrix.py --check、scripts/verify_route_matrix.py、scripts/gen_category_overview.py --check、docs/testing/gen_test_cases.py --check、validate_frozen.py --self-check 和 --verify-freeze、validate_skip.py --self-check，及版本对应的 TP-01 校验。Ruff 分开运行 isolated F401 和配置全量。历史 E402/F841 不混入专项通过结论。
5. 证据按 evidence/<节点>/<轮次>/ 保存，manifest 含 task/step/REQ、代码与运行版本、工作区、输入输出 SHA、命令、rc、required、JUnit、异常、差集、回滚和脱敏回执。每次必须同版、required 全过、无 skip/xfail、无 deselect、返回零且收集数量精确相等。失败保留，独立复验与裁决核同一提交。禁止令牌入盘。
6. 退回沿原卡 fix_defect。历史六红中未能按当前源码定位的四项只列候选，先运行 B5 对应失败，按精确 nodeid、scope 和现有任务重新去重。禁止按历史简称先开空白单。

### 起始文件集

- tests/convergence/test_graph_model_adapters.py
- tests/test_cert_expiry_monitor.py
- tests/test_cli_daemon_stop.py
- tests/test_client_cert_auto_renew.py
- tests/test_d2_concurrent_read_during_long_write.py
- tests/test_d3_real_process_spawn_guard.py
- tests/test_http_compat_read_cutover.py
- tests/test_http_index_job_cutover.py
- tests/test_mcp_server_full.py
- tests/test_remote_snapshot_upload.py
- tests/test_shared_task_writer.py
- tests/test_architecture_doc.py
- tests/test_category_source.py
- tests/test_mcp_tools_naming.py
- tests/convergence/test_graph_model_migration_adapters.py
- tests/test_abi_contract.py
- tests/test_i18n_key_existence.py
- tests/test_i18n_placeholder_consistency.py
- tests/test_cli_reference_sections.py
- tests/test_external_import_scope.py
- tests/convergence/test_db_retire_prod_purity.py