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

## CT-05 · 2026-12-27 · REQ-02 B5e

AC-B5e 的执行顺序如下。

1. 规范仓和 B5b 独立来源均只读。树外创建无共享对象依赖的独立克隆，用 tokenslim run git 从各本地来源精确取件并核父提交、路径、模式和 blob。切到基线上的新具名分支，依次原样 cherry-pick 四项，追溯原 SHA 和任务 ID。核 HEAD、树、锁文件、干净状态及组合差异。留存可独立访问的候选，禁止共享合入。冲突或漂移停止，禁止手解。
2. 使用独立空 CARGO_TARGET_DIR，记录工具链、依赖锁及隔离环境。以 tokenslim run cargo test --locked --manifest-path rust_ext/Cargo.toml 为命令前缀，分别对 --lib、--bins、--tests、--doc 收集并运行。使用 -- --list，按实际目标去除 --tests 重复覆盖。用 --bin 或 --test 按目标执行。长列表用完整名称 --exact 分批，按 Windows 命令长度缩小批次，单批最多 300。记录 cargo 原始输出，按 test-cw/scripts/cargo_test_evidence.py 适用范围生成 JUnit 并以原始结果复核。不得把列表、零命中或重复运行计作新增通过。
3. 按目标名和测试全名对账。旧 B5 lib 2937 项（2931 通过、5 失败、1 忽略）仅为比较基准。四项须命中 test_task_handoff_stepless_adjudicator_arms_and_step_guard、test_task_create_strict_field_registration_is_thin_and_frozen、graph_backed_creates_cas_and_graph_tables、compare_uses_governance_baseline_and_tolerance。另核 test_coverage_matches_matrix、test_meta_tools_matches_matrix 和 probe_source_tree_finds_git_repo。核新增分支、改名、删项与 B5a 至 B5d 原正负例。空目标须有清单与定义依据。
4. 逐目标收集 ignored。r2_full_build_probe 按完整路径 --lib -- <完整名> --ignored --exact 单跑，先核 R2_PROBE_ROOT 为本轮授权测试树，R2_PROBE_DB 在新建私有非链接临时目录且不存在，R2_PROBE_PHASE=full。该函数会删除传入库，禁止传任何已有路径。未知或依赖共享环境的忽略项先隔离核范围，无法证明则阻断相应验收。
5. 负例仅用树外结果副本，核同数异名、空集、重复、漏项、失败、必测跳过。原始结果与 required 集逐名一致、退出码均为 0、必测无失败或未执行且可复现才准交审。失败保留原始现场与精确归属，禁止改断言或用补跑替换失败。证据清单按 contracts.md 执行，含相同 SHA 的独立验收回执。

## CT-06 · REQ-01 · A8 · 2026-12-27

先收集 tests/test_category_source.py 的全部 nodeid，再按 contracts.md CT-06 逐条运行。区分基线预期差异和候选结果。分别核生成区、文档摘要与交接说明；同版 --check、路由、分类测试和独立反例检查全部通过才能提交。核 A4 的 258 个唯一名称与工具类别、映射表及路由集合，按结构核对，历史日期原样保留。保存 JUnit、输入与输出哈希、实跑集合、首败及树外副本负例，交接清单见 AC-A8。

## CT-07 · 2026-12-28 · 合入后回归与独立命名审计开发

**AC-A8R**　先核 post-merge-inputs.json 的 commit、tree、双亲、五个文件和台账并集，按 Git blob 验版本；工作树 SHA 受行尾影响，差异须解释。保留 CRLF，git -c core.whitespace=cr-at-eol diff --check 通过 tokenslim run 执行并记录默认检查的差异。独立具名树及 CW_A3_RUN_ROOT 均不得在规范工作区、共享构建区、生产 HOME 或旧证据目录。禁止裸跑使用默认旧路径。隔离 HOME、CALLWARDEN_HOME、端点、证书、缓存及 DB。只读来源 C:/git_work/cw-a4-iso/callwarden/rust_ext/target/release/cw-daemon.exe，经核 56653312 字节、SHA256 2ee78746d809fc6c82991874d15005fc65b3627624bc1fb2e1570ed23341d57f，复制到本轮树 rust_ext/target/release 后重核。来源缺失可核同摘要 A1 产物，禁止切换共享 daemon。两套 pytest 先 --collect-only，按完整节点保存，不接受仅显示计数的输出。按合同分别运行并解析 JUnit，24+17 全部通过且注册、类别、文档逐项相符。独立比较生成区内容，严禁在原版执行 emit。原验收与本轮证据分开。

**AC-B4a**　先在基线独立树复现缺件和裸数字伪阳性。候选仅改命名测试文件，原九个其他节点不得减少或弱化。新审计验证 mcp-tools/v1、TP-08M、合法 tools 条目、无重复、非空 inputSchema、tool_count 及矩阵 total_tools，按实际源枚举核三方名称。使用临时副本或内存参数化负例，单独证明结构完整但同数换名也失败，失败须点明来源与差异。缺失或无效的当前清单必须失败，禁止依赖本地 .mcp_audit.md 的存在或把当前计数冒充旧事实。记录替代前后 nodeid，收集全量、JUnit 逐项一致，无跳过、漏跑或预期失败。基线与候选分轮，Tester 不写测试。审查通过后仍须按同版正式裁决。

## CT-08 · 2026-12-28 · 步骤绑定回归和复测集预检

**AC-B5a-T**　在规范仓核 aaaa673e 单父 020d8a49，分别建树外具名分支。新增测试仅在已修复候选提交，修复前对照仅用同一测试改动的临时副本。不得修改生产逻辑。先复核 B5a F1 及 evidence/B5a/20261226-r1/scripts 下 40_daemon_roundtrip.py、42_zerodrift_probe.py 的证据语义，不运行历史写入驱动。逐个拒绝场景使用隔离夹具核 before/after，明确 error code、无事件追加及无状态漂移。正例含重放，按完整名称收集与执行并留 JUnit，缺测、非预期失败或忽略均阻断。正反对照版本和目标目录分开，不靠其他四修复才能通过。

**AC-B6-P**　以 C:/Users/wanpi/.codex/visualizations/2026/12/26/01a2b01f-d32c-7843-883b-e8cfc17898ba/select.txt、current.xml 与本文件起始集核对 21 个文件、345 条记录，旧 JUnit 不能反推的参数单列。以相同 Python/pytest 版本对照原版 69bddb3d 与候选 4f1f8616 命名测试清单。按本文件起始集显式展开 21 路径，另列 frozen、TP-08M、变更触发集及 F401。各批次隔离 HOME、registry、DB 和端点，禁止共享运行时和裸跑 TP-08M。只重收集不跑完整套件，不打开任何动态脚本写权限。

F401 任务 T-1798224762221-d28a77dc 的步骤记载 11 文件、101+4，旧 B6 合同记 110，必须按版本、路径、实际 nodeid 和原始来源核对，不按数字补造。记录来源不可得、交集、去重、历史 skip 对应的环境准备和替代路径。required.json 至少含文件、nodeid、版本、归属、必测理由、单批命令及前置。delta.json 列增删、迁移、重复和不可判定项。可复现的缺口清单可作为诊断交付，不能宣称正式 B6 已通过。
