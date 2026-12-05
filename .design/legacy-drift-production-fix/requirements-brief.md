# REQ-PYTEST-BASELINE · requirements-brief.md（legacy-drift-production-fix）

- feature：legacy-drift-production-fix ｜ R 阶段：R0 澄清 + R2 锚定（精简链，存量仓功能迭代）
- 生成时间：2026-12-02 13:05 +0800 ｜ 依据 HEAD：`f17c6286ed5138a21d47cc5689376d5e044a40b2`
- 链路：精简链四件套（requirements-brief / gate-card / contracts / task-map + ac-map / envelope），单执行单，**只建单不派实施**。

## 1. 需求来源与原话

复评官 V-77b47fd657b586932f18170f（对单 T-1796112148603-2a733bcc / REQ-PYTEST-BASELINE 的 warn 裁决）行动项：三项第三方并行会话遗留生产缺陷以「已解释红绑后续单」挂账，须**真实建单**收口，防 GAP 孤儿化。

## 2. 三项缺陷（第三方遗留，均已在源码核验）

| # | 缺陷 | 锚点（HEAD f17c628 实测） | 症状 |
|---|---|---|---|
| GAP #1 | cli 纯净度违例：第三方 72488f7（journal 命令）在 cli/journal.py:18 引入 `import sqlite3`，触发 scripts/check_client_purity.py 软门禁（cli/ 薄壳禁触 sqlite3，「只减不加」策略）；journal.db（~/.callwarden/run-journal.db）为非权威旁路可见性记录 | cli/journal.py:15-28（sqlite3 import + 模块 docstring 自认「非权威、不参与状态机判定」）；scripts/check_client_purity.py:99-107（sqlite3 违例检查）、:67-74（`s2_client_exec_names = {"_remote_codegraph"}` sanctioned 先例） | tests/convergence/test_m2_client_purity.py::test_check_client_purity_script_exit_zero 红 |
| GAP #2 | query_write_audit_events 部分实现：第三方 dcc461b（T-1795584884815-7777ebbc）只做 rust 侧，缺 python facade 与矩阵登记 | rust 侧已就位：rust_ext/src/daemon/route_matrix.rs（`query_write_audit_events` 已登记 module="tools_task" / ReadOnly）、snapshot_state.rs 分派、query_compat_handlers.rs::handle_query_write_audit_events；python 侧缺失：server/tools/tools_task.py 仅同族 audit_verify_chain（:486-512，`_route(...,'READ_ONLY')` 模板），无 query_write_audit_events；scripts/gen_route_matrix.py TOOL_MODULES(:40)/ROUTE_OVERRIDES(:188) 未登记，--emit-json 派生物 deliverables/software-company/tool_migration_matrix.json 未重生成 | verify_route_matrix mirror⊆M 门禁红；tests/test_route_matrix_generation.py 3 测红；tests/convergence/test_m1_route_matrix.py 1 测红 |
| GAP #3 | 生产 i18n 回潮：第三方 ae78373 在 server/mcp_server.py:127 引入硬编码中文 fallback（t() 的 error 实参「spawn 未就绪且无存活的权威 daemon」） | server/mcp_server.py:126-127（`_start_daemon_for_mcp_startup` 内，t("mcp.messages.daemon_http_autostart_failed", error=<硬编码中文>)）；i18n/zh_CN.json / en_US.json:2260 有 daemon_http_autostart_failed 模板；tests/test_mcp_i18n_messages.py:24/76/89 以 baseline_exempt 参数化豁免；.design/pytest-baseline-reconciliation/exemptions.md #7 | tests/test_mcp_i18n_messages.py::test_converted_module_has_no_runtime_chinese_literals[server/mcp_server.py] 门禁红（豁免挂账） |

## 3. 分叉判定

精简链（存量仓生产缺陷收口，无新功能面）：不做 mindmap/flowchart 可视化确认轮，四件套直接落 `.design/legacy-drift-production-fix/`。三项同一主题（第三方遗留生产面收口）→ **单执行单 4 step**（逐类处置 + 收口验证，沿 REQ-PYTEST-BASELINE 单 C 的 step 先例），防碎片化。

## 4. 设计取舍（planner 职责，GAP #1 修法）

- **方案 a（否决）**：check_client_purity.py 加 sanctioned 窗口声明（类比 `s2_client_exec_names`）。优点：改动最小。缺点：`_remote_codegraph` 先例是「客户端构建图谱」的必要执行窗口，而 journal.db 是非权威旁路记录——为旁路记录削弱门禁与立法本意直接冲突；且开了先例后每个新增 sqlite 用途都可援引，「只减不加」策略趋于失效（先例滑坡）。
- **方案 b（登记为后续演进，open）**：journal 改走 daemon RPC 写，journal.db 由 daemon 侧权威持有。符合 ADR-002 单轨权威，但需 daemon 新增写端点 + 多进程追加语义迁移（tests/test_cli_journal.py 8 进程×50 次并发用例），超出本单最小修复范围。
- **方案 b'（本单主选）**：把 sqlite3 持久层搬出 cli/（新模块落非 cli 目录，cli/journal.py 改薄壳转发），门禁立即恢复、「只减不加」不被破坏、权威审计链零接触。实施时须先实跑 scripts/check_client_purity.py 确认搬移目标不在其扫描违例面内（open-01）。

## 5. 约束

- 生产面最小改动；**权威审计链零改动**（db/db_audit_chain.py、rust_ext audit chain、query_compat_handlers.rs 只读引用）。
- rust_ext/** 本单零改动（GAP #2 rust 侧已就位）。
- 不动 tests/test_route_matrix_generation.py / tests/convergence/test_m1_route_matrix.py 的断言本体——修复应使其自然转绿；若需改动须停手上报主理人。
- 豁免撤销语义：exemptions.md #7 移除 + tests/test_mcp_i18n_messages.py 参数化豁免移除 + `-m baseline_exempt --collect-only -q` 与清单一致性保持。

## 6. 未决项

- open-01（阻塞 step#0 开修）：b' 搬移目标目录/模块名须实跑 check_client_purity.py 验证其不在扫描违例面（如 db/ 是否被扫描）。验证方式：`py -3 scripts/check_client_purity.py`。
- open-02（阻塞 step#0）：tests/test_cli_journal.py 的并发/隔离语义在搬移后是否需 import 路径适配（白名单已含该文件）。
- assumption-01：daemon 写端点方案（b）为后续演进方向，不阻塞本单，留 parking lot 由主理人裁。
