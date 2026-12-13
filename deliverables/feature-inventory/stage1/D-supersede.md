# Stage1 提取：D-supersede

处理文件数：19

## 已处理文件

- .design/supersede-terminal-state/requirements-brief.md
- .design/supersede-terminal-state/mindmap.md
- .design/supersede-terminal-state/flowchart.md
- .design/supersede-terminal-state/ac-map.md
- .design/supersede-terminal-state/contracts.md
- .design/supersede-terminal-state/gate-card.md
- .design/supersede-terminal-state/task-map.md
- .design/supersede-terminal-state/symbol-anchor.md
- .design/supersede-terminal-state/contract-r2-evidence.md
- .design/supersede-terminal-state/contract-r3-evidence.md
- .design/supersede-terminal-state/end-to-end-evidence.md
- .design/supersede-terminal-state/evidence/review-r3-receipt.md
- .design/supersede-terminal-state/evidence/T-1796090376982-888a4f2c/SUMMARY.md
- .design/supersede-terminal-state/evidence/T-1796090376982-888a4f2c/evidence-AC-01.md
- .design/supersede-terminal-state/evidence/T-1796090376982-888a4f2c/evidence-AC-02.md
- .design/supersede-terminal-state/evidence/T-1796090376982-888a4f2c/evidence-AC-03.md
- .design/supersede-terminal-state/evidence/T-1796090376982-888a4f2c/evidence-AC-04.md
- .design/supersede-terminal-state/evidence/T-1796090376982-888a4f2c/evidence-AC-05.md
- .design/supersede-terminal-state/evidence/T-1796090376982-888a4f2c/evidence-AC-06.md

## 功能点

| 功能点 | 状态 | 来源文档 | 备注/证据 |
|---|---|---|---|
| supersede 指针终态投影（`evaluate_next_action_inner` 终态短路：指针命中 → decision=COMPLETE / action=NONE / next_action=finalize / workflow_status=superseded，先于规则 1/3/4） | 已实现 | requirements-brief.md；mindmap.md；flowchart.md；contracts.md；symbol-anchor.md；end-to-end-evidence.md；evidence-AC-01.md | 提交 7971fdb；两笔 12-01 实例 live 投影复验（修复前 governance_blocked/none → 修复后 superseded/finalize，routing.reason 含 superseding_task_id）；AC-1 PASS |
| `superseded_outcome` 新增 outcome（非 ASCII/超长 id 原样透传、替代链成环只取直接指针不递归） | 已实现 | flowchart.md；contracts.md；symbol-anchor.md；evidence-AC-04.md | 提交 7971fdb；AC-4 PASS（3 个单测 + 实现层核对单跳 SELECT LIMIT 1） |
| `workflow_status_for` 增 superseded 投影臂（NONE+none 优先分支保持最前，防裸卡被状态标签洗白） | 已实现 | mindmap.md；contracts.md；symbol-anchor.md；evidence-AC-02.md；evidence-AC-03.md | 提交 7971fdb；AC-2/AC-3 PASS；与相邻单 review+WAIT→review_pending 臂互不干扰 |
| 单元测试与回归（5 个新用例 + setup_supersede_pointer helper；next_action 51 / lease 123 / task_loop 273 全绿） | 已实现 | task-map.md；flowchart.md；end-to-end-evidence.md；evidence-AC-03.md | 提交 1e9c11d；六条件判定全部满足；closed/reverted 终态短路与裸卡 BLOCKED 断言零变化 |
| AC-6 防重领 daemon 权威防线（claim status 检查后查指针，命中即拒 `E_TASK_SUPERSEDED_CLAIM_FORBIDDEN`） | 已实现 | contracts.md；end-to-end-evidence.md；evidence-AC-06.md | 提交 e513e5b；部署 2e8d991 后 live 复验两旧卡 claim 全拒（闭合 executor §8-1 遗留）；无指针裸卡 claim 零变化 |
| AC-6 防重领 CLI 附加防线（`_governance_gate` superseded 拒绝臂 `E_TASK_SUPERSEDED_WRITE_FORBIDDEN`） | 已实现 | contracts.md；end-to-end-evidence.md；evidence-AC-06.md | 提交 2e8d991；live 验证两卡 executor lease.acquire 全拒；单测未补（见「CLI gate 单测补测」行） |
| reviewer lease 前置票放行守卫（superseded 卡对 reviewer 放行，治理修复路径不自锁） | 已实现 | contracts.md；end-to-end-evidence.md；evidence-AC-06.md | live：reviewer acquire（fencing 3→4）→ release 成功（持锁 21s） |
| AC-1..AC-6 端到端验收与独立评审 | 已实现 | ac-map.md；task-map.md；end-to-end-evidence.md；review-r3-receipt.md；SUMMARY.md | tester 总判定 AC-1..AC-6 全部 PASS、BLOCKED 0、GAP 1 条 info；独立评审 verdict pass（V-43d61166…，5 条偏差全 info） |
| AC-5 版本锚点与消费方核对（git 对账 + CLI/MCP 消费面核对） | 已实现 | ac-map.md；evidence-AC-05.md | 7 个提交 merge-base 祖先对账全过；相邻单语义未被覆盖；MCP 投影只读透传、无第二处写门禁 |
| contract r1→r2 修订（防重领纳入同一单，AC 3→6 条、scope 3→6 文件，append-only） | 已实现 | gate-card.md；task-map.md；contract-r2-evidence.md | 用户裁决「现在就防重领」，原 open-01 作废；r2 由 adjudicator 持独立 reviewer lease 提交 |
| contract r2→r3 修订（identity_policy 显式恢复 legacy_identity_v1 解锁 claim；AC-5 锚点更新为 03f068a） | 已实现 | contract-r3-evidence.md；end-to-end-evidence.md | r3 hash sha256:f0d31ca4…，为实施契约基线；r2 缺 identity_policy 曾致 claim 被拒（E_TASK_IDENTITY_POLICY_MISMATCH） |
| 方案 B：`tasks.status='superseded'` 终态化 + 历史回填 + claim 防重领（原 open-01） | 废弃 | gate-card.md；task-map.md | gate-card §2 明确否决（牵动 lease/lifecycle 语义、需回填）；task-map 标注 deferred（已作废），由方案 A + AC-6 指针防线覆盖 |
| 方案 C：新动作投影（仅给 `next_action="superseded"` 文案） | 废弃 | gate-card.md | gate-card §2 明确否决（不解决 workflow_status 与 claim，且新增枚举消费面） |
| daemon 门禁缺口 follow-up：`contract-revise` 对 legacy 任务允许追加完全缺 identity_policy 槽位的 envelope（追加后任务永久 Unresolved 不可 claim） | 未开发 | contract-r3-evidence.md | 文档标注「附带发现（建议 follow-up，另立单）」，本次 r2 即由此写入；无实现记录 |
| GAP-OBS-2a：`workflow_status_for("superseded","NONE","none") → governance_blocked` 组合的直接命名单测 | 未开发 | SUMMARY.md；evidence-AC-02.md | info 级 GAP（该组合在 evaluator 流中不可达，属防御性死分支，风险有界）；建议后续补 1 条直接用例 |
| CLI gate 单测补测（`tests/test_cli_governance_gate.py` 纳入 allowed_edit_scope） | 未开发 | end-to-end-evidence.md；review-r3-receipt.md；SUMMARY.md | 不在 r3 scope，以 live 拒绝原文替代取证；评审偏差 info（建议下一单纳入 scope 补测） |
| open-02 取证限制闭合（旧卡 `E_TASK_BINDING_MISSING` 根因定位） | 已实现 | gate-card.md；end-to-end-evidence.md | 根因为截断 id（真实 id 带实例后缀）而非 binding 缺失，binding 实际在位；未擅自补 binding/contract，`attest-legacy-workspace-binding` 未调用 |
