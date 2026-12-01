# failure-ledger.md — pytest 全量基线红对账清单（step#0 产物）

- **任务**：T-1796112148603-2a733bcc（REQ-PYTEST-BASELINE）
- **基线 A**：3788feb 时点全量（`.design/cli-gate-direct-tests/evidence/pytest-full-run1.txt`，77F+6E=83 项）
- **基线 B**：d775832 部署后全量（`.design/contract-revise-identity-gate/evidence/pytest-full-run-step5.txt`，80F/6E=86 项；+3 项经 reviewer RG2-01 证伪为负载离群，已排除）
- **开工实测**：dcc461b 时点分片实测（本目录 `shard-batch1..4b.txt`，2026-12-02 00:08-00:40，冻结 worktree cw_baseline_rip）
- **采集口径**：失败文件全量实测（28 文件按批次分片前台跑）+ 绿区抽样 4 文件 66 用例全绿 + test_cli_governance_gate 15/15、test_cli_contract_revise_preflight 7/7；权威全量 rc 判定留给 step#5 收尾（pytest-baseline-close.txt）。沙箱注意：schtasks.exe/wsl.exe 被环境黑名单拦截（批1/批3/复跑均触发，exit guard 污染 summary 行，FAILED/ERROR 行完整可信）。

## 漂移甄别（基线 83 → 实测 46，37 项已转绿）

| 文件 | 基线A | 实测 | Δ | 备注 |
|---|---|---|---|---|
| tests/test_lease_gate_empirical.py | 18 | 18 | 0 | 稳定红 |
| tests/test_task_create_parent_governance.py | 11 | 0 | **-11** | 已转绿（复跑确认），疑随第三方提交修复 |
| tests/test_cli_task_lease_parity.py | 11 | 11 | 0 | 稳定红 |
| tests/test_task_create_workspace_binding.py | 7 | 1 | **-6** | 仅剩 test_create_resolves_caller_project_root |
| tests/test_task_close_gate.py | 4 | 0 | **-4** | 已转绿 |
| tests/convergence/test_t2_mcp_full_invocation.py | 3 | 0 | -3 | 已转绿 |
| tests/convergence/test_t1_seed_and_provider.py | 3 | 0 | -3 | 已转绿 |
| tests/test_rust_cli_diff.py | 2 | 0 | -2 | 已转绿 |
| tests/test_query_symbol_rpc.py | 2 | 2 | 0 | 稳定红（workspace injection 2 项） |
| tests/test_p2h_enterprise_real_workspaces.py | 2 | 2 | 0 | 稳定红（fixture script exists 2 项） |
| tests/test_legacy_write_jobs_baseline.py | 2 | 2 | 0 | 稳定红（write tools route 2 项） |
| tests/convergence/test_m2_client_purity.py | 2 | 2 | 0 | 稳定红 |
| tests/acceptance/inventory/cli/test_cli_tree.py | 1 | 1 | 0 | 稳定红 |
| tests/test_task_next_action_e2e.py | 1 | 1 | 0 | 稳定红 |
| tests/test_query_tests_rpc.py | 1 | 1 | 0 | 稳定红 |
| tests/test_query_issues_rpc.py | 1 | 1 | 0 | 稳定红 |
| tests/test_query_grep_rpc.py | 1 | 1 | 0 | 稳定红 |
| tests/test_query_file_rpc.py | 1 | 1 | 0 | 稳定红 |
| tests/test_mcp_i18n_messages.py | 1 | 1 | 0 | 稳定红（server/mcp_server.py 中文 literals） |
| tests/test_daemon_autostart_windows.py | 1 | 1 | 0 | 稳定红（refresh script broker wiring） |
| tests/test_workspace_write_rpc_http.py | 1 | 0 | -1 | 已转绿 |
| tests/test_workspace_snapshot_binding.py | 1 | 0 | -1 | 已转绿 |
| tests/test_task_split_steps.py | 1 | 0 | -1 | 已转绿 |
| tests/test_task_create_subtask_steps.py | 1 | 0 | -1 | 已转绿 |
| tests/test_integration_full_matrix.py | 1 | 0 | -1 | 已转绿 |
| tests/test_http_governance_error_cutover.py | 1 | 0 | -1 | 已转绿 |
| tests/test_coverage_manifest.py | 1 | 0 | -1 | 已转绿 |
| tests/convergence/test_t5_llm_understandability.py | 1 | 0 | -1 | 已转绿 |
| **合计** | **83** | **46** | **-37** | |

## 待处置清单（实测 46 项，按类聚类初步归属）

- **A 类（E_REPORT_EVIDENCE_REQUIRED 证据门禁）**：lease_gate_empirical 18 / lease_parity 11 / parent 相关剩余——claim/report 面策略演进，逐项 input-only 适配（step#1 范畴）。
- **B 类（E_WORKSPACE_ROOT_REQUIRED / workspace binding）**：workspace_binding 1（test_create_resolves_caller_project_root）。
- **C 类（环境/隔离）**：query_*_rpc workspace injection 6 项（symbol/tests/issues/grep/file + mcp_i18n? 待逐项定性）、m2_client_purity 2、p2h fixture 2、legacy_write_jobs 2、cli_tree 1、autostart_windows 1、next_action_e2e 1。
- **逐项处置结论（修复/豁免/上报 + 一句话理由）由 step#1-4 按本表驱动落账**；本文件 step#0 只冻结清单与实测口径。

## 采集证据

- shard-batch1.txt（29F：lease_gate 18 + lease_parity 11）
- shard-batch2.txt（1F：workspace_binding 1；close_gate/t2/t1 转绿实证）
- shard-batch3.txt（10F）
- shard-batch4a.txt（5F）/ shard-batch4b.txt（1F）
- 绿区抽样：test_task_supersede / test_lease_rpc / test_task_close / test_workspace_identity = 66 passed；test_cli_governance_gate 15/15（worktree 验证跑）
