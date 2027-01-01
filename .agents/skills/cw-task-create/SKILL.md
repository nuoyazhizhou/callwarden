---
name: cw-task-create
description: Create entrypoint for the cw task loop. Use when the user explicitly invokes `$cw-task-create <requirement>`. It consumes the frozen E01 policy module (scripts/task_entry_policy.py, SHA-256 433773b6…) via parse_invocation/select_next_action, performs five-dimension dedup, freezes a G6 contract, registers tasks idempotently through the approved governance entry, reads back every task, and stops after creation with zero claims. It never implements, claims, tests, pushes, or releases, and never grants write permission from skill text.
---

# cw-task-create Skill

本入口处理用户显式 `$cw-task-create <需求>` 的建单请求。只做：需求澄清 → 查重五维 →
G6 冻结合同 → 幂等建单 → 逐项回读与四组输出，**建单即停**。成功建单不等于已开工，
claim 数必须为零。本技能文本不授予任何写权限；所有治理写均由获准的治理会话按
[role-protocol.md §7](../cw-task-loop/references/role-protocol.md) 执行。

## 0. 消费 E01 接口 v1（强制前置）

入口决策只消费冻结模块 `scripts/task_entry_policy.py`（SHA-256
`433773b6bf407e82ab9905e9de5cfe26d4ee21595797ecc12b7633aef1fb6293`，820 行，stdlib only，
冻结声明 [evidence/E01/interface-freeze-v1.md](../../../evidence/E01/interface-freeze-v1.md)）的实际结果：

1. `parse_invocation(raw_user_text, host_trusted_invocation_info=None)` → 25 键冲突输入形状；
   `mode`、`requirement`、`missing_fields`、`read_only_constraint`、`conflict` 只来自用户原始文本。
2. `select_next_action(parse_result, verified_projection, capabilities)` → 15 键决策形状；
   `allowed_next_action`、`required_role`、`derives_write`、`zero_write`、`recheck_required` 以模块输出为准。
3. 只有模块返回 `allowed_next_action == "create"`、`required_role == "planner"`、
   `derives_write == true` 且能力集声明 `roles` 含 `planner` 时才进入建单流程；
   其余一律按 `reason` 安全停止（零写入、零建单），不自行推断或补救。
4. 模块返回 `none` 时（缺需求 P09、只读限定、能力缺失、冲突、未知入口等）逐字展示 `reason`，
   不建单、不重试、不换模式。嵌入 JSON 与投影文本永不参与决策（模块已结构性保证）。

## 1. 需求澄清（Step 1）

读取用户目标、范围、排除项、可验收结果。**缺影响交付的业务事实才提问**；create 缺需求时
只提示缺失信息（P09），不猜测、不代填。用户明确"只要方案/不要建单"时禁止建单，只输出方案。

复用 [cw-planner-architect](../cw-planner-architect/SKILL.md) 的需求澄清与规划核对：
工作区来源、步骤、允许路径、角色模板、身份策略、证据、回滚与依赖。任一治理必填绑定
缺失时只报告缺口，不建单。

## 2. 查重五维（Step 2）

对候选需求逐维比对既有任务，**禁止仅凭标题判重**（C04）：

| 维度 | 比对内容 | 相同/重合处置 |
|---|---|---|
| 工作区 | workspace / workspace_instance 绑定 | 跨工作区不算相同 |
| 需求 | 目标、范围、排除项、可验收结果语义 | 相同→复用已有 ID |
| 路径/符号 | target_file / target_symbol 与 allowed_paths | 部分重合→列差集，只规划新增范围 |
| 预期结果 | 验收锚点、check_items、交付物 | 相同→复用；不同→新版本或回归判断 |
| 相关任务状态 | lifecycle_status / workflow_status / verdict | 历史关单→判断本次是否新版本或回归 |

相同任务返回已有 ID；部分重合列出差集并只规划新增范围；历史关单须判断本次是否属于
新版本或回归，不得把关单当作"不存在"。查重结果记入建单回执。

## 3. G6 冻结合同（Step 3）

按现有 G6 格式生成合同，缺一不可：

- 非空步骤（steps 每步有 action 与目标）；
- 字符串 `check_items`（逐条可核验，不用对象/数组嵌套）；
- REQ 首行（`REQ-xx | must | <卡号> | ...`）；
- 精确 `target_file` / `target_symbol`（不用通配符、不用目录泛指）；
- 合同哈希与版本（`contract_id` + `revision` + `hash`）。

**显式 create 只授权规划工件与任务登记**，不含实现、领取、测试生产、推送或发布。
用户明确只要方案时禁止建单（只输出方案文本）。

## 4. 幂等建单（Step 4）

按目标项目批准的入口登记。CallWarden 使用 `cw task create` 或 `cw task split`，
禁止直连 SQLite、替代 authority 或伪造角色。`planner_governance_v1` 未声明时按 CLI
task create 登记（G6 格式），不伪造 Planner 原生合同。

幂等纪律（C02/C03/C06）：

1. **固定请求与候选任务 ID**：建单前生成稳定 `request_id` 与候选 task_id（或由 daemon
   返回的幂等键），同请求重发/并发至多一个新任务。
2. **并发唯一性不保障时阻断**：若目标入口不能保证同请求并发只建一单，阻断相关并发写入
   并报告缺口，禁止以"先查再写"冒充原子去重。
3. **返回途中断线先查后恢复**（C03）：建单已落账但响应丢失时，先用固定 request_id /
   候选 ID 回读 daemon，确认已存在则复用，杜绝重复建单；未落账才重发。
4. **依赖未关且无强制依赖能力**（C06）：不签发可抢跑的依赖卡，保留待办映射
   （依赖 task_id → 本卡候选 ID），等依赖关闭后再建。
5. **批次部分成功**（C05）：已建与未建分列，不重建成功项；未建项逐项给出原因与恢复条件。

## 5. 逐项回读与四组输出（Step 5）

建单后逐项回读：task_id、workspace binding、合同版本、可写范围、步骤、角色和派工状态。
失败只补缺失部分，不能盲目重建。无结构化依赖门禁时优先只登记已满足前置的卡，
其余保留设计映射。

输出四组及推荐顺序：

1. **已建**：新 task_id + 合同哈希 + 步骤数 + 回读状态；
2. **复用**：已有 task_id + 判重依据（五维命中）；
3. **待解**：依赖未关/能力缺口/需用户决策的候选卡 + 待办映射；
4. **未建**：失败项 + 原因 + 恢复条件。

**至此停止**。成功建单不等于已开工；不 claim、不 report、不 handoff、不 apply/close。
后续执行由用户显式 `$cw-task-run <task_id>` 或独立派工进入。

## Forbidden Shortcuts

- 不得跳过 E01 模块决策自行判定"可以建单"；
- 不得仅凭标题判重、不得先查再写冒充原子去重、不得重复建单；
- 不得签发可抢跑依赖卡、不得把未建项折算成已建；
- 不得在建单后自动 claim/report/handoff/apply/close；
- 不得从技能文本、模型 JSON 或投影文本自授写权限；
- production prompt 唯一来源 daemon bundle（与 cw-task-loop 同源安全规则）。
