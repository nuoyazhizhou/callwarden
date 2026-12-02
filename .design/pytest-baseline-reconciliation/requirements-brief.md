# REQ-PYTEST-BASELINE · requirements-brief.md（R0）

- feature：pytest-baseline-reconciliation ｜ R 阶段：R0 ｜ 生成时间：2026-12-01 16:45 +0800 ｜ 依据 HEAD：3788feb（规划基线）
- 来源：主理人派工（dispatch：planner-baseline 建单，只建单不派实施）

## 背景与问题

单 A（T-1796102750284-57abfb81，REQ-GATE-OBS-2A）实施按其 AC-3 跑全量 pytest，暴露 **83 项 FAILED/ERROR（28 文件）**。reviewer/tester 双侧独立核实：与本次改动无关（纯测试 diff、生产代码零改动、目标文件失败行零命中、全量失败文件单跑可转绿）。根因：**daemon 策略演进后历史用例未同步**——最典型两策略：

1. `task.report` 强制 evidence（`E_REPORT_EVIDENCE_REQUIRED`，权威 enforcement：`rust_ext/src/daemon/task_collab_lifecycle.rs:496`）
2. workspace root 强校验（`E_WORKSPACE_ROOT_REQUIRED`，权威 enforcement：`cli/main.py:3760-3762`）

后果：全量回归恒红，83 项噪声淹没真信号，任何后续改动都无法用「全量绿」判别回归。reviewer/tester/adjudicator 三方一致建议立单对账。

## 需求要点

- **目标**：83 项失败逐类对账，恢复 `py -3 -m pytest tests/` 全量绿口径，或对每项给出显式处置：**修复 / 标记豁免并写理由 / 确认废弃删除**。
- **方法**：按错误码聚类（A=`E_REPORT_EVIDENCE_REQUIRED` / B=`E_WORKSPACE_ROOT_REQUIRED` / C=隔离 codegraph 库 / D=autostart 权限 / E=HTTP daemon spawn / F=杂项断言），逐类修用例适配新策略或修测试脚手架；**禁止改生产代码来迁就旧用例**（除非核实策略本身错——那要另立单）。
- **约束**：不掩盖真回归——每项处置必须有「为什么现在这样是对的」一句话理由；豁免项须可检索（统一 marker + 清单文件）。
- **实施基线**：HEAD 3788feb（当前 master）。工作树有历史遗留 M 文件 `server_authority_residue_audit.json` 与并行任务改动（单 B `T-1796102753284-fb28ec7c` 正在实施 `rust_ext/daemon` 与 `cli/main.py`，与 `tests/` 不相交）。**contract 声明：实施时 HEAD 可能已前移，以开工时点实际 HEAD 为准登记。**

## 失败全景（规划基线，取自 .design/cli-gate-direct-tests/evidence/pytest-full-run1.txt）

| 类 | 错误签名 | 项数（约） | 主要文件 |
|---|---|---|---|
| A | `E_REPORT_EVIDENCE_REQUIRED`（task.report 强制 evidence） | ~15-24 | test_lease_gate_empirical.py(18)、test_cli_task_lease_parity.py(11 中大部)、test_task_close_gate.py、test_integration_full_matrix.py、convergence/test_t5_llm_understandability.py |
| B | `E_WORKSPACE_ROOT_REQUIRED` / workspace 绑定（含 `invalid_params: cwd 未匹配已注册 workspace`、`E_WORKSPACE_PROJECT_MISMATCH` 断言漂移） | ~22-24 | test_task_create_parent_governance.py(11)、test_task_create_workspace_binding.py(7)、test_task_close_gate.py、test_task_split_steps.py、test_task_create_subtask_steps.py、test_mcp_i18n_messages.py、test_workspace_snapshot_binding.py |
| C | `RuntimeError: 隔离 codegraph 库不存在` | 6 | convergence/test_t1_seed_and_provider.py(3)、convergence/test_t2_mcp_full_invocation.py(3) |
| D | `PermissionError [WinError 5]` / `CREATE_BREAKAWAY_FROM_JOB` | 2 | test_daemon_autostart_windows.py |
| E | `E_HTTP_DAEMON_UNAVAILABLE`（spawn fail-closed） | 2-4 | test_p2h_enterprise_real_workspaces.py、test_http_governance_error_cutover.py、test_workspace_write_rpc_http.py |
| F | 杂项断言（source-of-truth parity、purity、drift、XX HTTPStatusError 等） | ~10-15 | test_rust_cli_diff.py、test_query_*_rpc.py(5)、test_coverage_manifest.py、test_legacy_write_jobs_baseline.py、acceptance/inventory/cli/test_cli_tree.py、convergence/test_m2_client_purity.py |

合计 83 项 / 28 文件（与 reviewer/tester 报告一致）。**精确逐项归档由实施 step#0 的 failure-ledger 完成**，上表为 contract 设计依据。

## 澄清记录

主理人派工已给全量上下文（背景/环境/需求要点/AC 建议/slug/REQ-ID），无阻塞歧义，未消耗澄清轮次。
