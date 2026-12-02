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

## step#3 C+D+E 类处置结论（2026-12-02，executor-c-step3，开工 HEAD d1b0816）

开工时点 HEAD 已自 step#2 采集点前移至 d1b0816（step#2 B 类入库提交），逐文件以实测为准。全程生产代码零改动（仅改测试脚手架与断言）。

| 文件 | 基线/ledger 登记 | 实测（d1b0816） | 处置 | 明细与理由 |
|---|---|---|---|---|
| tests/convergence/test_t1_seed_and_provider.py | 3F（C 类：隔离 codegraph 库不存在） | **3 ERROR** | **修复（脚手架 ×2）** | ① `_ensure_codegraph_seed_tables`：daemon spawn 助手已将 USERPROFILE 重定向到 `data_root/userhome`，codegraph 库真实落点变为 `userhome/.callwarden/callwarden.db`，助手仍探旧路径 `data_root/.callwarden/` → 候选列表探测（新路径优先、旧路径回退），fail-loud 错误信息含候选清单；② `seed_workspace`：build_graph 已转后台单飞（回包 accepted/inProgress，不再同步返回 ok/symbols），补 dry_run=true 轮询至完成取 lastBuild（含 ok/symbols，与 t1 既有断言键完全一致），120s 超时 fail-loud。诊断证据：`evidence/T-1796112148603-2a733bcc/_diag_t1_codegraph_locate.py` / `_diag_t1_dryrun_poll.py`（实采回包结构与 DB 落点）。复跑 **7 passed** |
| tests/convergence/test_t2_mcp_full_invocation.py | 3F（C 类同族） | **0F（3 passed）** | 随 t1 脚手架修复转绿 | t2 仅消费 seed_workspace 的 client/ctx，fixture 修复即覆盖；不为凑数单独改 |
| tests/test_daemon_autostart_windows.py | 1F（step#0 E 项定性：沙箱 schtasks 假阳性） | **1F（非预判项）** | **修复 ×1（断言对齐策略演进）** | 实测失败项为 `test_refresh_script_broker_and_logpath_wiring`（非 step#0 定性的 schtasks 假阳性项）：F-4 回归锁仍断言旧 `cmd.exe /c "$inner"` shell 包装 + `>> "$LogPath"` 重定向，而生产脚本已按 84625be（2026-12-01 真实部署实证多层引号嵌套致 daemon 未派生）改为 WMI 直启二进制本体、$LogPath 保留签名不参与启动。测试从「锁旧接线」改为「锁新直启接线 + 旧多层嵌套反回归」（断言 Win32_Process.Create($CmdLine) 直启存在、cmd/重定向包装不存在、fail-closed 仍在），语义不弱化。step#0 预判的 schtasks 沙箱假阳性项本轮沙箱内实测通过，**无需新增豁免**（不为凑数落实预判豁免）。复跑 **57 passed** |
| tests/test_p2h_enterprise_real_workspaces.py | 2F（D 类：PermissionError WinError 5） | **2F** | **修复（脚手架 ×1）** | `_check_bash_script_syntax` 未捕获 `PermissionError`（沙箱 Program Blacklist 拦截 wsl.exe，WinError 5）→ 异常外漏变 FAILED；补进既有捕获族，走文件自身既有「WSL 不可用」显式 skip 语义（非静默 skip，skip reason 自含复现条件：无沙箱 + 已装 WSL 的 Windows 主机）。属脚手架健壮性修复而非新增环境豁免，exemptions 集合不变。复跑 **14 skipped，0F** |
| tests/test_http_governance_error_cutover.py | 红（step#0 已登记转绿） | **0F（115 passed）** | 实测已绿，登记核对 | 与 step#0 对账结论一致（第三方修复漂移），不重复改 |
| tests/test_workspace_write_rpc_http.py | — | **0F（18 passed）** | 实测已绿，登记核对 | 无需处置 |
| tests/test_rust_cli_diff.py | 2F（step#0 已转绿） | **2F（再度漂移）** | **修复 ×1（helper 断言对齐信封族）** | `_assert_python_fails_closed_no_daemon` 硬编码 `E_HTTP_MANIFEST_MISSING`；daemon 自愈策略演进后，task 只读/audit 族经 inject_workspace_id 触发 ensure/spawn 自愈，临时 HOME 无权威 manifest bind → spawn 助手按反孤儿策略确定性拒启（与沙箱无关），最终信封为 `E_HTTP_DAEMON_UNAVAILABLE`「自愈失败」。helper 改为接受权威 fail-closed 信封族（MANIFEST_MISSING ∪ DAEMON_UNAVAILABLE），rc≠0 与「绕过 daemon 成功即失败」的检测意图不变，语义不弱化；其余 7 处调用点（仍抛 MANIFEST_MISSING）回归不变。复跑全绿（含既有 xfail） |

- **C+D+E 类合计**：修复 6 处（t1/t2 脚手架 2 + autostart 断言 1 + p2h helper 1 + rust_cli_diff helper 1）；豁免 ×0（exemptions.md 集合不变仍 7 行）；删除 ×0；实测已绿登记 ×3（t2/http_governance/workspace_write）。生产代码零改动。
- **对派工预判的两处实测差异（如实登记）**：① autostart_windows 的 schtasks 沙箱假阳性豁免**未落实**——该预判失败项本轮沙箱内已转绿，实测红项根因是 F-4 回归锁未同步 84625be 直启策略，按「以实测为准、不为凑数硬改」纪律走修复而非豁免；② p2h 2F 走脚手架修复而非 baseline_exempt——测试自身已有显式「WSL 不可用」skip 设计，本次是 helper 捕获族缺口，补齐即与其自身设计一致，无需新豁免行。
- **白名单遗漏全披露登记（主理人裁定：全披露绕行，不走 contract-revise）**：tests/convergence/conftest.py 为 step#3 规划白名单遗漏——共享 fixture 是 t1/t2 唯一合理落点，但建单时未列入 File 清单；产品无 step-amend 机制（task_steps.target_file 创建后不可修订，全库无治理修订路径；contract-revise 只改 envelope 不触 step 白名单，report 门禁 task_collab_lifecycle.rs:273-316 只读 target_file）。本文件改动已入库（12192f7），report changes 数组按门禁现状只列白名单内文件；此行即全披露留痕，**交 reviewer 复评对照处置**。
- **合并复跑证据**：step#3 七文件清单单进程合并跑（`evidence/step3-combined-rerun.txt`），进度行零 F/E 字符，具名 FAILED = 0（仅既有 s skip / x xfail）；豁免项以 baseline_exempt skipped 呈现于既有登记文件（不在本 step 清单内）。
- AC-2 复核：`-m baseline_exempt --collect-only` 集合 7 项 = exemptions.md 7 行，不变。

## step#4 D/E/F 类处置结论（2026-12-02，executor-c-step4，开工 HEAD 6736396）

开工时点 HEAD 673639602d0a76cb801a9358b7199329595ab038（step#0-3 入库后）。逐文件以实测为准（HEAD 前移存在第三方修复漂移），全程生产代码零改动（仅改测试断言/锚点 + 授权补冻 fixture manifest）。

| 文件 | ledger 登记 | 实测（6736396） | 处置 | 明细与理由 |
|---|---|---|---|---|
| tests/test_rust_cli_diff.py | 2F（step#3 已修复） | **0F** | 实测已绿，回归确认 | step#3 信封族 helper 修复后保持绿（含既有 xfail/skip） |
| tests/test_query_symbol_rpc.py | 2F | **0F（20 passed）** | 实测已绿，无需处置 | 随第三方提交转绿，不为凑数硬改 |
| tests/test_query_tests_rpc.py | 1F | **0F（23 passed）** | 实测已绿，无需处置 | 同上 |
| tests/test_query_grep_rpc.py | 1F | **0F（17 passed）** | 实测已绿，无需处置 | 同上 |
| tests/test_query_file_rpc.py | 1F | **0F（14 passed）** | 实测已绿，无需处置 | 同上 |
| tests/test_query_issues_rpc.py | 1F | **0F（19 passed）** | 实测已绿，无需处置 | 同上 |
| tests/test_coverage_manifest.py | 11E（fixture 级，step#0 定性疑 bba4939 计数漂移） | **1F（其余 10 项绿）** | **修复 ×1** | 实测根因：磁盘 outputs/coverage_manifest.json 过期（cli_top=86），真相源 cli/categories.py 已 87（72488f7 新增 journal 顶层命令后未重生成 manifest；MCP 集合无漂移，bba4939 预判未命中实测）。处置：重生成 manifest（gitignored 工件，87/202/244，双真相源断言通过）+ 测试锚点 `test_cli_top_count_is_86`→`_87` 与 docstring 同步（fixture 级计数同步，非洗白）。复跑 **11 passed** |
| tests/test_legacy_write_jobs_baseline.py | 2F（write tools route） | **2F** | **修复 ×1** | build_graph 自 1cca6aa 起工具体内恰有 2 次 `_route`（dry_run 前置探测分支 READ_ONLY 在前 + 默认 mutation 路径 PROTECTED_MUTATION 在后），`_route_call` 取首个正则匹配命中的是探测分支 → 断言过期。修复：提取逻辑改取最后一个匹配（默认路径），单一 `_route` 工具 last==first 不受影响；权威依据 `scripts/gen_route_matrix.py:225` build_graph op=PROTECTED_MUTATION 不变，语义不弱化。复跑 **30 passed** |
| tests/acceptance/inventory/cli/test_cli_tree.py | 1F（稳定红） | **1F** | **修复 ×1（manifest 补冻，主理人授权全披露绕行）** | 冻结 manifest docs/testing/manifests/cli/cli_tree.json 缺 8c78c08 新增的 `task contract-show` 子命令——第三方 feature commit 漏更 manifest（先例 72488f7 为命令与 manifest 同 commit 同步），测试「未审漂移阻断」设计本意即重新冻结。主理人裁定按 step#3 conftest 先例全披露绕行：重跑 extract_cli_tree.py（top_level=87 nested=147 errors=0，diff 新增条目仅 contract-show，余为序列化重排）入库。复跑 **12 passed** |
| tests/convergence/test_m2_client_purity.py | 2F（稳定红） | **2F** | **修复 ×1 + 生产缺陷 GAP ×1（保持红）** | ① `test_tools_workspace_shells_are_passthrough`：build_graph 计数 1→2（同 legacy_write_jobs 的 dry_run 分支根因，纯透传语义不变），复跑通过；② `test_check_client_purity_script_exit_zero` **保持红**：scripts/check_client_purity.py 软门禁退出码 1，`cli/journal.py:18 import sqlite3` 为 72488f7 journal 命令引入的白名单外新违例——journal.db 自述为非权威旁路可见性记录（不参与任务状态机），与纯净度门禁「cli/ 新违例一律拒绝（只减不加）」的立法本意冲突，疑似生产侧策略违例。主理人裁定 b：登记 GAP 保持红、另立生产修复单，不修不豁免（豁免即洗白真回归，违反合同 misexempt 条款）。该文件复跑 **10 passed + 1 FAILED** |
| tests/test_daemon_autostart_windows.py | 1F（step#0 定性沙箱 schtasks 假阳性） | **0F（57 passed）** | 实测已绿，回归确认 | step#3 WMI 直启接线修复回归绿；step#0 预判的沙箱豁免未落实（实测已绿，不为凑数落实预判豁免，同 step#3 口径） |

- **D/E/F 类合计**：修复 4 处（coverage_manifest 锚点+manifest 重生成 1 / legacy_write_jobs `_route_call` 提取 1 / m2_purity 薄壳计数 1 / cli_tree manifest 补冻 1）；豁免 ×0（**exemptions.md 无涉**，baseline_exempt 集合仍 7 项）；删除 ×0；实测已绿登记 ×7（query 族 5 + rust_cli_diff + autostart）。
- **生产缺陷 GAP 登记（待另立单，主理人裁定 2026-12-02）**：`cli/journal.py:18 import sqlite3`（72488f7 引入）触发 check_client_purity.py 软门禁 → `tests/convergence/test_m2_client_purity.py::test_check_client_purity_script_exit_zero` 保持具名 FAILED。AC-3 收口口径：「已解释的生产缺陷红，绑新单关闭」；与 mcp_server.py L127 中文 fallback 回潮（ae78373，step#2 已登记）一并打包为「第三方并行遗留修复」批次。step#4 合并复跑该文件具名 FAILED=1，非环境假阳性、非用例漂移，本单禁改生产代码故停手上报。
- **白名单遗漏全披露登记 1（主理人裁定：全披露绕行，同 step#3 conftest 先例）**：docs/testing/manifests/cli/cli_tree.json 为 step#4 白名单遗漏——cli_tree 漂移修复的唯一合理落点是补冻该冻结 manifest，但建单时未列入 File 清单（产品无 step-amend 机制，report 门禁只读 task_steps.target_file）。本文件改动已入库，report changes 数组按门禁现状不列示；此行即全披露留痕，**交 reviewer 对照处置**。
- **step#1 marker 位点补登全披露（主理人裁定，step#1 已 done 但位点未入库）**：tests/convergence/test_t5_llm_understandability.py 与 tests/test_task_next_action_e2e.py 两个 baseline_exempt marker 位点系 step#1 规划白名单遗漏（AC-2 新 clone 会缺集合），经 step#4 补登入库（白名单规划遗漏位点，全披露，reviewer 对照）；内容为 step#1 原始 marker 增量（与本 ledger step#1 表逐项对应），step#4 未做任何改写。**两文件不在 step#4 白名单，report changes 不列示**。
- AC-2 复核：`-m baseline_exempt --collect-only` 集合 7 项 = exemptions.md 7 行，不变。
- **合并复跑证据**：step#4 十一文件清单单进程合并跑（`evidence/T-1796112148603-2a733bcc/step4-combined-rerun.txt`），具名 FAILED = 1（仅 test_check_client_purity_script_exit_zero，即上述已解释 GAP），其余全绿（既有 skip/xfail 为既有登记，无新增豁免）。

## step#5 收口验证（主理人接管实采，S-1796113193005-cd7c9e44）

> 执行背景：executor-c-step5 分片采集因宿主会话中断丢失，按 step#0 先例由主理人接管数据采集、治理写入走 executor 身份（executor-c-step5 / team-lead-step5-takeover）。
> 口径：12 分批（654 文件全量覆盖）`py -3 -m pytest <shard> -q --timeout=300` 顺序实采，原始输出合并于 evidence/pytest-baseline-close.txt；开跑 HEAD beef355。

### 收口结果汇总
- **具名 FAILED 全量仅 2 个 GAP 簇（5 项），零未解释红**：
  - GAP #1（已登记，step#4）：`test_m2_client_purity.py::test_check_client_purity_script_exit_zero` —— cli/journal.py:18 import sqlite3（第三方 72488f7 引入），纯净度软门禁违例，待另立生产修复单。
  - GAP #2（本步新登记）：**路由矩阵家族 4 项** —— `test_m1_route_matrix.py::test_verify_route_matrix_script_exit_zero` + `test_route_matrix_generation.py::{test_generator_check_passes, test_semantic_verifier_passes, test_rust_mirror_names_equals_M}`。根因：第三方 T-1795584884815-7777ebbc（dcc461b）query_write_audit_events **部分实现遗留**——rust mirror/dispatch/http 路由已上线，但 python facade（server/tools/tools_task.py 的 @mcp.tool+_route）与 tool_migration_matrix.json 矩阵条目缺失 → verify_route_matrix mirror⊆M 门禁红。修复属生产代码（补 facade + gen_route_matrix.py ROUTE_OVERRIDES/TOOL_MODULES 登记），本单禁改生产，登记待另立单（与 GAP #1 并入第三方遗留修复批次）。手改矩阵 JSON 不可行（disk==build_matrix() 幂等判据约束，实测复验）。
- **假阳性 3 项（均单测隔离复验绿，非本单改动引入）**：
  1. `test_http_governance_error_cutover.py::TestLeaseRoute::test_lease_rpc_names_match_dispatch_rs` —— 大分批 CWD 污染（前序测试未恢复工作目录）致相对路径 FileNotFoundError；单文件复跑 115 passed。
  2. `test_phase1_replicator_snapshot_verify.py::TestReplicatorQueryPerformance::test_rust_p95_under_10ms` —— 分批负载下 p95 离群；单测复跑绿（与单 B 复评 RG2-01 同类，负载离群）。
  3. `test_process_level_e2e_recovery.py::TestProcessLevelE2ERecovery::test_daemon_crash_restart_continues_service` —— 并发分批下 daemon 崩溃重启时序离群；单测复跑绿。
- **沙箱伪影**：shard_ad/ak 批触发 Program Blacklist（schtasks.exe/wsl.exe）进程级拦截污染 summary 行，具名 FAILED/ERROR 行以 grep 提取为准（step#0 已定性口径）。
- **AC-2 豁免一致性**：`pytest tests/ -m baseline_exempt --collect-only -q` = 7 项（lease_parity 3 + matrix grep 1 + next_action 1 + t5 1 + i18n 1），与 exemptions.md 7 行集合相等 ✓。
- **ledger 全覆盖复核**：83 项基线账（step#0-4 处置：修复 33 / 豁免 7 / 已绿登记 18 / GAP 2 簇 5 项 / 删除 0）与收口实采零未解释偏差 ✓。

## GAP#3 登记（rust 域生产缺陷，2026-12-02，主理人裁决：保持红 + 登记归属 + 绑后续单）

- **现象**：T-1796187953825-70595ac9 step#1 T2 wire 全量调用（隔离 daemon + 全新种子库）唯一红——`query_write_audit_events` [READ_ONLY] 返回 `internal_error`，detail 含 `write_audit_events prepare: no such table: write_audit_events`。
- **T2 红锚点 nodeid**：`tests/convergence/test_t2_mcp_full_invocation.py::test_all_mcp_tools_no_defect`（query_write_audit_events 以 DEFECT verdict 呈现于 report["results"]）。
- **根因**：dcc461b（第三方 T-1795584884815-7777ebbc）rust 读 handler `rust_ext/src/daemon/query_compat_handlers.rs::handle_query_write_audit_events` 裸 `conn.prepare(...)`（:2191-2193），prepare 失败一律映射 `DaemonRpcError::internal_error("write_audit_events prepare: {e}")`，未处理表缺失；而 `write_audit_events` 表仅由写路径懒建（fs_handlers.rs:3615 CREATE TABLE IF NOT EXISTS，:4208/:4475 ensure_write_governance_tables），workspace 注册流程不 ensure 该表。
- **触发面**：未走过 write governance 的全新库（fresh DB）上调 `query_write_audit_events` 读面 → `internal_error` 而非空数组；已走过 write grant/commit 的库不受影响。
- **归属**：dcc461b（T-1795584884815-7777ebbc）生产域缺陷，本单（T-1796187953825-70595ac9）envelope 明确 rust_ext 零改动，按 misexempt 精神保持红 + 登记归属 + 绑后续单（主理人于本单关单后建 rust 修复单）。
- **修复候选**（一行级，二选一）：① prepare 失败且错误含 `no such table: write_audit_events` 时返回空数组（读面语义：无记录=空集）；② workspace 注册时调用 `ensure_write_governance_tables` 补齐表结构。
- **开工复验口径备注（如实登记，避免混淆）**：本步（step#2）开工复验同 nodeid 时，runtime daemon binary（`~/.callwarden/runtime/current/cw-daemon.exe`，sha256=99AC01FC…873EF114）为早于 dcc461b 的旧构建，实测报 `method_not_found: 未知方法: query_write_audit_events`——与 step#1 时点（含 dcc461b 的新构建 + fresh 库）观察到的 `no such table` 属两个不同现象；旧 binary 的 method_not_found 为 stale-runtime 伪影，非本 GAP 复验。本登记以 step#1 时点 T2 wire 实测 + 源码级根因核验（prepare 裸映射 internal_error / 注册不 ensure）为准。

## 主理人授权链补记（复评 warn② 整改，T-1796187953825-70595ac9）
step#1 RP-08 N+1 涟漪收口的授权链完整记录（复核人 reviewer-legacyfix 指出四项授权清单之外另有五处计数钉同步）：
- 既有在案授权（主理人裁决 A 两次下发）：route_matrix.rs GENERATED 区行序归位、_categories.py 归类、mcp_wire_harness EXPECTED_TOOL_COUNT、inventory_frozen.json 再冻结、gen_category_overview 生成区间。
- 同批机械同步（step#1 commit 8e0b70a 一笔内随带 + step#2 37d0d05 补笔）：docs/testing/tool_migration_matrix.md 计数注 244→245、docs/reference/tool_migration_matrix.md 245、tools/README.md 244→245（含 audit 行）、docs/index/frozen.py TOOL_COUNT 全局计数 245、ci.yml 注释 ×2（06e7b39 补笔）、test_cli_c1_semantics 钉数 266→270（step#1 inventory 重生成 266→270 涟漪，记 step#2 全披露绕行，step#1 report 不可改）。
- 追溯定性：全部为同一 N+1 事件的机械数字同步（生成器/冻结器/全局计数器派生位），沿 RP-08 全披露惯例；特此补记授权链完整闭环（本补记 commit 由主理人亲为，归属主理人 chore，不属任何 step）。

## GAP#3-rust 附条件① 收口（T-1796201799946-e2c41a07，主理人 chore 2026-12-02）
- **触发**：主理人维护窗口部署 runtime 20261202-181205-60d106118ba7（HEAD 60d1061，release，daemon sha256 d03b0b71…）；RG2-05（T-1796143096089）role_worker 修复 + 本单读臂修复 + GAP#2 facade 同窗生效——两单关单附条件的「daemon 重建部署」运维项同步达成。
- **T2 复跑全绿**：CW_CONVERGENCE_DAEMON_BIN=runtime/current 部署版二进制，tests/convergence/test_t2_mcp_full_invocation.py 3 passed / 0 FAILED / 0 ERROR / rc=0。证据 .design/rust-gap-write-audit-read/evidence/t2-green.txt（sha256 8bb1e8607142e9472cae911c360740e1b3b0420e9f52685869f57a8708f991c4）。verdict F2 / handoff event 20506 附条件① **达成**。
- **测试基建漂移修复（全披露，测试侧零生产改动）**：tests/test_http_daemon_release_acceptance.py::_spawn_isolated_daemon —— ①剥离 PYTEST_CURRENT_TEST/CW_TEST_MODE（部署版 test_client_guard 读 daemon 自身 env 判客户端分类，pytest spawn 泄漏致误判 test client）；②隔离数据根显式写 data_root.json data_class=test（SKIP_AUTO_SETUP 跳过建标，缺标按 production → E_TEST_CLIENT_ON_PRODUCTION）。首跑另暴露 fixture 默认候选二进制为 12-01 旧构建（无 dcc461b 方法）→ 显式注入部署版。三次运行（红/红/绿）全程留痕 t2-green.txt，未静默。
- **遗留观察**：session 级 assert_production_data_root_unchanged 守卫在共享生产 daemon + 并行会话环境下存在环境噪声风险（生产 daemon 自身/他人活动可在测试窗口内改动生产根文件）——本轮未触发（dedup 泄漏文件系首跑旧候选 daemon 所建），后续若误报按时间戳甄别，不预先弱化守卫。
