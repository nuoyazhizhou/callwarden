# contracts · GOV-HANDOFF 审计整改（REQ-15）

- feature: `govhandoff-remediation`
- R 阶段: R3（契约与基线，设计门禁四件套）
- 生成时间: 2026-12-15（UTC）
- 依据 HEAD: `def7e4f89232e80bedd69973879f6118725226c8`（建单基线；建单时以 daemon 回执时刻实际 HEAD 为准）

## 0. 设计门禁四件套

### 0.1 方案对比（每卡 ≥2，含优缺点与失效模式）

**C-R1（apply/close 门禁读 handoff 事件）**
- 方案 A：apply 与 close 各自独立校验全部所需 handoff 事件（apply 查 reviewer_pass；close 查 reviewer_pass + adjudicator_accepted）。
  - 优点：fail-closed 对称，close 不信任 apply 的历史判断；review→closed 直跳路径同样全覆盖。
  - 缺点：close 多一次查询；与 S4 注释「applied→closed 已在 apply 把关」的既有语义有少量重复。
  - 失效模式：若 handoff 事件查询索引缺失，close 延迟增加（量级可忽略，task_events 按 task_id 索引）。
- 方案 B：apply 校验 reviewer_pass 并传递标记；close 仅校验 adjudicator_accepted。
  - 优点：最少查询。
  - 缺点：review→closed 直跳（绕过 apply）时 reviewer_pass 无门禁——正是 OBS-001 的放行形态之一，方案 B 在该路径失效。
- **选定：A**（对称独立校验，两条进入路径全覆盖）。理由：OBS-001 的实测放行形态要求 close 侧独立 fail-closed；重复查询成本可忽略。

**C-R2（handoff 证据落库规范）**
- 方案 A：evidence_path 规范化为绝对路径落库 + 跨 handoff 哈希漂移**拒绝**（同 task 同路径后续 handoff hash 不一致即 E_* 拒绝，除非显式声明新版本）。
  - 优点：fail-closed；P3-D 24285→24288 漂移形态被直接拦截。
  - 缺点：合法的报告改版（如补治理回执节）会被拦截，需显式版本声明路径。
  - 失效模式：历史已漂移事件不追溯（只对新 handoff 生效），P3-D 历史缺口保持列缺（与审计 §2.1 判定一致）。
- 方案 B：仅告警不拒绝（handoff 成功但写告警事件）。
  - 优点：不阻断合法改版。
  - 缺点：P3-D 已证告警形态无效——漂移实际发生且无任何拦截记录。
- **选定：A（拒绝）**，附显式改版声明出口（evidence 声明新版本 + 理由，落审计事件）。理由：审计 §2.2 判定「daemon 未对哈希漂移做任何告警或拦截」，最小整改必须闭环到拦截。
- 附加（两方案共有）：评审报告落库后只读归档语义——归档路径由 daemon 在首次 handoff 时钉死，后续 handoff 引用同一归档路径。

**C-R6（MCP 面 task.handoff）**
- 方案 A：MCP 暴露 task_handoff 同构写入口（参数透传 RPC task.handoff，错误码一致）。
  - 优点：Reviewer/Adjudicator 不依赖 CLI workspace 解析即可完成正式交接（R8 观察项根因缓解）。
  - 缺点：MCP 写入口需与 CLI 写路径同权治理（lease/fencing 参数透传），实现面略大。
  - 失效模式：若 MCP 网关 profile 未含 task 类别写工具，需同步 profile 配置。
- 方案 B：仅写 CLI 指引文档（不改 MCP 面）。
  - 优点：零代码改动。
  - 缺点：R8 已证 CLI workspace 误解析是实际障碍，文档不能消除障碍。
- **选定：A + 指引**（工具描述含 CLI 等价命令与注意项）。

**C-R5（verdict 读面）**
- 方案 A：verdict.submit 同事务追加 `verdict_submitted` 事件到 task_events（append-only）。
  - 优点：task.events 消费方直接可见 verdict 提交时刻；审计 §4.1 缺口在事件流层面闭合。
  - 缺点：改变 task_events 事件序列（新增 reason_code），下游按 reason_code 白名单消费的查询需兼容（新 code 不影响既有白名单查询）。
  - 失效模式：历史 verdict 无事件行（append-only 不追溯），读面需 join task_verdict_events 补历史。
- 方案 B：读面 join（task.events 返回时合并 task_verdict_events 摘要）。
  - 优点：零写入改动。
  - 缺点：task.events 的原始事件流语义被污染（读时合成非账本事实）。
- **选定：A + 读面兼容**（新事件为权威，历史行读面 join 补齐）。

**C-R4（assignment 影子队列）**
- 方案 A：handoff 事务回填实际执行者身份（complete_assignments 的 reason JSON 增加 holder_agent_id/holder_session_id = 实际持有 lease 的身份）。
  - 优点：以 assignment 判执行者/独立性的查询直接可用，无需交叉 lease。
  - 缺点：改事件投影 schema（reason JSON 增字段），旧消费方需兼容（JSON 增字段向后兼容）。
- 方案 B：仅投影标注 lease-driven/claim-driven（读面标注，不改写入）。
  - 优点：写入零改动。
  - 缺点：独立性查询仍须交叉 lease 事件（审计 §4.2 的痛点不消）。
- **选定：A + B**（回填 + 投影标注），close S6 收口语义不变（finalize_task_assignments 只追加记录，不丢收敛）。

### 0.2 被否决方案的理由（汇总）

| 被否决 | 理由 |
|---|---|
| C-R1 方案 B（close 只查 adjudicator_accepted） | review→closed 直跳路径无 reviewer_pass 门禁，复刻 OBS-001 放行形态 |
| C-R2 方案 B（仅告警） | P3-D 实测漂移已发生且无拦截，告警形态已被证伪 |
| C-R6 方案 B（仅 CLI 指引） | R8 观察项表明 CLI workspace 误解析是实际障碍，文档不消除障碍 |
| C-R5 方案 B（仅读面 join） | 读时合成非账本事实，污染 task.events 原始语义 |
| C-R4 方案 B（仅读面标注） | 独立性查询仍须交叉 lease，审计 §4.2 痛点不消 |
| R1 扩展 verdict 门禁替代（不新增 handoff 校验） | verdict 在账 ≠ handoff 已发生（OBS-001 即 verdict 在账而两条 handoff 全缺），语义不等价 |
| R3 新增 daemon 原生 tester 路由（改代码） | 超出「最小整改」边界；协议要求的是补验证据，不是新路由；无原生站时显式声明复验方式即可（先例：审计卡 tester/r1） |

### 0.3 异常场景矩阵（8 类）

| # | 场景 | 触发条件 | 预期行为 | 归属卡 |
|---|---|---|---|---|
| 1 | 并发写 | 两个 apply/close 同时进入 | SQLite 事务串行化（unchecked_transaction/begin_immediate），后到者在前者提交后重读门禁状态；两事务均 fail-closed 评估 | R1 |
| 2 | 校验超时/查询失败 | handoff 事件查询异常 | 按协议 fail-closed 上抛（internal_error），不静默放行（同 verdict 门禁 :43-45 模式） | R1/R2/R5 |
| 3 | 部分失败 | 门禁通过但事件写入失败 | 事务整体回滚（单事务原子性），task 状态不变 | R1/R2/R4/R5 |
| 4 | 回滚 | 整改卡验收失败 | 隔离 worktree + git revert 单卡提交；共享 runtime 未刷新，无需回滚基础设施 | 全部 |
| 5 | 幂等/重放 | 同 request_id 重复 handoff/apply | 既有 check_dedup + handoff ledger replay（:2081-2119）语义不变 | R1/R2 |
| 6 | 权限/身份 | 非 reviewer 作用域 lease 调 apply；handoff identity 与 from_role 不符 | 既有门禁拦截（E_LEASE_NOT_FOUND / E_HANDOFF_ROLE_IDENTITY_MISMATCH），R1/R2 不弱化 | R1/R2 |
| 7 | 数据损坏 | evidence 文件在 handoff 间被覆盖 | R2 漂移检测拒绝（或显式新版本声明），P3-D 形态闭环 | R2 |
| 8 | 降级/兼容 | 存量 review 态任务无 handoff_structured 事件；旧库无新列 | 显式豁免参数（verdict_waiver 同款审计落账）+ 状态截止线（门禁上线后进入 review 的任务才强制）；历史任务不追溯 | R1/R2 |

### 0.4 未决项三态

| # | 未决项 | 状态 | 阻塞/验证方式 |
|---|---|---|---|
| O-1 | R1/R2 历史兼容：门禁上线时存量 review 态任务无 handoff 事件 | **assumption**（默认：状态截止线 + 显式豁免落账，豁免须主理人批准） | 阻塞 R1/R2 实现细节；Executor 实现前由主理人对 assumption 表态；验证：豁免路径测试 + task_events 审计断言 |
| O-2 | R2 漂移检测「拒绝 vs 告警」 | **assumption**（默认：拒绝 + 显式改版声明出口） | 不阻塞（ac-map AC-R2-2 已按拒绝写判据）；主理人可在 Executor 开工前改选告警，届时修订 AC |
| O-3 | cw 代码图谱权威锚定未执行（MCP 通道 workspace 不匹配） | **open** | 不阻塞建单（源码实读双重依据）；Executor 开工前用 cw 图谱复核符号定位 |
| O-4 | R6 MCP 工具 profile 归属（core/graph/security/all） | **assumption**（默认：随 task 类别既有 profile，Executor 按 _categories 现模式定） | 阻塞 R6 实现细节；验证：registry 一致性测试 |
| O-5 | daemon 整改发布（refresh_shared_runtime.ps1 注入真实 TaskId） | **confirmed**（本批卡不授权发布，届时另行申请维护窗口） | 不阻塞建单与实现；阻塞任何共享 runtime 刷新动作 |
| O-6 | R3 三案例已 closed，补验对象为历史证据、结论不改历史状态 | **confirmed**（审计 §5 已明确） | 不阻塞；Tester 卡派工说明须显式声明复验方式 |
| O-7 | R-F1 勘误不改已回归版本 f20f741c… 语义、勘误版新 commit | **confirmed**（主理人原话） | 不阻塞 |

## 1. 每卡合同（contract 卡片）

通用条款（全部卡适用）：
- 候选验收 = 固定提交（新 commit）+ 隔离测试 + Reviewer 审查（AC-G5）。
- **本批卡不授权发布/刷新/安装/重启共享 runtime**（O-5）。
- 隔离 worktree 候选模式（先例：cw-govhandoff-t1797329735638）；每棒显式通知 task_id、step_id、接棒人及下一动作。
- 证据落 `evidence/<task_id>/executor/r1/`（或主理人指定位置），含构建/测试/复算原始回执。
- 禁止合并、推送、部署。

### C-R1 · apply/close 门禁读 handoff 事件
- target_file（白名单）: `rust_ext/src/daemon/task_collab_lifecycle_apply.rs`；测试: `rust_ext/src/daemon/task_collab_tests_verdict_gate.rs`（或同域新测试文件，Planner 授权随卡）
- 入参: task_id + 既有 apply/close 参数（不改签名）
- 出参: 既有响应结构；新增拒绝路径返回结构化错误码（命名归 Executor，语义 = 缺正式 handoff 交接）
- 异常路径: 无 reviewer_pass 时 apply 拒绝；无 adjudicator_accepted 时 close 拒绝；查询失败 fail-closed；豁免落账（O-1）
- 校验归属: daemon apply/close 事务内（写入前）
- 测试要点: AC-R1-1～4（OBS-001 负例复演 / P3-C 正例回归 / 豁免审计）
- 回滚: git revert 单卡提交
- 后续 owner: Executor 实现 → Reviewer 审查 → Tester 复验 → Adjudicator 裁决

### C-R2 · handoff 证据落库规范
- target_file: `rust_ext/src/daemon/task_collab_lifecycle.rs`；测试: 同域测试文件（Planner 授权随卡）
- 入参/出参: task.handoff 既有 envelope（不改字段名；evidence_path 值规范化）
- 异常路径: 相对路径拒绝或规范化（AC-R2-1 判据随 Executor 实现细化，取其一并在测试断言）；漂移拒绝（AC-R2-2）；历史不追溯（AC-R2-4）
- 测试要点: P3-D 负例复演（handoff 后改 evidence 文件 → 下次 handoff/apply 拦截）
- 回滚: git revert
- 依赖: 与 R4 同文件不同函数段，R2 先行（批次 B2）

### C-R6 · MCP 面 task.handoff
- target_file: `server/tools/_categories.py`、`server/tools/tools_task.py`；测试: `tests/test_mcp_tools_naming.py`（或同域）
- 出参: task_handoff 工具（同构透传 RPC task.handoff）
- 异常路径: RPC 错误码原样透传；registry 一致性测试守门
- 测试要点: AC-R6-1～3
- 回滚: git revert

### C-R5 · verdict 读面
- target_file: `rust_ext/src/daemon/task_collab_verdict.rs`（写事件）、`rust_ext/src/daemon/task_collab_query.rs`（读面）；测试: 同域测试文件
- 异常路径: 历史行 join 兼容；新 reason_code 不破坏既有白名单查询
- 测试要点: AC-R5-1～3（OBS-001/P3-D 事件序列夹具）
- 回滚: git revert

### C-R4 · assignment 影子队列
- target_file: `rust_ext/src/daemon/assignment_queue.rs`、`rust_ext/src/daemon/task_collab_lifecycle.rs`（handoff 事务段）；测试: 同域测试文件
- 异常路径: JSON 投影增字段向后兼容；close S6 收口语义不变（AC-R4-3）
- 测试要点: AC-R4-1～3（assignment vs lease 事件交叉一致）
- 回滚: git revert
- 依赖: R2 先行（同文件 handoff 事务段，批次 B4）

### C-R3 · 三案例 Tester 只读补验
- target_file: `evidence/T-1797329735638-34f331e8/tester/r1/`（新建回执，不碰代码）
- 身份要求: 独立 agent_id/instance/session；如无原生 tester 路由则不虚造 assignment，派工说明显式声明复验方式（先例：审计卡 tester/r1 模式）
- 异常路径: 证据缺失/复算失配 → 列缺口不拼凑（审计 §2.1 同款纪律）
- 测试要点: AC-R3-1～4
- 回滚: 不适用（只读新增文件）

### C-R-F1 · 文档勘误
- target_file: `docs/reports/REQ-15-handoff-evidence-audit.md`（单文件单行）
- 异常路径: 无（单行替换 07:21:29 → 07:48:09）
- 测试要点: AC-RF1-1～3（SHA256 重算 + epoch 换算复核）
- 回滚: git revert 单行提交

## 2. 基线冻结

- 建单基线 HEAD: `def7e4f89232e80bedd69973879f6118725226c8`（master 工作区有并行会话活跃，各卡 Executor 开工时以 daemon 投影 + 当时 git HEAD 复核；task_id 与 daemon 绑定为权威）。
- 审计报告语义基线: `160c2c0b8a82d7bd3c74dbf0672dd36eb0e8b9e0`（只读引用，不改）。
