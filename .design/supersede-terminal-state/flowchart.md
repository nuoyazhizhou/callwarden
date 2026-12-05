# REQ-SUPERSEDE-TERMINAL · R1 流程图（flowchart，含异常分支）

- 生成时间：2026-12-01 09:57:12 +0800 ｜ HEAD：1f3efd9e

```
调用 evaluate_next_action_inner(conn, workspace_instance_id, task_id)
  │
  ├─[E1] SELECT status FROM tasks WHERE id=? → None
  │        └─ ERR_TASK_NOT_FOUND_OR_UNAUTHORIZED（原行为，不变）
  │
  ├─ 现状终态短路：status == "closed"  → complete_outcome（不变）
  │                 status == "reverted" → terminal_outcome（不变）
  │
  ├─[新增] SELECT superseding_task_id FROM task_supersede_relations
  │          WHERE superseded_task_id=? LIMIT 1
  │  │
  │  ├─[DB 错误] → infra_error 向上抛，fail-closed（不静默降级）
  │  ├─[命中指针] → superseded_outcome(task_id, superseding_id)
  │  │                ├─ 不解析 contract / binding
  │  │                ├─ workflow_status = "superseded"
  │  │                ├─ next_action = "finalize"
  │  │                └─ routing.reason = "已被 <superseding_id> 替代（终态）"
  │  └─[未命中] → 继续原规则 1/3/4/7...
  │
  ├─[E2] 无 task_workspace_binding → ERR_WORKSPACE_AUTHORITY_UNAVAILABLE（原行为）
  ├─[E3] capture 复核失败 → 原错误（原行为）
  ├─[E4] 无 Task Contract / 多版本 / revision 断链
  │        └─ blocked(..., "Task Contract 缺失...") → governance_blocked（裸卡仍被挡，不放松）
  │
  └─ render(decision, action, next_action, ...)
       └─ workflow_status_for(status, action, next_action)
            ├─ action=NONE && next_action=none → governance_blocked（E4 走这里）
            ├─ "superseded" → "superseded"（本单新增臂）
            └─ 其余分支原样（含相邻单已修 review+WAIT → review_pending）
```

## 异常分支覆盖对照

| 分支 | 设计去向 | 门禁卡矩阵行 |
|---|---|---|
| 任务不存在 | 原非泄露错误 | #1 |
| supersedence 表/DB 读失败 | 向上抛 infra_error，不降级 | #5 |
| 命中指针但替代卡本身不存在/被再次替代 | 仍按指针投影终态；routing.reason 只带 id，不递归解析 | #4 |
| 重复 supersede（同 old→new 再提交） | 由 ledger 幂等键挡在建单写路径；读面只查 EXISTS，天然幂等 | #3 |
| 无合同裸卡且无指针 | 继续 rules 1/3/4 → BLOCKED | #2 / #7 |
| 无 binding 历史卡但有指针 | 短路，不要求 binding（这正是修复点） | #2 |
| closed/reverted 同时有指针 | 原终态短路优先，不被覆盖 | #4 |
| 超长 id / 非 ASCII id | 只做等值查询与字符串透传，不截断不拼接 SQL | #8 |
