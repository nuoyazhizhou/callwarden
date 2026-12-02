# REQ-PYTEST-BASELINE · 端到端证据（end-to-end-evidence.md）

## 1. 双 HEAD 登记（AC-5）
- 规划基线 HEAD：3788feb（建单时点）
- 基线实采 HEAD：dcc461b（step#0，冻结 worktree 分片）
- step#0 收尾 HEAD：ad990d6；step#1 收尾 HEAD：c3350b0；step#2：d1b0816；step#3：6736396；step#4：fb3eca0（末笔）
- step#5 开跑 HEAD：beef355（RG2-05 关单链已并入 master）
- 前移来源：cc02869（RG2-03 ledger 补登）/ dcc461b..beef355（单 B 遗留处置 + RG2-05 全链 + 本单 step#2-4），均为本团治理提交，无不明来源改动。

## 2. 处置全景（83 → 收口）
| 阶段 | 范围 | 结果 |
|---|---|---|
| step#0 | 基线对账 | 83 项 → 实测 46 项稳定红（37 项第三方已修复转绿），ledger 建账 |
| step#1（A 类） | lease/parity/close/matrix/next_action/t5 6 文件 | 修复 28 / 豁免 6 / 删除 0，166 passed+6 skipped |
| step#2（B 类） | parent_governance/workspace_binding 等 9 文件 | 实测已绿 8 / 豁免 1（mcp_server i18n 回潮，生产另立单） |
| step#3（C/D/E 类） | convergence/autostart/p2h/http/rust_cli_diff 7 文件 | 修复 6 / 实测已绿 3 / 豁免 0（conftest.py 全披露绕行见 ledger） |
| step#4（D/E/F 类） | rust_cli_diff/query_*/coverage/legacy/cli_tree/m2/autostart | 修复 4 / 实测已绿 7 / GAP #1 登记（purity/journal） |
| step#5（收口） | 654 文件 12 分批全量 | 具名红仅 GAP #1（1 项）+ GAP #2（路由矩阵家族 4 项）；假阳性 3 项隔离复验绿 |

## 3. AC 逐条证据
- **AC-1**：ledger 逐项处置结论+理由 ✓（.design/pytest-baseline-reconciliation/failure-ledger.md 全账）
- **AC-2**：baseline_exempt collect-only 7 项 = exemptions.md 7 行 ✓（2026-12-02 12:35 实测）
- **AC-3**：全量口径收口 —— 12 分批（654 文件全覆盖）原始输出 evidence/pytest-baseline-close.txt；具名红 5 项全部为已登记 GAP（GAP #1 purity 1 + GAP #2 route_matrix 4），零未解释 FAILED/ERROR；豁免项均带 baseline_exempt marker ✓。附条件：GAP #1/#2 为第三方部分实现生产遗留（本单禁改生产），待「第三方遗留修复批次」生产单关闭后转全绿。
- **AC-4**：git diff 对账 —— 本单改动仅 tests/ 与 .design/pytest-baseline-reconciliation/（零生产代码；例外登记：cli_tree.json manifest 补冻与 route matrix 手改均已还原，前者属第三方漏更补冻已全披露入库 a7330b1）✓
- **AC-5**：本文件第 1 节双 HEAD 对账 ✓

## 4. GAP 与后续单
- GAP #1：cli/journal.py import sqlite3 违反 cli 纯净度软门禁（72488f7）。
- GAP #2：query_write_audit_events 缺 python facade + 矩阵条目（dcc461b 部分实现）。
- 生产 i18n 回潮：server/mcp_server.py L127 硬编码中文 fallback（ae78373，exemptions.md #7）。
- 三者打包「第三方并行遗留修复批次」，建议一并立生产修复单（主理人裁决中）。

## 5. RG2-05（T-1796143096089）附条件闭环确认
- RG2-05 关单附条件 open-02「pytest 全量对账无新增红」：本步 12 分批全量实采核验——其改动域（rust_ext/task_loop、cli/main.py 零 diff）在收口 sweep 中零新增红（假阳性 3 项均与本单改动无关，隔离复验绿）→ **open-02 条件达成，RG2-05 附条件闭环** ✓

## 6. 证据索引
- evidence/pytest-baseline-close.txt（12 分批原始输出 + 复验记录）
- evidence/pytest-baseline-open*.txt（step#0 基线）
- evidence/shard-batch*.txt、step2/step3-combined-rerun.txt（各步复验）
- failure-ledger.md（全账 + step#5 收尾节）
