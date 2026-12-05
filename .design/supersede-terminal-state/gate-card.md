# REQ-SUPERSEDE-TERMINAL · R3 设计门禁卡（四件套）

- 生成时间：2026-12-01 09:57:12 +0800 ｜ HEAD：1f3efd9e ｜ feature：supersede-terminal-state
- 门禁判定：**四件套齐**（方案对比 3 候选、否决理由 2 条、异常矩阵 8 类逐行、未决项三态）→ 可进 R4 建单。

## 1. 方案对比表（≥2，含失效模式）

| 维度 | **A（推荐）关系感知投影修复** | B（写 status 终态化） | C（保留 status + 新动作投影） |
|---|---|---|---|
| 做法 | `evaluate_next_action_inner` 在终态短路后查 `task_supersede_relations`，命中即 `superseded_outcome`；`workflow_status_for` 增 `superseded` 臂 | `task.supersede` 同事务 `UPDATE tasks SET status='superseded'`，evaluator 把该 status 纳入终态短路 | 不改 status，投影跳过并给 `next_action="superseded"` 之类明确动作 |
| 改动文件 | `next_action.rs` + `next_action_test.rs`（1 个源文件） | `task_supersede.rs` + `next_action.rs` + 测试数据回填 | `next_action.rs` + CLI/MCP 消费方核对 |
| 历史卡 | **自动覆盖**（指针已存在，无需回填） | 不覆盖，需一次性回填 `tasks.status` | 自动覆盖 |
| `task list` / `next_action` | 修复（终态投影） | 修复 | 部分修复 |
| `task show` 原始 Status | 仍显示 in_progress（本单范围外） | 显示 superseded | 仍显示 in_progress |
| claim 防重领 | **不防**（claim 只看 status，见 `task_collab_lease.rs:264-274`） | 防（status 非 open/in_progress） | 不防 |
| 优点 | 单点、读面权威、不动写路径与状态机、fail-closed 可证（裸卡无指针仍 BLOCKED）、覆盖历史与未来 | 状态与显示一致、天然防重领 | 不改任何状态语义 |
| 缺点 / 代价 | 原始 status 不变；claim 路径仍可能领到旧卡（若仍有 pending step） | 触碰不可变 task 行、跨 2 文件、需回填、可能扰动 lease/lifecycle 语义 | 引入新 action 枚举，消费方需同步；仅 UX 层 |
| 失效模式 | 若指针被非治理路径伪造 → 裸卡被洗白；缓解：指针仅由 `task.supersede`（adjudicator + reviewer lease + evidence_hash + ledger）写入，且 DB 查询失败上抛不降级 | 回填遗漏/半途失败 → 部分卡仍错；status 新值进入 `workflow_status_for` 的 `unknown` 臂；若 `closed` 卡被 supersede 会从 closed 翻成 superseded | 新 action 值落到消费方 `_ => unknown`；不解决 claim 与 raw status |
| 结论 | ✅ **选它（r2 配套：加 daemon claim 权威防线 + CLI 附加防线，见 AC-6）**：最小修复已报告的派工误导，硬约束可证，历史卡零回填；r1 的「claim 防重领=不防」缺口已由用户裁决纳入同一单修复 | ❌ 否决（本单范围），见 §2；触发条件「旧卡被重复认领实证」已被主理人源码实证命中，但裁决仍选 A+配套而非 B | ❌ 否决，见 §2 |

## 2. 被否决项及理由

- **否决 B（写 status 终态化）**：需要同时改 `task_supersede.rs` 与 `next_action.rs`，还要历史回填（`task_supersede_relations` 已存在但 `tasks.status` 未变的两笔 12-01 实例就是反例）；更关键的是 `task_collab_lease.rs:264-274` 的 claim 门禁只认 status，改写状态会牵动 lease/lifecycle 语义，超出「读面误导」的缺陷范围。**重新考虑的条件**：主理人明确要求 `tasks.status` 与 `task show` 原始 Status 一致，或出现旧卡被重复认领的实证 → 另立单（见 open-01）。
- **否决 C（新动作投影）**：只给一个 `next_action` 文案，既不让 `workflow_status` 脱离 `governance_blocked`，也不阻止 claim；还要给 CLI/MCP 增加新枚举消费分支，收益低于 A。**重新考虑的条件**：产品明确只要「提示已替代」而不要终态语义。

## 3. 异常场景矩阵（8 类逐一过）

| # | 场景 | 结论 |
|---|---|---|
| 1 | 空值 / 缺省 | `task_id` 不存在 → 原 `ERR_TASK_NOT_FOUND_OR_UNAUTHORIZED`（非泄露）；`superseding_task_id` 为空不应由治理写路径产生，若读到空串则原样进 reason，不 panic、不 SQL 拼接 |
| 2 | 无权限 | supersedence 指针查询绑定在当前只读 conn 的任务域内；无指针的历史裸卡继续走 binding/capture 门禁 → `E_WORKSPACE_AUTHORITY_UNAVAILABLE` 或 `BLOCKED`，**不因修复绕过**；`task show` 对无 binding 卡仍报 `E_TASK_BINDING_MISSING`（现场实证） |
| 3 | 重复请求 | 读面 `SELECT ... LIMIT 1` 天然幂等；写面 `task.supersede` 由 `(workspace_instance_id, method, request_id)` ledger 幂等键去重，本单不改 |
| 4 | 冲突 | `closed`/`reverted` 终态短路在前，即使有指针也不被覆盖；替代链成环时只看直接指针、不递归，避免无限回溯；status 与指针不一致时**以指针为准**（指针是治理权威） |
| 5 | 依赖失败 | `task_supersede_relations` 查询失败（SQL/IO/表缺失）→ `infra_error` 上抛，整体 evaluator 失败；**不降级为 BLOCKED**，否则会把裸卡洗成假终态 |
| 6 | 重试 | 纯只读查询，无副作用，重试不放大；不适用退避策略 |
| 7 | 取消 / 恢复 | evaluator 无事务、无写入、无半成品；不适用 |
| 8 | 数据边界 | id 为字符串，只做等值参数化查询与 JSON 透传；超长/非 ASCII/大小写差异不做截断或规范化；`prerequisites` 与 `blocking_conditions` 恒为 `[]` 保字段稳定 |

**硬约束复核**：「不得放宽无合同裸卡的 fail-closed 门禁」= 矩阵 #2 + #4 + #5 + 卡片 1/3 的 `NONE && none` 优先断言共同保证；无 supersedence 指针的裸卡仍 `BLOCKED/governance_blocked`。

## 4. 未决项清单（三态）

| 状态 | 内容 | 责任人 | 验证方式 / 推翻条件 |
|---|---|---|---|
| `confirmed` | 查重结论：supersede 相关历史单全 closed；唯一在途相邻单 `T-1796082531996-faf3cc84` 主题为 review WAIT 映射，不同 | 主理人已只读取证、本角色复读 | `cw task list --limit 500` + `cw task show T-1796082531996-faf3cc84` 原文 |
| `confirmed` | 硬约束：不放宽无合同裸卡 fail-closed；不改 `task.supersede` 门禁；不新增 action 枚举消费面 | 主理人派工原文 | AC-2 / AC-3 反向断言 |
| `confirmed` | 本单不实现、不改源码，只建治理单 | 主理人派工原文 | 本轮无源码 diff |
| `assumption` | supersedence 指针只能由受治理的 `task.supersede` 写入（adjudicator + reviewer lease + evidence_hash + ledger），故「指针存在」等价于「权威终态」 | 蓝图远 | 复核 `handle_task_supersede` 全部 INSERT 路径与 `validate_supersede_domain`：若发现其它写入口，则本方案失效，需改为同时校验 status 与 ledger |
| `confirmed`（r2 推翻原 assumption） | 原 assumption「`workflow_status=superseded` 不触发 CLI/MCP 写门禁」**被主理人源码实证推翻**：`_governance_gate` 仅拦 `governance_blocked`，superseded → 放行 executor lease.acquire/report；daemon claim 只看 status → 旧卡被重领。修复见 AC-6 | 主理人实证 + 蓝图远复读 | `cli/main.py:16029-16085/16630/4982`、`task_collab_lease.rs:264-274` 源码复读 + AC-6 单测 |
| `confirmed`（r2 覆盖原 open-01） | 用户裁决：防重领**现在就做、同一单修**，原 open-01「等实证再另立单（方案 B）」作废。采用 A 的配套：daemon claim 权威防线（查指针）+ CLI 附加防线（superseded 拒绝 executor 写）；方案 B（写 status+回填）仍否决 | 主理人裁决 | AC-6 单测 + CLI gate 单测；不得放宽无指针裸卡 fail-closed；不得破坏 reviewer lease 治理修复前置票 |
| `open-01`（历史，已关闭） | ~~是否另立单做 `tasks.status='superseded'` + 历史回填 + claim 防重领（方案 B）~~ | — | 由上一行 confirmed 覆盖关闭 |
| `open-02` | 两张 12-01 现场旧卡无 binding，`task show` 被 `E_TASK_BINDING_MISSING` 拒绝，端到端证据如何取 | Tester / 主理人 | 优先用治理投影只读取证；是否授权 `attest-lease-workspace-binding` 由主理人决定，本单不擅自补 binding |

## 5. 确认摘要

- 卡片数：3（核心 2 / 叶子 1）
- 方案对比：3 候选，否决 2
- 风险 top4：① 裸卡被洗白（已以指针权威 + DB 错误上抛 + NONE/none 优先三重约束）；② HEAD 漂移覆盖相邻单 review WAIT 修复（实施须基于 1f3efd9e）；③ 现场旧卡无 binding 导致取证受限（open-02）；④ **superseded 卡被重领（r2 新增，AC-6 覆盖：daemon 权威防线 + CLI 附加防线 + reviewer 前置票放行）**
- assumptions：1（指针权威，需写路径复核）；原「superseded 不触发写门禁」assumption 已被 r2 confirmed 推翻
- scope 快照（r2）：must 6 条（AC-1..AC-6，含新增防重领 AC-6）；deferred：方案 B 写 status + 历史回填（原 open-01 作废，改由 AC-6 的指针校验防线覆盖，不写 status）
