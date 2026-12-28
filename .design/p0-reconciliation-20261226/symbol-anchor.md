# 符号及独立预检

基准见 requirements-brief.md。get_file_symbols 读到 generate:151、meta_tools_value:399、build_mcp_overview:105、_register_tools:53、test_concurrent_spawn_two_real_processes_only_one_popen:134、_probe_loop。图谱未完整包含新增测试及部分嵌套符号，以下以主线源码补查，锚定降级。不以符号缺席断言代码缺失。

|位置|判定|证据|
|---|---|---|
|tests/acceptance/inventory/mcp/extract_mcp_tools.py 与 test_mcp_tools.py|扩展|TP-06 缺省候选本机不存在，旧固定哈希与上轮清单 null 不一致。必须校验真实二进制，不能复制该字段充作证明。|
|scripts/gen_route_matrix.py::emit_rust_entries 与 rust_ext/src/daemon/route_matrix.rs|复用生成器，修改手写测试前确认所有权|--check 通过，89–348 为生成区，419 后测试区两条 248。头部有禁手改声明，执行前核授权，若禁止改测试区则改由生成器维护，另作变更单。|
|cli/categories.py 与 tests/test_architecture_doc.py:617|复用分类，扩展测试|workspace_database 7 和 identity 2 对应表中 6 和 1。|
|scripts/gen_category_overview.py::build_mcp_overview|复用|--check 失败，概览和映射两块均漂移。|
|docs/testing/planning/inventory/validate.py::EXPECTED|需版本化|原候选 MCP 245、CLI 84，对比现行 258、87，相关后端、操作类和跳过统计也需独立核定。|
|docs/testing/manifests/frozen/merge_inventory.py::reconcile|复用|冻结 245 MCP 和 270 CLI，线下 schema 257。validate_frozen.py --verify-freeze 确认 mcp_tools_sha256 漂移。不能将旧候选与新 wire 混合。|
|docs/testing/gen_test_cases.py::generate|复用|输入包括 tests 和 rust_ext/src，因此所有源变更在最后派生前确定。validate_skip.py --self-check 为 26 通过、1 失败，定位 test_mcp_tools_naming.py:274。|
|tests/test_http_compat_read_cutover.py:59、tests/test_d2_concurrent_read_during_long_write.py:139,142,148|扩展|tool_capture 缺 meta，D2 用错 _PROBE_LABELS。|
|tests/test_d3_real_process_spawn_guard.py:53,122|先复用|固定工作树 release 路径，独立 target 必须通过受控复制与 SHA 校验供测试使用。|
|rust_ext/src/daemon/snapshot_state.rs:4838,4865,4903|原 DA 范围|admin.assignment_create 经 open_codegraph_db_write，admin_handlers.rs:736 在该连接验绑定。候选 2e7326c4 另有分流。读面存在 binding 不证明写路径正确。|

静态候选相对当前矩阵缺失 13 项，无反向多余名。graph_model_project_create、graph_model_project_list、graph_model_repo_identify、graph_model_repo_list、graph_model_snapshot_build、graph_model_snapshot_refresh_overlay、graph_model_workspace_list、graph_model_workspace_register、graph_model_workspace_resolve、task_gate_approve、task_gate_reject、task_handoff、task_retry_from。真实 wire 本轮尚未重采。

HO 分支记录历史 runtime 6389EC4E…，本轮进程 PID 18372 指向 runtime/current/cw-daemon.exe，路径文件 SHA256 为 1BF9469074A6475930DBF0603D63F891CB629D3AC62659F1CF229A0139BFD3B3。磁盘文件摘要不能替代内存版本与发布回执。禁止推断当前仍缺表或已部署某提交。

规则 47 核对。route_matrix.rs 473 行，测试文件 272/358/278/877/359 行，gen_test_cases.py 308 行。DA 涉及 12813 行的 snapshot_state.rs，本计划不新增该文件写范围。实际重入前须查已有独立拆分债，缺则登记按 admin 路由与快照领域拆分，禁止同文件并行。

## CT-01 实测锚点

get_status 的图谱来源 legacy。get_file_symbols 返回结果与代码对照如下。B5 的 Cargo.toml 无函数，降级直接读 [lib] name=callwarden_core。A7 图谱缺少后增 helper，file_grep 及源码补核 _assert_doc_mcp_tool_count_consistent，仅作参考。

- A2 · tests/acceptance/inventory/mcp/extract_mcp_tools.extract · aa217cd60e42e0e8 · extend
- B1 · tests/test_http_compat_read_cutover._register_tools · c09ed190743f63a5 · extend
- B2 · tests/test_d3_real_process_spawn_guard.test_concurrent_spawn_two_real_processes_only_one_popen · 1ba24c1174c6c276 · reuse
- B3 · tests/test_d2_concurrent_read_during_long_write._assert_unblocked · 387332587af4f5d0 · extend
- A7 · tests/test_architecture_doc.test_doc_mcp_tool_count_consistent · 2fb94180d0a36865 · extend + new CLI assertions

## CT-02 源码锚点

图来源 legacy，semantic_search 未命中，按 file_grep 与源码逐一确认。

|节点|文件|符号|基线行数|处置|
|---|---|---|---|---|
|B5a|rust_ext/src/daemon/task_collab_lifecycle.rs|handle_task_handoff|2512|extend|
|A3|tests/acceptance/inventory/mcp/test_mcp_tools.py|test_startup_isolation_pins_daemon_binary|139|extend|
|B5b|rust_ext/src/daemon/dispatch.rs|test_task_create_strict_field_registration_is_thin_and_frozen|6080|extend|
|B5c|rust_ext/src/daemon/cas.rs|graph_backed_creates_cas_and_graph_tables|2693|extend|
|B5d|rust_ext/src/daemon/handlers/graph_model_migration.rs|compare_uses_governance_baseline_and_tolerance|720|extend|
|D1|rust_ext/src/daemon/dispatch.rs|dispatch|6080|reuse 只读|

## CT-03 A4

代码基线 2e5df9477aaca6dd3630e05d64acb2252539b55e。复用 extract_mcp_tools.extract 和 test_mcp_tools.a3_run，file_grep 命中规范仓旧版 extract，图来源 legacy，语义查找与 JSON 符号未命中。以候选源码和正式 JSON 解析补核。tools 当前 257 个唯一名称，相对独立矩阵 258 项仅缺 task_handoff。旧文件 SHA256 bfdee0f9b1c4cbe962fc5a74f219e5fe444a4e7bddfad81f7f2c69184a5d4215。

## CT-04 · 2026-12-27 · 并行只读取证

- A9 从 docs/testing/planning/inventory/CONTRACT.md 的 TP-01 到同目录 validate.py 的 self_check，跟踪 source_baseline.json 和 candidate_entries.json 的输入与消费者。
- B4 从 tests/test_mcp_tools_naming.py 的 test_mcp_audit_report_exists 核根 .mcp_audit.md 与 .gitignore 规则，分别判定存在性、历史来源与测试结果。

## CT-05 · 2026-12-27 · REQ-02 B5e

|来源|任务|文件|符号|提交|
|---|---|---|---|---|
|B5a|T-1798334273140-ce92b12e|rust_ext/src/daemon/task_collab_lifecycle.rs|handle_task_handoff|aaaa673e33e80383813d67f85badda0cc9864914|
|B5b|T-1798334273161-c2ec0ba7|rust_ext/src/daemon/dispatch.rs|test_task_create_strict_field_registration_is_thin_and_frozen|2966ca22000ba13c562c5af8bd82dd765e95f0f1|
|B5c|T-1798334273166-a07ae03f|rust_ext/src/daemon/cas.rs|graph_backed_creates_cas_and_graph_tables|0456c723a3adfd20aa083b0ddba1c5edbc9da6a6|
|B5d|T-1798334273167-a7d27783|rust_ext/src/daemon/handlers/graph_model_migration.rs|compare_uses_governance_baseline_and_tolerance|88011fb4a799313ebc70483ef89d3a6b9b9ab899|

入口 rust_ext/Cargo.toml 的 lib 与同包默认目标。环境检查位于 identity/git_probe.rs 的 probe_source_tree_finds_git_repo 及 daemon/fs_handlers.rs 的 r2_full_build_probe。

## CT-06 · REQ-01 · A8 · 2026-12-27

docs/mcp_tools.md 的 MCP 工具参考。server/tools/_categories.py 的 TOOL_CATEGORIES、TOOL_CLI_MAPPING 经 scripts/gen_category_overview.py 的 build_mcp_overview、build_mapping_doc 和 build_cli_only_doc 写入三段。main 首个 emit 分支即返回。task_handoff 注册参数、路由及语义以 A4 的 tools 和同版实现为准。

## CT-07 · 2026-12-28 · 合入后回归与独立命名审计开发

- A8R 复用 tests/acceptance/inventory/mcp/test_mcp_tools.py 的 a3_run、extract_mcp_tools.py、tests/test_category_source.py、scripts/gen_category_overview.py 和 scripts/verify_route_matrix.py。合并点固定，禁止更新正式清单。
- B4a 定位 tests/test_mcp_tools_naming.py 的 test_mcp_audit_report_exists、_parse_mcp_server、_extract_mcp_tools。以独立 AST 注册集合、TP-08M 的 tools[].name 和 deliverables/software-company/tool_migration_matrix.json 的 tools[].name 双向比对。合并点 AST 与正式 JSON 各 258 个，差集为空。

## CT-08 · 2026-12-28 · 步骤绑定回归和复测集预检

- B5a-T 新增 rust_ext/src/daemon/task_collab_tests.rs 内联 handoff_step_guard。原入口 39 行，保持文件不超过 800 行。复用 support 的 temp_db、register_agent_with_identity、lease_identity。只读参照 task_collab_tests_governance.rs 的 test_task_handoff_stepless_adjudicator_arms_and_step_guard 和 task_collab_lifecycle.rs 的 handle_task_handoff，禁止向 3939 行治理测试文件追加。
- B6-P 入口 tests/test_http_compat_read_cutover.py 的 TestToolsRouteViaThinShell，连同起始 21 文件、tests/test_mcp_tools_naming.py 的新审计节点及 F401 历史来源核对选择集合。
