# REQ-PYTEST-BASELINE · contracts.md（legacy-drift-production-fix）

- feature：legacy-drift-production-fix ｜ R 阶段：R3 契约 ｜ 生成时间：2026-12-02 13:05 +0800 ｜ 依据 HEAD：`f17c6286ed5138a21d47cc5689376d5e044a40b2`

## 卡片 C1：第三方遗留生产面收口（3 缺陷逐类处置 + 收口验证）

### C1-S0 · GAP #1：cli/journal.py sqlite3 纯净度收口（方案 b'）

- **入参**：无运行时入参；重构对象 `cli/journal.py`（sqlite3 持久层：`_SCHEMA`、连接初始化、追加/查询实现）。
- **出参**：sqlite3 持久层迁至非 cli/ 目录新模块（模块名与位置由 executor 按 open-01 实跑结果定）；`cli/journal.py` 保留 CLI 命令面，薄壳转发；`scripts/check_client_purity.py` rc=0；journal CLI 行为零变化。
- **异常路径**：搬移后门禁仍红 → 停手上报主理人（异常矩阵 #1）；并发追加语义（8 进程×50 次）回归失败 → 恢复原实现上报，不得弱化并发用例。
- **校验归属**：executor 实跑 `py -3 scripts/check_client_purity.py`（rc=0）；`py -3 -m pytest tests/convergence/test_m2_client_purity.py tests/test_cli_journal.py`。
- **测试要点**：check_client_purity exit 0；journal 并发/隔离用例全绿；cli/journal.py 无 sqlite3 import（AST 层面由门禁覆盖）。
- **约束**：不参与任务状态机判定的非权威语义不变；不改门禁脚本。

### C1-S1 · GAP #2：query_write_audit_events python facade + 矩阵登记

- **入参**：facade 签名沿 rust 侧语义（rust_ext/src/daemon/query_compat_handlers.rs::handle_query_write_audit_events：workspace_id + recorded_at 时间范围 + limit，ReadOnly）；模板 `server/tools/tools_task.py::audit_verify_chain`（:486-512，`_route(..., 'READ_ONLY')`）。
- **出参**：`server/tools/tools_task.py` 新增 `@mcp.tool query_write_audit_events` + `_route` 转发（出参 dict，沿同族读面形状）；`scripts/gen_route_matrix.py` TOOL_MODULES/ROUTE_OVERRIDES 登记；`py -3 scripts/gen_route_matrix.py --emit-json` 重生成 `deliverables/software-company/tool_migration_matrix.json`。
- **异常路径**：重生成后 disk==build_matrix 不幂等 → 排查提取逻辑差异，不得手改 JSON；mirror⊆M 仍红 → 异常矩阵 #2；facade 路由触发写路径迹象 → 停手上报。
- **校验归属**：executor 实跑 `py -3 scripts/verify_route_matrix.py`（rc=0）；`py -3 -m pytest tests/test_route_matrix_generation.py tests/convergence/test_m1_route_matrix.py`。
- **测试要点**：3+1 测自然转绿；幂等判据（--emit-json 二次运行 diff 为空）；读面语义与 rust 侧 handler 参数一致。
- **约束**：rust_ext/** 零改动；权威审计链（db/db_audit_chain.py、audit chain rust 侧）只读引用零改动。

### C1-S2 · GAP #3：mcp_server.py i18n 回潮 t() 化 + 撤豁免

- **入参**：`server/mcp_server.py` `_start_daemon_for_mcp_startup` 内 t("mcp.messages.daemon_http_autostart_failed", error=<硬编码中文>) 的 error 实参。
- **出参**：新增 mcp.messages 命名空间 i18n key（key 名由 executor 按现有命名约定定，zh_CN/en_US 双 catalog 同步补齐）；error 实参改 t() 化引用；`tests/test_mcp_i18n_messages.py` 移除 server/mcp_server.py 参数化豁免；`.design/pytest-baseline-reconciliation/exemptions.md` 删 #7 行。
- **异常路径**：单侧 catalog 漏 key → 门禁红即暴露，补齐不得再豁免（异常矩阵 #3）；该 key 其他调用点复用冲突 → 新 key 独立命名，不改既有 key。
- **校验归属**：executor 实跑 `py -3 -m pytest tests/test_mcp_i18n_messages.py`；`py -3 -m pytest tests/ -m baseline_exempt --collect-only -q` 与 exemptions.md 集合一致。
- **测试要点**：test_converted_module_has_no_runtime_chinese_literals[server/mcp_server.py] 转绿；豁免清单与 collect-only 一致性保持。
- **约束**：双语言文案语义等价（中文沿用原文案语义，英文对应翻译）。

### C1-S3 · 收口验证（gate 套件 + 证据归档）

- **入参**：S0-S2 产出。
- **出参**：`.design/legacy-drift-production-fix/evidence/closure-evidence.md`（含开工/收尾双 HEAD、各 gate rc、测试 nodeid 全绿清单、豁免一致性输出）。
- **异常路径**：存在与本单无关的第三方红 → 登记（异常矩阵 #8）不处置；本单相关红 → 回退对应 step 修复。
- **校验归属**：`py -3 scripts/check_client_purity.py` rc=0；`py -3 scripts/verify_route_matrix.py` rc=0；`py -3 -m pytest tests/test_route_matrix_generation.py tests/convergence/test_m1_route_matrix.py tests/convergence/test_m2_client_purity.py tests/test_mcp_i18n_messages.py tests/test_cli_journal.py` 全绿；`-m baseline_exempt --collect-only -q` 与 exemptions.md 一致。
- **测试要点**：git diff 触面与 envelope allowed_edit_scope 一致；权威审计链文件零改动。

## envelope

见 `contract-r1-envelope.json`（TC-T-1796187953825-70595ac9，revision=1，profile=code_change，identity_policy=legacy_identity_v1）。人工 AC 方法与判据见 `ac-map.md`；追溯唯一权威见 `task-map.md`。
