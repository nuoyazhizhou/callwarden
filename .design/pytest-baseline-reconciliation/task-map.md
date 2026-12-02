# REQ-PYTEST-BASELINE · task-map.md

- 生成时间：2026-12-01 16:50 +0800 ｜ 规划基线 HEAD：3788feb（实施以开工时点实际 HEAD 为准登记）｜ feature：pytest-baseline-reconciliation
- 追溯闭环（唯一权威，其他文件引用本表）：`REQ-PYTEST-BASELINE` ↔ 卡片（`contracts.md` 卡 C1）↔ `task_id` ↔ AC（`ac-map.md`）↔ 证据（`evidence/`、`end-to-end-evidence.md`）。

## 任务单

- **task_id**：`T-1796112148603-2a733bcc`（2026-12-01 16:49 建单，Status open，6 steps，workspace_id=1 / instance=4baea3ff12c2ea5c / binding tb-T-1796112148603-2a733bcc-4baea3ff12c2ea5c / capture wc-4baea3ff12c2ea5c-3445065060）
- **contract**：TC-T-1796112148603-2a733bcc r1 hash=`sha256:ba2f31c73b5dcfcdc9980965793c31458e099c89acfe19744906d22d8e617cd0`（identity_policy=legacy_identity_v1，profile=code_change）
- **建单回执**：assignment A-adaf3a45991d623e7f5d19c6；governance-projection 复读 workflow_status=queued / next_action=claim_current_step（首 step S-1796113193005-cd77658c audit）。

## REQ ↔ 卡片 ↔ AC ↔ step 映射

| REQ | 卡片 | AC | task_id (step) | 目标文件（step 白名单） | 动作 |
|---|---|---|---|---|---|
| REQ-PYTEST-BASELINE | C1 对账基建+基线采集 | AC-5（开工 HEAD）、AC-1（ledger 骨架） | T-1796112148603-2a733bcc step#0（S-1796113193005-cd77658c） | failure-ledger.md、exemptions.md、evidence/pytest-baseline-open.txt、tests/conftest.py | audit |
| REQ-PYTEST-BASELINE | C1 A 类：E_REPORT_EVIDENCE_REQUIRED | AC-1、AC-3 | 同上 step#1 | test_lease_gate_empirical.py、test_cli_task_lease_parity.py、test_task_close_gate.py、test_integration_full_matrix.py、test_task_next_action_e2e.py、convergence/test_t5_llm_understandability.py + ledger/exemptions | fix |
| REQ-PYTEST-BASELINE | C1 B 类：E_WORKSPACE_ROOT_REQUIRED | AC-1、AC-3 | 同上 step#2 | test_task_create_parent_governance.py、test_task_create_workspace_binding.py、test_task_close_gate.py、test_task_split_steps.py、test_task_create_subtask_steps.py、test_mcp_i18n_messages.py、test_workspace_snapshot_binding.py、test_lease_gate_empirical.py、test_cli_task_lease_parity.py + ledger/exemptions | fix |
| REQ-PYTEST-BASELINE | C1 C+D+E 类：隔离库/autostart/HTTP spawn | AC-1、AC-2、AC-3 | 同上 step#3 | convergence/test_t1_seed_and_provider.py、convergence/test_t2_mcp_full_invocation.py、test_daemon_autostart_windows.py、test_p2h_enterprise_real_workspaces.py、test_http_governance_error_cutover.py、test_workspace_write_rpc_http.py、test_rust_cli_diff.py + ledger/exemptions | fix |
| REQ-PYTEST-BASELINE | C1 F 类：杂项逐项对账 | AC-1、AC-2 | 同上 step#4 | test_rust_cli_diff.py、test_query_*_rpc.py(5)、test_coverage_manifest.py、test_legacy_write_jobs_baseline.py、acceptance/inventory/cli/test_cli_tree.py、convergence/test_m2_client_purity.py、test_daemon_autostart_windows.py + ledger/exemptions | fix |
| REQ-PYTEST-BASELINE | C1 全量回归验证+收尾对账 | AC-2、AC-3、AC-4、AC-5 | 同上 step#5 | end-to-end-evidence.md、exemptions.md、failure-ledger.md、evidence/pytest-baseline-close.txt | test |

完整白名单以 envelope `allowed_edit_scope`（34 文件）与各 step `target_file`（逗号分隔，daemon step 级校验）为准；本表为追溯视图。

## 批次与放行

- 单一批次（1 张执行单 6 个 step），**step#0 → #1 → #2 → #3 → #4 → #5 严格串行**：step#0 的 failure-ledger 是 #1-#4 的驱动输入（ledger 未出不得开修）；step#5 收尾依赖 #1-#4 全部完成。`blocked-by:` 为文本约定，主理人派工前须核对前序 step 实际状态与回执。
- 与单 B（T-1796102753284-fb28ec7c，改 rust_ext/daemon 与 cli/main.py）**并行但文件不相交**；step#2（B 类适配）放行前须核单 B 对 cli/main.py 的在途改动状态（gate-card open-01），发现交叉停手上报主理人。
- 放行判据：每 step 单跑转绿（涉及文件）+ ledger 回填；关闭判据 = AC-1..AC-5 全绿 + 全量 pytest rc=0 或仅剩显式豁免 + 证据归档。
- 文件所有权：写入仅限 envelope 白名单（tests/ 29 文件 + .design/pytest-baseline-reconciliation/ 5 文件）；**零生产代码改动**（pyproject.toml 等仓库配置亦不改，marker 走 tests/conftest.py）。
- 实施基线：规划基线 HEAD 3788feb；**实施时 HEAD 可能已前移，以开工时点实际 HEAD 为准登记**（step#0 登记、step#5 收尾对账，AC-5）；不得覆盖并行提交。
