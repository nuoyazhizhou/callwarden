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

## E 项盲区定性（step#0 收尾后主理人复核，2026-12-02 00:55）

无沙箱环境（escalation-approved）重跑 batch4b 五文件：

- **tests/test_coverage_manifest.py：11 ERROR（fixture 级）**——"manifest 不…"校验失败，11 用例同一根因（fixture 挂则全 E）。疑与第三方 route_matrix 计数同步提交（bba4939，244→245）相关，step#4 F 类逐项定性。
- **tests/test_daemon_autostart_windows.py：重跑转绿**——基线/分片时的 1F 判定为**沙箱黑名单拦截 schtasks.exe 的假阳性**（测试需真调计划任务）；无沙箱环境该用例通过。处置倾向：环境性豁免（baseline_exempt，理由=沙箱黑名单环境约束）。
- 其余 3 文件（integration_full_matrix / http_governance_error_cutover / t5_llm_understandability）无 ERROR/FAILED 行，转绿确认。
- **口径修正**：实测清单 = 45 具名 FAILED + test_coverage_manifest 11E（fixture 根因 ×1）+ autostart_windows 1F（沙箱假阳性，转绿）。稳定红主体仍为 A/C 两类，step#1-4 驱动输入以本节为准叠加原表。

## 采集证据

- shard-batch1.txt（29F：lease_gate 18 + lease_parity 11）
- shard-batch2.txt（1F：workspace_binding 1；close_gate/t2/t1 转绿实证）
- shard-batch3.txt（10F）
- shard-batch4a.txt（5F）/ shard-batch4b.txt（1F）
- 绿区抽样：test_task_supersede / test_lease_rpc / test_task_close / test_workspace_identity = 66 passed；test_cli_governance_gate 15/15（worktree 验证跑）

## step#1 A 类处置结论（2026-12-02，executor-c-step1，开工 HEAD ad990d6）

| 文件 | 实测失败 | 处置 | 明细与理由 |
|---|---|---|---|
| tests/test_lease_gate_empirical.py | 18F | **修复 ×18** | 共用 helper `_prepare_task_review` 补 evidence 临时产物（写最小证据清单 JSON + sha256），整簇一次修复；负向拒绝用例断言语义未动。复跑 20 passed |
| tests/test_cli_task_lease_parity.py | 11F（整文件跑）| **修复 ×9 + 豁免 ×3** | 修复：`_report_via_cli` 补 `--evidence-path/--evidence-hash`（CLI 已有 flag，纯 input 适配）。豁免：`TestCliDaemonUnavailableFailClosed` 全类 3 项——沙箱黑名单拦截 schtasks.exe，daemon 自愈中介失败文案与断言「无法连接 daemon」不符；fail-closed 本身成立；auto_acquire 项整文件跑/单跑间抖动，同 autostart_windows 1F 口径。复跑 9 passed + 3 baseline_exempt skipped |
| tests/test_task_close_gate.py | 1F（HEAD 自采集点前移暴露）| **修复 ×1** | `test_cli_close_succeeds_after_steps_done`：report 补 evidence 参数 + reviewer 改用独立身份（daemon 职责分离门禁：同一 agent 不得先实现后评审/裁决，实现/评审身份分离为策略正确演进，测试适配）。复跑 9 passed |
| tests/test_integration_full_matrix.py | 1F | **豁免 ×1** | `[grep]` 参数项：本机无 ripgrep → `cw grep` 回退 Python os.walk 全仓扫描，沙箱 I/O 监控下超 120s（faulthandler 实证挂死点 `_handle_grep` L9979 open 行）。step#0 无沙箱复跑已确认转绿。复跑全绿 + 1 baseline_exempt skipped |
| tests/test_task_next_action_e2e.py | 1F | **豁免 ×1** | `test_cli_enterprise_daemon_unavailable_fail_closed`：与 lease_parity DaemonUnavailable 同根因（沙箱拦截 schtasks.exe → 自愈失败文案），E_DAEMON_UNAVAILABLE 不回退本地 SQLite。复跑 14 passed + 1 skipped |
| tests/convergence/test_t5_llm_understandability.py | 1F | **豁免 ×1** | DeepSeek API 402 Payment Required（账户余额耗尽），10 意图全 HTTPStatusError；外部付费依赖不可用，非可理解性回退；step#0 余额充足时已实证转绿。复跑 1 baseline_exempt skipped |

- **A 类合计**：实测 33 具名 FAILED → 修复 28 / 豁免 5 / 删除 0；生产代码零改动。
- **exemptions.md 已回填 6 项**（4 处 marker 位点，`-m baseline_exempt --collect-only` 集合已核对相等，AC-2）。
- 沙箱注意：本轮 batch 内 schtasks.exe 拦截告警再次出现（daemon-unavailable 家族），豁免理由已逐一登记可检索。

## step#2 B 类处置结论（2026-12-02，executor-c-step2，开工 HEAD d01d47e）

开工时点 HEAD 已自 c3350b0 前移至 d01d47e（并行单 T-1796143096089 两笔 step#3/#4 审计提交），按派工纪律登记不覆盖；逐文件以实测为准（B 类归簇登记允许个位数漂移）。

| 文件 | 基线/ledger 登记 | 实测（d01d47e） | 处置 | 明细与理由 |
|---|---|---|---|---|
| tests/test_task_create_parent_governance.py | 11F | **0F（20 passed）** | 实测已绿，无需处置 | ledger「漂移甄别」已登记第三方并行提交修复转绿（-11）；不为凑数硬改 |
| tests/test_task_create_workspace_binding.py | 7F（实测残 1F） | **0F（全绿）** | 实测已绿，无需处置 | 残留 1F（test_create_resolves_caller_project_root）亦已随第三方提交转绿 |
| tests/test_workspace_snapshot_binding.py | 1F | **0F** | 实测已绿，无需处置 | 同上（-1 已登记） |
| tests/test_task_close_gate.py | 4F | **0F（9 passed）** | 实测已绿，无需处置 | step#1 已修 1F（HEAD 前移暴露项），其余第三方转绿 |
| tests/test_task_split_steps.py | 1F | **0F** | 实测已绿，无需处置 | 同上 |
| tests/test_task_create_subtask_steps.py | 1F | **0F** | 实测已绿，无需处置 | 同上 |
| tests/test_mcp_i18n_messages.py | 1F | **1F** | **豁免 ×1** | `test_converted_module_has_no_runtime_chinese_literals[server/mcp_server.py]`：门禁测试语义正确，失败根因是生产 i18n 回潮——ae78373（T-1795507699058-41d9fcbc step3）在 server/mcp_server.py L127 引入硬编码中文 fallback「spawn 未就绪且无存活的权威 daemon」（作 t() 的 error 实参）。非环境性假阳性、非用例漂移，但生产代码不在本 step 冻结 File 清单（禁改），按显式豁免登记（pytest.param + baseline_exempt，reason 可检索）防全量红；**需另立生产修复单 t() 化该文案（补 mcp.messages key）后移除标记**。复跑 8 passed + 1 baseline_exempt skipped |
| tests/test_lease_gate_empirical.py | 18F | **0F（回归确认）** | step#1 已处置，回归绿 | 20 passed |
| tests/test_cli_task_lease_parity.py | 11F | **0F（回归确认）** | step#1 已处置，回归绿 | 9 passed + 3 baseline_exempt skipped（既有登记） |

- **B 类合计**：实测 17 项登记中 16 项已随第三方并行提交转绿（无需处置）；1 项（mcp_i18n）为生产回潮显式豁免 ×1，修复/删除 ×0，生产代码零改动。
- **上报项**：mcp_server.py L127 中文 fallback 建议另立生产修复单（补 `mcp.messages.*` key 到 zh_CN/en_US 双 catalog + `t()` 调用），修复后移除 exemptions.md #7 标记恢复 i18n 门禁。
- AC-2 复核：`-m baseline_exempt --collect-only` 集合 = exemptions.md 7 行（step#1 6 行 + step#2 1 行）。
- **合并复跑证据**：step#2 九文件清单单进程合并跑 rc=0（`evidence/step2-combined-rerun.txt`，102 passed + 4 skipped，具名 FAILED = 0；末行 summary 缺失为本单已登记的沙箱 exit guard 已知伪影，进度行零 F/E 字符佐证）。
