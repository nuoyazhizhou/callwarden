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

## CT-01 验收补充

第二批每卡的输入与负例见 contracts.md，命令与边界见 second-wave.json。A1 的 release 取自 05f1a7f6，020d8a49 仅增加本批之前设计、证据、A5 测试和 A6 文档。B5 必须以集成版重新构建 lib，严禁拿 A1 当新构建的证明。B5 与 B2 是取证，须同时报告诊断结果与基线是否通过。红项或必测缺失不能宣称验收绿。B3 与重负载错峰。A2 保留旧 TP-06，新增显式隔离输入后方可按实参运行，禁止裸跑覆盖旧输出。

收集 required 集再运行，记录固定提交、实际 paths、环境与产物摘要、collection、JUnit 或原生 Rust 列表和完整日志。必测全过、数量和集合匹配、无 skip/xfail，正负分支均核验。清单按卡分轮，保存原始失败及复验，禁止凭退出码或手填统计放行。

## CT-02

命令及必测项见 contracts.md。Rust 1.96.0、锁文件、独立命名分支和专属 target。保留基线复现、原生列表、准确过滤名与最终逐项结果。Python 记录收集集合和 JUnit。所有证据需有实际版本、命令、退出码、正负例和摘要。每卡独立审批，失败按原卡处理。

四项修复集成后再在具名分支复跑 Rust 全量，并核 probe_source_tree_finds_git_repo。r2_full_build_probe 默认 ignored，单独隔离执行，R2_PROBE_ROOT 用授权测试树，R2_PROBE_DB 必须新建专属临时目录下的空闲路径（探针会删库），记录 R2_PROBE_PHASE。单测通过前保留缺口。B2 记录 raw 4/4 和包装命令的历史时序失败，B6 再按同版核验。

CT-03 · AC-A4 见 contracts.md。先核原件，原子写入，再换全新 CW_A3_RUN_ROOT 复验。采集原件、正式清单、矩阵三方对账，工具名与 schema 必须逐项匹配原件。记录首次采集时实际 HEAD。不得将当前清单写入之后的提交号回填为原始来源。

## CT-04 · 2026-12-27 · 并行只读取证

- AC-A9 对照 CONTRACT.md 和 validate.py 自检，保存名称、分类、消费者、原始摘要及同数量换名反例。已观察到 BUILD_ENV.md、COVERAGE_AUDIT.md、STATIC_AUDIT.json、TESTING_PLAN.md、TEST_CASES.md 五处漂移，按固定版本复核。变更提案须能逐项追溯到来源。
- AC-B4 对照测试函数及历史对象，保存检索清单、来源验证、仅有数字的反例与 JUnit。未找到时完整记录覆盖范围和缺口，提出替代验收条件。不可见的归档单列。使用树外临时目录，禁写字节码。
- 诊断交付与产品验收分别判定。必需节点与收集、执行结果须逐名一致，失败、缺失、skip、xfail 或数量差异均阻断对应验收。无原件且无批准替代方案不得放行。记录各轮原始结果并核验 manifest 摘要。
