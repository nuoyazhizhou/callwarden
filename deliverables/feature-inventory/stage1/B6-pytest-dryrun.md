# Stage1 提取：B6-pytest-dryrun

处理文件数：18

## 已处理文件

- .design/pytest-baseline-reconciliation/requirements-brief.md
- .design/pytest-baseline-reconciliation/contracts.md
- .design/pytest-baseline-reconciliation/ac-map.md
- .design/pytest-baseline-reconciliation/gate-card.md
- .design/pytest-baseline-reconciliation/task-map.md
- .design/pytest-baseline-reconciliation/failure-ledger.md
- .design/pytest-baseline-reconciliation/exemptions.md
- .design/pytest-baseline-reconciliation/end-to-end-evidence.md
- .design/test-cw-dryrun-20261122/test-plan.md
- .design/test-cw-dryrun-20261122/ac-map.md
- .design/test-cw-dryrun-20261122/CALIBRATION.md
- .design/test-cw-dryrun-20261122/evidence/AC-01.md
- .design/test-cw-dryrun-20261122/evidence/AC-02.md
- .design/test-cw-dryrun-20261122/evidence/AC-03.md
- .design/test-cw-dryrun-20261122/evidence/AC-04.md
- .design/test-cw-dryrun-20261122/evidence/AC-05.md
- .design/test-cw-dryrun-20261122/evidence/AC-06.md
- .design/test-cw-dryrun-20261122/evidence/AC-07.md

## 功能点

| 功能点 | 状态 | 来源文档 | 备注/证据 |
|---|---|---|---|
| pytest 全量历史基线红对账（83 项逐类处置：修复/豁免/删除，恢复全量绿口径，REQ-PYTEST-BASELINE） | 已实现 | .design/pytest-baseline-reconciliation/requirements-brief.md | 同目录 failure-ledger.md / end-to-end-evidence.md 显示 step#0-#5 全部完成、AC-1..AC-5 逐条 ✓；收口 12 分批 654 文件全量，零未解释红（仅剩已登记 GAP，附条件收口） |
| 对账产物基建（failure-ledger.md、exemptions.md、tests/conftest.py 的 baseline_exempt marker 注册、end-to-end-evidence.md） | 已实现 | .design/pytest-baseline-reconciliation/contracts.md | 四产物均存在且回填；`-m baseline_exempt --collect-only` 与 exemptions.md 集合核对相等（AC-2 多次复核） |
| A-F 六类错误分批修复策略（A 证据门禁适配 / B workspace 绑定 / C+D+E 环境隔离类 / F 杂项断言） | 已实现 | .design/pytest-baseline-reconciliation/contracts.md | step#1-#4 逐类处置落账（ledger 各 step 节），全程零生产代码改动 |
| 验收标准 AC-1..AC-5（ledger 全覆盖 / 豁免三方一致 / 全量 rc=0 或仅剩显式豁免 / git diff 白名单 / 双 HEAD 登记） | 已实现 | .design/pytest-baseline-reconciliation/ac-map.md | end-to-end-evidence.md §3 逐条 ✓（AC-3 附 GAP 条件：GAP 红项绑后续生产修复单） |
| （执行/验证记录，无独立功能点） | - | .design/pytest-baseline-reconciliation/gate-card.md | 需求门禁四件套：方案对比 4 候选、否决 3（B 删用例/C 放宽生产策略/D 全部豁免）、异常矩阵 8 类、未决项三态（6 confirmed/assumption + 3 open） |
| 单批次 6-step 串行对账任务编排（step#0 基线采集驱动 → step#5 收尾对账，T-1796112148603-2a733bcc） | 已实现 | .design/pytest-baseline-reconciliation/task-map.md | 6 个 step 处置结论齐备（ledger step#0-#5 各节），任务建单回执 workflow_status=queued 起步、收口完成 |
| 83→46 漂移甄别与逐项处置账本（37 项第三方提交已转绿） | 已实现 | .design/pytest-baseline-reconciliation/failure-ledger.md | ledger「漂移甄别」表逐文件登记基线A/实测/Δ；ledger 全覆盖复核 83 项账（修复 33 / 豁免 7 / 已绿登记 18 / GAP 2 簇 5 项 / 删除 0）与收口实采零未解释偏差 |
| A 类 E_REPORT_EVIDENCE_REQUIRED 证据门禁适配（33 项：修复 28 / 豁免 5 / 删除 0） | 已实现 | .design/pytest-baseline-reconciliation/failure-ledger.md | lease_gate 18 修复（helper 补 evidence 临时产物）、lease_parity 修复 9 + 豁免 3、close_gate/matrix/next_action/t5 逐项落账；复跑全绿证据齐 |
| B 类 E_WORKSPACE_ROOT_REQUIRED / workspace binding 对账（17 项登记：16 项第三方转绿 + i18n 豁免 1） | 已实现 | .design/pytest-baseline-reconciliation/failure-ledger.md | parent_governance/workspace_binding/snapshot/split/subtask 等 9 文件实测已绿；mcp_server i18n 回潮 1 项显式豁免（后续随生产 t() 化修复移除标记恢复门禁） |
| C+D+E 类脚手架修复（t1/t2 隔离 codegraph 库、autostart WMI 直启断言、p2h helper 捕获族、rust_cli_diff 信封族） | 已实现 | .design/pytest-baseline-reconciliation/failure-ledger.md | step#3 修复 6 处、豁免 0、实测已绿登记 3；复跑 7 passed（t1）/57 passed（autostart）等 |
| D/E/F 类修复（coverage_manifest 重生成+锚点 86→87、legacy_write_jobs `_route_call` 取末匹配、m2_purity 薄壳计数、cli_tree manifest 补冻 contract-show） | 已实现 | .design/pytest-baseline-reconciliation/failure-ledger.md | step#4 修复 4 处、实测已绿登记 7；GAP #1（purity/journal）保持红另立单 |
| step#5 收口：12 分批 654 文件全量实采 | 已实现 | .design/pytest-baseline-reconciliation/failure-ledger.md | 具名 FAILED 仅 2 个 GAP 簇（5 项），零未解释红；假阳性 3 项单测隔离复验绿 |
| GAP #1：cli/journal.py:18 import sqlite3 违反 cli 纯净度软门禁（生产侧修复） | 未开发 | .design/pytest-baseline-reconciliation/failure-ledger.md | 主理人裁定保持红 + 登记归属 + 绑后续生产修复单（第三方 72488f7 引入）；本批文档内无关闭记录 |
| GAP #2：query_write_audit_events 缺 python facade + tool_migration_matrix 矩阵条目（第三方部分实现遗留） | 已实现 | .design/pytest-baseline-reconciliation/failure-ledger.md | GAP#3-rust 附条件①收口节：维护部署 20261202-181205（HEAD 60d1061）中 facade 同窗生效，T2 复跑 3 passed rc=0 |
| GAP #3（rust 域）：fresh DB 调 query_write_audit_events 返回 internal_error（write_audit_events 表未懒建、prepare 裸映射） | 已实现 | .design/pytest-baseline-reconciliation/failure-ledger.md | 读臂修复随部署生效，T2 全绿，verdict F2 附条件①达成；测试基建漂移修复（test_http_daemon_release_acceptance::_spawn_isolated_daemon）同批留痕 |
| 生产 i18n 回潮：server/mcp_server.py L127 硬编码中文 fallback（ae78373 引入） | 已实现 | .design/pytest-baseline-reconciliation/failure-ledger.md | 后续单 T-1796187953825-70595ac9 step#2 生产 t() 化修复完成，exemptions #7 移除标记恢复门禁（exemptions.md 头部记录清单余 6 项） |
| baseline_exempt 豁免清单与 marker/collect-only 三方一致性（AC-2） | 已实现 | .design/pytest-baseline-reconciliation/exemptions.md | 7 项登记（lease_parity 3 + matrix grep 1 + next_action 1 + t5 1 + i18n 1）；#7 随生产修复移除后余 6 项；禁止裸 skip 约定落地 |
| 双 HEAD 登记 + 83 项基线对账（AC-5）与 RG2-05 附条件闭环确认（open-02 无新增红） | 已实现 | .design/pytest-baseline-reconciliation/end-to-end-evidence.md | §1 双 HEAD 登记、§3 AC-1..AC-5 逐条 ✓、§5 RG2-05 open-02 条件达成 ✓ |
| test-cw 试跑批次方法（金字塔分层 + AC 映射 + 三源反查量级实测 + 缺陷分级，backlog-46 靶点 149 例） | 已实现 | .design/test-cw-dryrun-20261122/test-plan.md | 149 例一次跑完全绿、耗时 <2 min、<800/批上限；单元/契约层 ✅ 覆盖，集成/E2E 层 ❌ manual（AC-07） |
| backlog-46 报告型命令 rc 新语义 AC 重建（REQ-46.1..46.4 映射：--fail-on-findings 6 命令、semgrep 失败 rc=1、i18n 键、cli_reference 退出码契约） | 已实现 | .design/test-cw-dryrun-20261122/ac-map.md | 原 feature 交付于 f8b8588；试跑结论「6 条自动化 PASS + 1 条 N/A(manual) → 需求未关闭」；注意 AC-05/AC-06 证据文件结论字段与此声明冲突（见下两行） |
| test-cw 方法论校准：6 处形态差异修正（源 B 三类检索式、源 C 候选池、C1/C2 降 advisory + C6 升 must、双 revision 新鲜度、检索工具约束、证据脚本化） | 部分实现 | .design/test-cw-dryrun-20261122/CALIBRATION.md | 修正经试跑实证（mutation 探针、junit 解析等）并形成「净差 v0.3 → 待升 v0.4」清单，但标注待升 v0.4（修正尚未落入 skill 版本稿） |
| issues 开启 --fail-on-findings 且有 findings → 退出码 3 | 已实现 | .design/test-cw-dryrun-20261122/evidence/AC-01.md | 结论 PASS；required=1 matched=1 全 passed；六判据①-⑥全落 |
| issues 默认行为不变（无 flag 有 findings / 有 flag 无 findings 均 rc=0） | 已实现 | .design/test-cw-dryrun-20261122/evidence/AC-02.md | 结论 PASS；2 例边界全 passed |
| semgrep scan 各失败分支 success=false → rc=1（不再静默 rc=0） | 已实现 | .design/test-cw-dryrun-20261122/evidence/AC-03.md | 结论 PASS；3 个负向分支全 passed |
| 其余 5 个门禁型命令 findings+flag → rc=3（detect-cycles/orphan-symbols/function-issues×2/semgrep scan/clone detect） | 已实现 | .design/test-cw-dryrun-20261122/evidence/AC-04.md | 结论 PASS；6 条接线路径全 passed，mutation 探针 6/6 变红证明接线真实 |
| i18n 双语键 cli.args.fail_on_findings / cli.messages.fail_on_findings_triggered 存在且占位符一致 | 待核验 | .design/test-cw-dryrun-20261122/evidence/AC-05.md | 证据文件结论字段标 **FAIL**，但 122 例 nodeid 全 passed、判读称全绿、ac-map 声称 6 条自动化 PASS；只读核验 i18n/en_US.json 与 zh_CN.json 均含 fail_on_findings 键。结论字段与全部其他证据冲突，疑为文档笔误，建议复核 |
| cli_reference.md 退出码契约含 3 且 6 命令章节四段式齐备 | 待核验 | .design/test-cw-dryrun-20261122/evidence/AC-06.md | 证据文件结论字段标 **FAIL**，但 8 例 nodeid 全 passed、判读称全绿、ac-map 声称 6 条自动化 PASS；只读核验 docs/cli_reference.md 已含 --fail-on-findings 退出码 3 契约。结论字段与全部其他证据冲突，疑为文档笔误，建议复核 |
| 活体验证（真实 daemon + workspace：cw detect-cycles / cw issues 不带 flag → rc=0） | 待核验 | .design/test-cw-dryrun-20261122/evidence/AC-07.md | 结论 N/A（manual）：本轮为自动化批量执行未触达 daemon，AC-07 未执行；N/A 不等于通过，需求未关闭，须人工补记实际 rc |
