# REQ-REVISE-IDENTITY-POLICY · gate-card.md（设计门禁四件套）

- feature：contract-revise-identity-gate ｜ R 阶段：R3 门禁 ｜ 生成时间：2026-12-01 13:25 +0800 ｜ 依据 HEAD：2e8d991
- 门禁判定：**四件套齐**（方案对比 3 候选、否决 2、异常矩阵 8 类、未决项三态）→ 可进 R4 建单。

## 1. 方案对比表（≥2，含失效模式）

| 维度 | **A（推荐）daemon 写入点门禁 + CLI 预检（槽位硬门禁 + 显式 legacy 重锚豁免）** | B（全量 fail-closed：缺槽位一律拒 + Unresolved 链禁止一切 revise） | C（仅 CLI 预检，daemon 不动） |
|---|---|---|---|
| 做法 | handle_task_contract_revise（:1181-1201 块）追加拒绝臂：缺槽位 → E_CONTRACT_IDENTITY_POLICY_MISSING；Unresolved 链可显式声明 legacy_identity_v1 重锚；CLI :6355 后加同语义预检 | daemon 与 CLI 均无条件拒绝缺槽位 envelope，且 Unresolved 链整体禁止 revise | 只在 cli/main.py 加预检 |
| 覆盖面 | 全（RPC 直调也被 daemon 拦） | 全 | 仅 CLI 路径 |
| legacy 兼容 | 健康 legacy 链 revise 能力保留（多一个必填槽位，与 create 口径一致）；broken 链可显式重锚解锁 | **broken legacy 链永久冻结**（连显式声明都不收） | broken 链继续被污染（daemon 无门禁） |
| 洗白风险 | 无（缺槽位零放行；重锚必须显式） | 无 | 高（绕过 CLI 即敞口） |
| 改动面 | task_collab_contract.rs（一处块内追加）+ cli/main.py（一处分支内追加）+ 双侧测试 | 同 A 改动面但少了重锚臂 | 仅 cli/main.py + 测试 |
| 失效模式 | Unresolved+legacy 重锚被滥用为降级通道 → 缓解：仅允许显式 legacy_identity_v1，role_worker 升级仍走全凭据门禁；若评审认为重锚也须 reviewer lease，属收紧可后续修订 | broken 链只能走 bootstrap/supersede 修复，编排成本高，且违背派工约束「不破坏既有 legacy 任务的 contract-revise 能力」 | MCP/RPC 直调 `task.contract_revise` 完全绕过；「左移到写入时」未达成 |
| 结论 | ✅ **选它**：唯一同时满足「fail-closed 左移 + legacy 能力保留 + 不洗白」三约束的方案 | ❌ 否决，见 §2 | ❌ 否决，见 §2 |

## 2. 被否决项及理由

- **否决 B（全量 fail-closed）**：Unresolved 链（含 pre-P0-L 历史无槽位 revision）将被永久禁止 revise，修复只能走 contract-bootstrap/supersede 治理路径，直接违反派工约束「不破坏既有 legacy 任务的 contract-revise 能力」。**重新考虑的条件**：主理人裁决「broken 链一律走治理修复、revise 不承担重锚职责」——若裁决，A 的重锚臂删除即可退化为 B，改动局部。
- **否决 C（仅 CLI 预检）**：写入权威在 daemon（CLI 本地 fallback 被显式禁止，:6372-6379），CLI 预检可被 RPC 直调绕过；r2 失误的落库点正是 daemon `handle_task_contract_revise`。「fail-closed 左移到写入时」的「写入」即 daemon append，预检只是 UX 层。**重新考虑的条件**：无——除非 daemon 权威写点架构变更。

## 3. 异常场景矩阵（8 类逐一过）

| # | 场景 | 结论 |
|---|---|---|
| 1 | 空值 / 缺省 | envelope 无 `identity_policy`/`identity_policies` 键 → E_CONTRACT_IDENTITY_POLICY_MISSING（新臂）；值为空串/纯空白/非字符串 → `parse_identity_policy` 既有 fail-closed（ERR_POLICY_REQUIRED/MISMATCH）不变；envelope 非 object 由既有 :6349-6355 / daemon envelope 校验拦截 |
| 2 | 无权限 | 门禁追加在既有 reviewer lease / worker 凭据 / adjudicator 校验之后同事务内，不改变任何授权判定；CLI 预检不做权限判定（只做本地格式校验），失败 RC=2 对齐既有 :6345 口径 |
| 3 | 重复请求 | ledger `(workspace_instance_id, method, request_id)` 幂等不变；被拒请求走既有参数校验失败路径（err 返回，不写 success response）；重试语义与现状一致——**精确 ledger 记录行为留实施核实（open-01）** |
| 4 | 冲突 | `expected_previous_hash` 链校验先行不变；新臂在 hash 校验后、append 前执行，无半写；append-only 链拒绝后零污染（对齐既有负矩阵 :1479-1491 口径） |
| 5 | 依赖失败 | `get_current_task_contract_policy` SQL 失败 → internal_error 上抛（既有语义，:1281-1284），不降级放行 |
| 6 | 重试 | 拒绝无副作用；同一 envelope 重复提交得到同一拒绝（确定性）；修正 envelope 后重试正常 |
| 7 | 取消 / 恢复 | 单事务内校验+append，失败整事务回滚，无半成品 |
| 8 | 数据边界 | policy 值仅与 legacy_identity_v1/role_worker_v1 等值比较，trim 后空串即非法（parse_identity_policy 既有语义）；未知 policy 值 → 既有 ERR_POLICY_MISMATCH，不新增枚举 |

**硬约束复核**：不破坏既有 legacy 任务 revise 能力 = A 的健康链保留 + broken 链显式重锚；不洗白无效 envelope = 缺槽位零放行（矩阵 #1）+ 重锚必须显式；不改 claim 侧权威语义（task_collab.rs:1276-1316 只读引用，零改动）。

## 4. 未决项清单（三态）

| 状态 | 内容 | 责任人 | 验证方式 / 推翻条件 |
|---|---|---|---|
| `confirmed` | r2 失误精确路径：current=Some(legacy)+new=None 落库 → Unresolved → claim fail-closed；与 r3 envelope source_provenance 自述互证 | 本角色源码复读（task_collab_contract.rs:1181-1201、task_collab.rs:1276-1316、contract-r3-envelope.json） | requirements-brief.md 核实段 |
| `confirmed` | 实施基线 HEAD 2e8d991，不得覆盖并行提交 | 主理人派工原文 | 实施前 git rev-parse 对账 |
| `confirmed` | 与单 A 互相独立无阻塞（cli/main.py 分支不相交） | 主理人派工原文 + 本角色文件级核对 | 两单 allowed_edit_scope 对账 |
| `confirmed` | 新错误码定名 E_CONTRACT_IDENTITY_POLICY_MISSING（daemon 与 CLI 同码） | 主理人派工建议 + 本角色采纳 | AC-1/AC-4 断言 |
| `assumption` | Unresolved 链 + 显式 legacy_identity_v1 重锚视为合规修复而非洗白（先例：T-1796 r3 以显式恢复 legacy 修复 r2） | 蓝图远 | reviewer 评审复核；推翻条件：主理人裁决 broken 链一律走 bootstrap/supersede（届时删重锚臂退化为方案 B） |
| `open-01` | 被拒 revise 请求在 operation ledger 的精确记录行为（是否写 dedupe 记录、重试是否 replay 拒绝）——现状语义待实施者在实现时核实并在证据中写明；拒绝行为本身已定，不阻塞设计 | 实施者 / Tester | 实现时读 dedupe 分支（:1114-1131）+ 补一条重试断言 |
| `open-02` | `task_collab_contract.rs` 当前有并行在途修改（git status M，非本派工所为）；单 B 实施放行前须主理人确认该改动已合并或与本单无冲突 | 主理人 | 放行前 `git status`/`git log` 对账 |

## 5. 确认摘要

- 卡片数：3（核心 2 / 测试证据 1）
- 方案对比：3 候选，否决 2
- 风险 top4：① 重锚豁免被滥用为降级通道（已以「仅显式 legacy」约束）；② 并行在途修改冲突（open-02，放行前置）；③ 健康 legacy 链 revise 输入变更需告知存量调用方（envelope 必须带槽位，contract 卡 C1 兼容声明）；④ cli/main.py 同文件相交单 A（分支不相交，实施顺序无约束但 diff 须互不触碰）
- scope 快照：must 6 条（AC-1..AC-6）；deferred：claim 侧语义改造（不需要）、bootstrap 路径同款门禁（同缺口理论存在，本单不做，见 open-03 备忘——bootstrap 在 create 事务内已有 resolve fail-closed，实际暴露面小）
