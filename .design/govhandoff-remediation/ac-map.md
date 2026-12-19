# ac-map · GOV-HANDOFF 审计整改（REQ-15）

- feature: `govhandoff-remediation`
- R 阶段: R0/R3（验收地图，随契约冻结）
- 生成时间: 2026-12-15（UTC）
- 依据 HEAD: `def7e4f89232e80bedd69973879f6118725226c8`

## 0. 全局 AC（每张 daemon 代码卡适用，G6 验收前置）

| AC | 内容 | 证据采集方式 |
|---|---|---|
| AC-G1 | 构建成功且二进制含预期改动：`cargo build` 通过；对构建产物做字符串核验（含新增错误码/校验标记），SHA256 记入 evidence | 构建日志 + `strings`/等价核验输出 + sha256sum 回执，落 `evidence/<task_id>/executor/r1/` |
| AC-G2 | 隔离测试通过：`cargo test -p <crate> <新增测试>` 全绿；既有同域测试不破 | 测试原始日志（含测试名与通过计数） |
| AC-G3 | 负例结构化拒绝：每卡指定负例场景必须返回结构化错误（非 panic、非静默放行） | 负例测试代码 + 运行回执（错误码原文） |
| AC-G4 | 正例回归不破：P3-C 全链语义（完整 handoff 链 → apply → close）在隔离环境复演通过 | 正例测试 + 隔离 daemon 复演回执 |
| AC-G5 | 候选验收三件套：固定提交（新 commit）+ 隔离测试 + Reviewer 审查。**本批卡不授权发布/刷新/安装/重启** | git log 回执 + 测试回执 + reviewer verdict |

## 1. R1 卡 AC（apply/close 门禁读 handoff 事件）

| AC | 内容 | 证据采集方式 |
|---|---|---|
| AC-R1-1 | review 态 `task.apply` 前置校验：同 task 必须存在 `reviewer_pass` handoff_structured 事件，缺失时结构化拒绝（新增错误码语义：缺正式交接） | 负例测试：复演 OBS-001 场景（verdict 在账 + reviewer 作用域 lease 有效 + **无** reviewer_pass 事件）→ apply 必须拒绝；断言错误码与 fail-closed 时机（任何写入前） |
| AC-R1-2 | close 前置校验 `adjudicator_accepted`（或由 apply 校验传递，方案见 contracts.md C-R1）：applied→closed 与 review→closed 两条路径均覆盖 | 负例测试：无 adjudicator_accepted 事件时 close 结构化拒绝 |
| AC-R1-3 | P3-C 全链回归：完整 handoff 链（executor_ready_for_review → reviewer_pass → adjudicator_accepted）时 apply/close 不受影响 | 正例测试：按 P3-C 事件序列构造隔离夹具，apply/close 成功 |
| AC-R1-4 | 豁免路径可审计：如实现显式豁免参数，豁免必须写入 task_events（verdict_waiver 同款审计落账），绝不静默放行 | 豁免测试 + task_events 读回断言 |

## 2. R2 卡 AC（handoff 证据落库规范）

| AC | 内容 | 证据采集方式 |
|---|---|---|
| AC-R2-1 | handoff 事件落库 evidence_path 为绝对路径（daemon 规范化，拒绝裸相对文件名） | 测试：提交相对文件名 handoff → 结构化拒绝或规范化落库断言（方案见 contracts.md C-R2） |
| AC-R2-2 | 同一证据文件跨 handoff 哈希漂移检测：同 task 后续 handoff 引用同路径但 hash 变化时告警或拒绝 | 负例测试：复演 P3-D 场景（handoff 修改 evidence 文件后再次 handoff）→ 断言漂移被拦截/告警 |
| AC-R2-3 | 评审报告落库后只读归档语义：handoff 后对已归档 evidence 文件的再修改在下次 handoff/apply 时可检出 | 测试 + 归档目录断言 |
| AC-R2-4 | 历史事件不追溯改写：新增校验只对新 handoff 生效，历史 handoff_structured 事件保持不可变 | 测试：历史事件读回与整改前一致 |

## 3. R6 卡 AC（MCP 面 task.handoff）

| AC | 内容 | 证据采集方式 |
|---|---|---|
| AC-R6-1 | MCP 工具注册表（server/tools/_categories.py task 类别）声明 task_handoff 工具；实现与 RPC task.handoff 同构（参数透传、错误码一致） | registry 快照 + 工具调用回执（隔离 daemon） |
| AC-R6-2 | CLI 指引：工具描述含 CLI 等价命令（`cw task handoff`）与 workspace 解析注意项（R8 观察项缓解） | 工具描述文本断言 |
| AC-R6-3 | registry 一致性测试通过：MCP 工具命名/类别清单测试（tests/test_mcp_tools_naming.py 或同域）不破 | 测试日志 |

## 4. R5 卡 AC（verdict 读面）

| AC | 内容 | 证据采集方式 |
|---|---|---|
| AC-R5-1 | verdict 提交事件可读：task.events 或专用读面能读出 verdict 提交（verdict_id/phase/reviewer identity 摘要） | 隔离 daemon：verdict.submit 后 task.events 读回断言 |
| AC-R5-2 | OBS-001/P3-D 语义可对齐：事件流层面可读出 verdict 与 handoff 对齐关系（审计 §4.1 缺口闭合） | 按两案例事件序列构造夹具读回 |
| AC-R5-3 | 历史只读兼容：不改变 task_verdict_events 既有行；新增投影为 append-only 或读面 join | 测试断言历史行不变 |

## 5. R4 卡 AC（assignment 影子队列）

| AC | 内容 | 证据采集方式 |
|---|---|---|
| AC-R4-1 | assignment 投影区分 lease-driven/claim-driven，或 handoff 事务回填实际执行者身份（agent_id/session） | 测试：handoff 后 assignment 读回断言 holder/执行者字段 |
| AC-R4-2 | 独立性/执行者查询与 lease 事件交叉一致：以 assignment 判执行者的查询结果与 lease 事件证明一致 | 交叉核对测试（assignment vs lease_list_events） |
| AC-R4-3 | close S6 收口语义不破：finalize_task_assignments 仍收敛全部 active assignment，且保留实际执行者记录 | 既有 close 测试 + 新断言 |

## 6. R3 卡 AC（三案例 Tester 只读补验）

| AC | 内容 | 证据采集方式 |
|---|---|---|
| AC-R3-1 | 三案例（OBS-001 T-1797319854579-97f1d64c / P3-D T-1797319853748-666ccba4 / P3-C T-1797300807963-f52d2118）各完成一次独立 Tester 同版只读补验 | 每案例一份复验回执，落 `evidence/T-1797329735638-34f331e8/tester/r1/`（或主理人指定位置） |
| AC-R3-2 | Tester 身份/租约要求：独立 agent_id/instance/session；如 daemon 无原生 tester 路由则**不虚造 assignment**，复验方式在派工说明中显式声明（先例：审计卡 tester/r1 模式） | 身份注册回执 + 派工说明文本 |
| AC-R3-3 | 只读补验：不碰代码、不改历史任务状态、不产生写路径事件 | 复验脚本只读声明 + 回执 |
| AC-R3-4 | 复验内容：同版证据 SHA256 复算、事件流核对、门禁语义复核（与审计报告 §1–§3 对照） | 复算记录 + 差异清单（应为零差异或列缺口） |

## 7. R-F1 卡 AC（文档勘误）

| AC | 内容 | 证据采集方式 |
|---|---|---|
| AC-RF1-1 | 报告 §1.1 事件 24269 时间由 07:21:29 更正为 07:48:09，单文件单行修改 | diff（1 行） |
| AC-RF1-2 | 勘误版新 commit（不改已回归版本 f20f741c… 的语义） | git log 回执 |
| AC-RF1-3 | 验收：SHA256 重算 + 事件 24269 epoch 换算复核（authoritative_timestamp → UTC 07:48:09） | 复算脚本输出 + epoch 换算记录 |

## 8. 人工 AC 冻结说明

- AC-R3-2/3/4 为人工/半自动 AC，判据已在冻结时写明（复验回执格式对照审计卡 executor/r1 证据清单）。
- AC-G1 的二进制字符串核验方法：构建后对 daemon 二进制执行字符串检索（新增错误码字面量），命中即通过；方法与判据随卡冻结，执行时不得改判据。
