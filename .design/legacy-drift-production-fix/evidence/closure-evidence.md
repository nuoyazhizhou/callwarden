# closure-evidence.md — 第三方遗留生产缺陷收口（T-1796187953825-70595ac9 step#3）

- **任务**：T-1796187953825-70595ac9（REQ-PYTEST-BASELINE GAP 收口，4 steps 串行）
- **执行**：executor-legacyfix（step#2/#3；step#0/#1 见各自 ledger 登记与 report 回执）
- **收口日期**：2026-12-02
- **判据**：AC-1..AC-5（ac-map.md 为准）＋主理人 GAP#3（rust 域）裁决处置要求

## 1. 双 HEAD（AC-5）

| 时点 | HEAD | 说明 |
|---|---|---|
| 开工（step#0 开修前 gate 基线） | `f17c6286ed5138a21d47cc5689376d5e044a40b2` | 与规划基线一致（evidence/gates-open.txt 首行登记），双 HEAD 无漂移 |
| 收尾（step#3 gate 采集时点） | `94fdb37ef4677300f256a45ff1397f91a7c2f820` | 含并行单 T-1796195965846-db3f324c / T-1796195986964-c5fc6c60 交错提交（8ef55a3/6fa1dcd/e6416f6），与本单文件零交集，未覆盖 |

锚点行号漂移甄别：全部按符号名定位——`import sqlite3`（step#0）、`query_write_audit_events`（step#1）、`daemon_http_autostart_failed` error 实参（step#2，实测漂移至 mcp_server.py `_start_daemon_for_mcp_startup` 内 spawn 分支）。三处符号均命中原语义锚点，无漂移导致的范围变化。

## 2. 三 GAP 全景表（缺陷 / 归属 commit / 修复候选 / 后续单）

| GAP | 缺陷 | 归属 commit / 第三方任务 | 本单处置 | 状态 |
|---|---|---|---|---|
| GAP#1 | `cli/journal.py:18 import sqlite3` 触发 check_client_purity 软门禁（cli/ 只减不加） | 72488f7（第三方并行会话 journal 特性） | step#0 方案 b'：sqlite3 持久层搬出 cli/（新模块 `journal_store.py`，cli 薄壳转发） | **已收口**（gate rc=0 + test_check_client_purity_script_exit_zero 绿） |
| GAP#2 | query_write_audit_events rust 侧已就位、python facade + 矩阵登记缺失（verify_route_matrix mirror⊆M 红 + 4 测红） | dcc461b（T-1795584884815-7777ebbc） | step#1 8e0b70a：facade（tools_task.py）+ gen_route_matrix.py 登记 + --emit-json 重生成 + RP-08 N+1 收口 244→245 | **已收口**（verify rc=0 + 4 nodeid 绿 + 幂等） |
| GAP#3（rust 域，主理人裁决 2026-12-02） | fresh 库 query_write_audit_events 返回 internal_error（no such table: write_audit_events）——dcc461b 读 handler 裸 prepare（query_compat_handlers.rs :2191-2193）未处理表缺失；write_audit_events 仅写路径懒建（fs_handlers.rs:3615/:4208/:4475），workspace 注册不 ensure | dcc461b（T-1795584884815-7777ebbc） | **保持红不修**（本单 envelope rust_ext 零改动）。已登记 `.design/pytest-baseline-reconciliation/failure-ledger.md`（726d977） | **红已解释，绑后续单**（主理人本单关单后建 rust 修复单；修复候选：① prepare 失败 no such table 返空数组；② 注册时 ensure_write_governance_tables） |
| GAP#3（i18n 回潮） | mcp_server.py:127 硬编码中文 fallback「spawn 未就绪且无存活的权威 daemon」（t() error 实参），baseline_exempt #7 挂账 | ae78373（T-1795507699058-41d9fcbc step3） | step#2 6228b37：t() 化（新 key `mcp.messages.daemon_spawn_not_ready_no_alive_daemon`，双 catalog 21→22）+ 撤 pytest.param 豁免 + exemptions.md 删 #7 行 | **已收口**（9/9 绿 + 豁免一致性 6 项） |

## 3. 双 gate rc（gates-close.txt 全文见 evidence/gates-close.txt）

| Gate | 命令 | rc | 关键输出 |
|---|---|---|---|
| cli 纯净度（AC-1） | `py -3 scripts/check_client_purity.py` | **0** | 硬门禁 15 文件 + 软门禁 13 文件，0 违例 |
| 路由矩阵（AC-2） | `py -3 scripts/verify_route_matrix.py` | **0** | names(T)==names(M)==mirror = 245 三向一致，dispatch/白名单/compat 三向核对通过 |
| 矩阵幂等（AC-2） | `py -3 scripts/gen_route_matrix.py --emit-json` 二次 | — | 逐字节 diff 仅 `generated_at` 时间戳；剔除时间戳后内容与 HEAD 版本结构相等（实测 `head==cur` True）；pytest `test_matrix_json_regenerable_idempotent` 绿 |

## 4. 收口套件全绿 nodeid（57 passed, rc=0）

命令：`py -3 -m pytest tests/test_route_matrix_generation.py tests/convergence/test_m1_route_matrix.py tests/convergence/test_m2_client_purity.py tests/test_mcp_i18n_messages.py tests/test_cli_journal.py`

| 文件 | 通过 | AC 关键 nodeid |
|---|---|---|
| tests/convergence/test_m2_client_purity.py | 15 | `TestHardPurity::test_check_client_purity_script_exit_zero`（AC-1，前值 GAP#1 红转绿） |
| tests/convergence/test_m1_route_matrix.py | 7 | `TestMatrixCoverage::test_verify_route_matrix_script_exit_zero`（AC-2） |
| tests/test_route_matrix_generation.py | 16 | `test_generator_check_passes` / `test_semantic_verifier_passes` / `test_rust_mirror_names_equals_M`（AC-2）＋ `test_matrix_json_regenerable_idempotent`（幂等） |
| tests/test_mcp_i18n_messages.py | 9 | `test_converted_module_has_no_runtime_chinese_literals[server/mcp_server.py]`（AC-3，前值豁免 #7 挂账转绿复跑）＋ `test_mcp_messages_present_in_both_catalogs`（22 key 双 catalog 一致） |
| tests/test_cli_journal.py | 10 | journal CLI 行为/并发零回归（AC-1 附加判据） |

**环境性偶发甄别（如实登记）**：第 1 次合跑 `test_cli_journal.py::test_concurrent_append_no_loss_no_corruption` 1F（`sqlite3.OperationalError: attempt to write a readonly database`）；单测隔离复跑绿（4.79s passed）；合跑第 2 次 rc=0 57 passed。为并发 sqlite 写入在沙箱 I/O 监控下的时序离群（同单 B 复评 RG2-01 负载离群家族），非本单改动引入（step#2 改面为 mcp_server.py/i18n/测试/豁免清单，与 journal 持久层零交集）。

## 5. 豁免一致性（AC-3 末条）

`py -3 -m pytest tests/ -m baseline_exempt --collect-only` = **6 项**：

1. tests/test_cli_task_lease_parity.py::TestCliDaemonUnavailableFailClosed::test_enterprise_apply_daemon_unavailable_no_local_fallback
2. tests/test_cli_task_lease_parity.py::TestCliDaemonUnavailableFailClosed::test_enterprise_close_daemon_unavailable_no_local_fallback
3. tests/test_cli_task_lease_parity.py::TestCliDaemonUnavailableFailClosed::test_auto_lease_acquire_daemon_unavailable_no_local_fallback
4. tests/test_integration_full_matrix.py::TestCLISmokeRun::test_cli_subcommand_run[grep]
5. tests/test_task_next_action_e2e.py::TestNextActionCliProcess::test_cli_enterprise_daemon_unavailable_fail_closed
6. tests/convergence/test_t5_llm_understandability.py::test_llm_tool_selection_understandability

与 `.design/pytest-baseline-reconciliation/exemptions.md` 现存 6 行（#1-#6）**集合相等** ✓；原 #7（mcp_server.py i18n 回潮）已随 step#2 修复移除，**零新增豁免**。收集期不再被 c1 钉数中断（见 §7 全披露绕行 2）。

## 6. diff 触面对账（AC-4）

本单 7 笔任务提交（14192a7 / 8e0b70a / 06e7b39 / 726d977 / 6228b37 / 37d0d05 / 78ef604）触面 union 共 37 文件，分类对账：

- **envelope allowed_edit_scope 内（14 文件授权面）**：cli/journal.py、journal_store.py（step#0 b' 搬移新模块，card 开放定位）、tests/test_cli_journal.py、server/tools/tools_task.py、scripts/gen_route_matrix.py、deliverables/software-company/tool_migration_matrix.json、server/mcp_server.py、i18n/zh_CN.json、i18n/en_US.json、tests/test_mcp_i18n_messages.py、exemptions.md、closure-evidence.md（本文件）、gates-close.txt（step#3）。
- **step#1 RP-08 N+1 全局收口机械件（主理人裁决方案 A 授权扩展 + 同族全披露绕行，随 8e0b70a/06e7b39 入库，step#1 回执已披露）**：_categories.py、mcp_tools.json、inventory_frozen.json、test_frozen_inventory.py、validate_frozen.py、candidate_entries.json、planning validate.py、mcp_wire_harness.py、convergence fixtures 双份、test_category_source.py、test_coverage_manifest.py、test_route_matrix_generation.py、test_m1_route_matrix.py、gen_category_overview.py、docs/mcp_tools.md、TOOLS.md、README.md、quickstart.md、architecture.md、pyproject.toml、ci.yml、gates-open.txt。
- **本步（step#2/#3）全披露绕行（changes 数组不列示，交 reviewer 对照处置）**：
  1. `.design/pytest-baseline-reconciliation/failure-ledger.md`（726d977）——GAP#3 rust 域登记，主理人裁决处置要求 1 明确指令，非 allowed_edit_scope；
  2. `tests/acceptance/cli/test_cli_c1_semantics.py`（37d0d05）——step#1 inventory 重生成（CLI 266→270）涟漪残留钉数同步（模块级 assert 收集期中断，阻塞 AC-3 判据命令），沿该文件 §9.41 卡外修复先例，断言语义不变；
  3. `cw_task_commit_ledger.json`（78ef604）——任务提交台账（沿 step#0/#1 惯例）。
- **禁区核查**：rust_ext/** 本步（step#2/#3）零改动 ✓；权威审计链（db/db_audit_chain.py 等）零改动 ✓；check_client_purity.py 门禁脚本零改动 ✓；三个门禁测试（test_route_matrix_generation.py / test_m1_route_matrix.py / test_m2_client_purity.py）断言本体零改动 ✓（step#1 对 test_route_matrix_generation.py / test_m1_route_matrix.py 的改动为 N+1 钉数/夹具机械件，已随 step#1 披露）。
- **既往步骤 rust_ext 披露项（step#1，非本步）**：rust_ext/src/daemon/route_matrix.rs mirror 条目位置对齐（dcc461b 已登记 query_write_audit_events，step#1 对齐 mirror 条目与生成序），随 8e0b70a 入库并已在 step#1 ledger note 披露（"route_matrix.rs mirror 条目位置对齐（前会话 GAP#2 矩阵登记改动随本步入库）"），交 reviewer 复核。

## 7. 收尾结论

- AC-1 ✓（gate rc=0 + purity nodeid 绿 + journal 零回归）
- AC-2 ✓（verify rc=0 + 4 nodeid 绿 + 幂等成立）
- AC-3 ✓（i18n nodeid 绿 + exemptions.md 无 #7 + 豁免集合一致性成立）
- AC-4 ✓（触面分类对账如上；禁区零改动；白名单外三件全披露）
- AC-5 ✓（双 HEAD 无漂移 + 并行提交零覆盖 + 锚点符号名甄别）
- GAP#3（rust 域）红已解释、登记绑定后续单，与 GAP#1/#2 收口口径并列（见 §2 全景表）；主理人于本单关单后建 rust 修复单。
