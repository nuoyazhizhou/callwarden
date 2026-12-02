# REQ-PYTEST-BASELINE · gate-card.md（设计门禁四件套）

- feature：pytest-baseline-reconciliation ｜ R 阶段：R3 门禁 ｜ 生成时间：2026-12-01 16:45 +0800 ｜ 依据 HEAD：3788feb
- 门禁判定：**四件套齐**（方案对比 4 候选、否决 3、异常矩阵 8 类、未决项三态）→ 可进 R4 建单。

## 1. 方案对比表（≥2，含失效模式）

| 维度 | **A（推荐）ledger 驱动逐类修复 + 显式豁免** | B 一次性删除全部 83 个失败用例 | C 放宽生产策略迁就旧用例 | D 全部豁免（marker 全跳） |
|---|---|---|---|---|
| 做法 | failure-ledger 逐项登记→按 A-F 类分批修用例/脚手架→不可修项走 baseline_exempt 豁免（marker+清单+理由）| `git rm` 28 个失败文件或删用例 | 改 `task_collab_lifecycle.rs:496` / `cli/main.py:3760` 等策略点，恢复旧宽松行为 | 全部 83 项打 baseline_exempt |
| 恢复全量绿 | ✅（或仅剩显式豁免） | ✅ 但覆盖归零 | ✅ | ✅ 但零验证价值 |
| 保留信号 | ✅ 覆盖保留，噪声清除 | ❌ 覆盖全丢 | ❌ 治理口径倒退（evidence 门禁、root 校验是最近刚收紧的防线） | ❌ 真回归被掩埋 |
| 合规 | ✅ 零生产代码改动 | ✅ 但违反「对账而非弃账」意图 | ❌ 违反派工硬约束（禁止改生产代码迁就旧用例） | ⚠️ 形式合规但违背目标 |
| 失效模式 | 类间归档漂移（ledger 须实采兜底）；豁免滥用（须 reason+可检索+评审） | 后续策略演进无回归网 | 策略错配回滚，另立单也难自洽 | 全量绿沦为空文 |
| 结论 | ✅ **选它** | ❌ 否决，见 §2 | ❌ 否决，见 §2 | ❌ 否决，见 §2 |

## 2. 被否决项及理由

- **否决 B（删除用例）**：83 项中多数是有价值的契约用例（lease gate 拒绝臂、parent governance、workspace binding），删除等于放弃 daemon 策略演进后的回归网；与「对账」目标（每项有处置结论）直接冲突。**重新考虑的条件**：逐项核实确属废弃场景（被新策略永久取代的用例），按 AC-1 走「删除」处置并写理由——这是 A 方案内的合法处置之一，不是整批删。
- **否决 C（放宽生产策略）**：派工硬约束「禁止改生产代码来迁就旧用例（除非核实策略本身错——那要另立单）」。两策略（task.report 强制 evidence、workspace root 强校验）是 reviewer/tester/adjudicator 三方认可的治理方向，本单无权也没有证据推翻。**重新考虑的条件**：实施中发现策略本身与需求矛盾（如 evidence 门禁与 task-evidence-deadlock 设计冲突），停手上报主理人另立单。
- **否决 D（全部豁免）**：豁免是给「不可修且不该修」项的显式处置，不是批量掩噪工具；全跳后全量绿不再判别任何回归，与立单动机（恢复信号）相反。**重新考虑的条件**：无——上限是逐项豁免 + 评审把关。

## 3. 异常场景矩阵（8 类逐一过）

| # | 场景 | 结论 |
|---|---|---|
| 1 | 空值 / 缺省 | ledger 逐项登记不允许空处置；豁免项 reason 为空即违规（AC-2 拒收） |
| 2 | 无权限 | 纯测试单不新增权限面；本单不触碰身份/lease 写通道，test 内所需身份按既有脚手架构造 |
| 3 | 重复请求 | 测试幂等：pytest 重跑结果稳定；ledger 以开工实采为准一次登记，处置回填可重复执行不漂移 |
| 4 | 冲突 | 与单 B 文件不相交（其改 rust_ext/daemon 与 cli/main.py，本单只改 tests/ 与 .design/pytest-baseline-reconciliation/）；工作树遗留 M 文件（server_authority_residue_audit.json 等）不纳入本单 diff 对账 |
| 5 | 依赖失败 | C/E 类环境依赖（隔离 daemon 二进制、HTTP spawn）：可修复则修脚手架，不可复现则显式豁免并写环境依据，禁止静默 skip |
| 6 | 重试 | flaky 项（如 D 类 Windows job 权限）若重试不稳定，按环境性豁免处理并注明复现条件 |
| 7 | 取消 / 恢复 | 分 6 step 串行推进，每步可独立验证；中断后从 ledger 断点续做，无半成品事务 |
| 8 | 数据边界 | 实施时 HEAD 前移 / 失败项漂移（±并行改动）：AC-5 强制开工/收尾双 HEAD 登记与 83 项基线对账，新增项甄别来源（含单 B 甄别） |

**硬约束复核**：零生产代码改动（marker 注册走 tests/conftest.py 测试基建，不改 pyproject.toml）；每项处置带一句话理由；豁免统一 marker + 清单可检索；实施基线以开工时点实际 HEAD 为准登记。

## 4. 未决项清单（三态）

| 状态 | 内容 | 责任人 | 验证方式 / 推翻条件 |
|---|---|---|---|
| `confirmed` | 83 项基线（HEAD 3788feb）与单 A 改动无关，根因为 daemon 策略演进（reviewer/tester 双侧核实 + 全量失败文件单跑可转绿） | reviewer/tester 已核实 | .design/cli-gate-direct-tests/evidence/pytest-full-run1.txt + pytest-standalone-repro.txt |
| `confirmed` | 两策略 enforcement 权威位置：`rust_ext/src/daemon/task_collab_lifecycle.rs:496`（E_REPORT_EVIDENCE_REQUIRED）、`cli/main.py:3760-3762`（E_WORKSPACE_ROOT_REQUIRED） | 本角色读源码核实 | 源码行号引用（实施以符号定位，行号仅作依据记录） |
| `confirmed` | 禁止改生产代码迁就旧用例；与单 B 文件不相交 | 主理人派工原文 | 实施后 git diff 对账（AC-4） |
| `assumption` | A 类可通过脚手架补 evidence 参数修复且不改变被测断言语义（task.report 调用构造点集中，如 test_lease_gate_empirical.py 的 report helper） | 蓝图远 | 实施者验证；推翻条件：负向用例（断言拒绝行为）无法在补 evidence 后保持原断言 |
| `assumption` | 开工时点失败全集仍大致为 83 项（±并行单 B 漂移） | 蓝图远 | step#0 ledger 实采对账；漂移不阻塞，AC-5 甄别 |
| `open-01` | 单 B 落地后 cli/main.py 的 task create 行为是否变化，可能影响 B 类适配方式 | executor | 实施时核单 B 状态；若交叉停手上报主理人（不阻塞建单） |
| `open-02` | C 类（隔离 codegraph 库）根因是脚手架缺陷还是环境缺失（隔离 cw-daemon 二进制不在） | executor | step#3 核实；环境性走豁免流程 |
| `open-03` | F 类中 source-of-truth parity 类断言的「正确期望值」需与当前权威源码逐项核对；若发现生产代码真缺陷则另立单 | executor + reviewer | 逐项核对并在 ledger 记权威依据；疑似缺陷不在本单修 |

## 5. 确认摘要

- 卡片数：1（对账执行卡，6 step）
- 方案对比：4 候选，否决 3
- 风险 top3：① 豁免滥用掩盖真回归（marker+清单+理由+评审四重把关）；② 并行单 B 与 HEAD 漂移（AC-5 双 HEAD 对账 + 文件不相交声明）；③ 环境类失败不可复现（显式豁免流程，禁止静默 skip）
- scope 快照：must 5 条（AC-1..AC-5）；deferred：生产策略修订（C，另立单）、批量删除（B）、全量豁免（D），均否决
