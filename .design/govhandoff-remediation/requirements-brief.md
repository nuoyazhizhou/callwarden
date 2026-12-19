# requirements-brief · GOV-HANDOFF 审计整改（REQ-15）

- feature: `govhandoff-remediation`
- R 阶段: R0（需求澄清与分叉判定）
- 生成时间: 2026-12-15（UTC）
- 依据 HEAD: `def7e4f89232e80bedd69973879f6118725226c8`（master，建单前快照；建单时以 daemon 回执时刻实际 HEAD 为准）
- 来源审计卡: `T-1797329735638-34f331e8`（closed/completed，只读引用，不碰历史状态）
- 审计报告: `docs/reports/REQ-15-handoff-evidence-audit.md`（基线 `160c2c0b`，230 行，§6 风险表 R1–R8 + R-F1 勘误）
- 派工: `REQ15-GOVHANDOFF-REMEDIATION`（本卡批次）

## 1. 用户目标（主理人原话裁定）

为已关单审计卡 T-1797329735638-34f331e8 的整改项设计拆卡结构并建整改任务单。
优先级顺序（用户认可）：**R1 → R2 → R6 → R5 → R4 → R3 → R-F1**。

## 2. 整改项清单（摘自审计报告 §6，级别为审计原判）

| # | 风险 | 级别 | 最小整改方向 |
|---|---|---|---|
| R1 | 缺 reviewer_pass/adjudicator_accepted 两条 handoff 事件仍可 apply/close（OBS-001 实测） | 已证·高 | apply 前置校验同 task `reviewer_pass` handoff 事件；close 校验 `adjudicator_accepted`（或由 apply 校验传递） |
| R2 | P3-D 24285 证据原件被覆盖，24288 相对文件名 + 哈希漂移无门禁 | 已证·高 | handoff 落库存绝对路径；同一证据文件跨 handoff 哈希漂移告警或拒绝；评审报告落库后只读归档 |
| R6 | MCP 未暴露 task.handoff（有 RPC 无 MCP 面） | 已证·中 | MCP 面补只读同构写入口或明确 CLI 指引 |
| R5 | verdict 明细不在 task_events（仅 governance_projection.verdicts[] 四字段摘要） | 已证·中 | 读面暴露 verdict 提交事件（verdict_id/phase/reviewer identity 摘要） |
| R4 | reviewer/adjudicator assignment 影子队列（holder 全空，close S6 批量收口） | 已证·中 | 投影区分 lease-driven/claim-driven，或 handoff 事务回填实际执行者 |
| R3 | OBS-001/P3-D/P3-C 三案例无 Tester 站 | 已证·中 | 独立 Tester 只读补验（不碰代码；无原生站不得虚造 assignment，主理人排程 + 显式声明复验方式） |
| R-F1 | 报告 §1.1 事件 24269 时间笔误（07:21:29 应为 07:48:09） | 已证·低 | Executor 文档勘误（新开小卡，不改已回归版本语义；勘误版新 commit） |

R7/R8 低级别观察项：不立卡，留治理维护路径观察（R7 归 Reviewer/Adjudicator 本人归档习惯；R8 结合 R6 修复后观察）。

## 3. 分叉判定

存量仓迭代（精简链）：目标仓库 callwarden 现役，整改项全部有审计报告 §6 支撑，无新需求澄清轮（主理人已定归属与优先级，≤3 轮澄清本轮消耗 0）。

## 4. 复杂度预检结论

- **7 张独立卡，不设父卡。** 理由：各卡均有独立 ownership/scope/AC；父卡无独立交付目标仅作聚合，违背 AGENTS.md 规则 3「仅独立 ownership/scope 挂子任务」的语义；且父卡会引入 S1 子任务全 closed 聚合门禁与 cascade_close 纠缠。批次与依赖由 task-map.md 承载。
- 拆卡依据：每张卡独立目标/负责人/文件白名单；R1/R2/R4 同域（daemon 治理写路径）但主改文件不同（task_collab_lifecycle_apply.rs / task_collab_lifecycle.rs / assignment_queue.rs），按共享构建串行放行；R5（读面）与 R6（Python MCP 面）独立域；R3/R-F1 独立小卡。
- 预计实现时长：R1/R2/R4/R5 各约 1–2 小时（Rust 改动 + 构建 + 正负对照测试）；R6 约 1 小时；R3 约 1 小时（三案例只读复算）；R-F1 < 15 分钟。全部超过单步 45 分钟阈值的卡已拆为多步骤（≥3 步，含独立 test 步）。
- 每张 daemon 代码卡 ≥3 步（fix/implement ×2 + test），符合「≥3 文件或 ≥5 步骤先核验收步骤」的预检要求。

## 5. 范围边界

**允许：**
- daemon Rust 治理写路径整改（R1/R2/R4/R5）、MCP 工具面整改（R6）、只读补验（R3）、单行文档勘误（R-F1）。
- 隔离 worktree 候选模式（先例：cw-govhandoff-t1797329735638）。
- 每卡独立提交、独立验收证据。

**排除：**
- 不授权发布/刷新/安装/重启共享 runtime（daemon 整改须 refresh_shared_runtime.ps1 注入真实 TaskId，届时另行申请维护窗口）。
- 不碰历史任务状态（审计卡及三案例均 closed，只读引用）。
- 不写实现代码（本卡只交付设计与建单；实现归 Executor）。
- R7/R8 不立卡。

## 6. 依赖的外部确认

- 历史任务兼容策略（R1 门禁上线时存量 review 态任务无 handoff 事件的处理）→ 见 contracts.md 未决项 O-1。
- R2 漂移检测「告警 vs 拒绝」→ 见未决项 O-2（默认拒绝，fail-closed）。
