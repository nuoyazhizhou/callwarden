# REQ-SUPERSEDE-TERMINAL · R1 结构图（mindmap）

- 生成时间：2026-12-01 09:57:12 +0800 ｜ HEAD：1f3efd9e ｜ feature：supersede-terminal-state

```
REQ-SUPERSEDE-TERMINAL（旧卡终态投影缺口）
├─ 写路径（现状，本单不动）
│  ├─ task.supersede → task_supersede_relations 指针
│  ├─ task_supersede_events 审计
│  └─ operation_ledger result{status:"superseded", reason, evidence_hash}
│     └─ 缺口：无 UPDATE tasks SET status
├─ 读路径（本单修复域）
│  ├─ evaluate_next_action_inner
│  │  ├─ 现状：终态短路只认 closed/reverted
│  │  └─ 新增：supersedence 指针 → superseded_outcome（先于规则 1/3/4）
│  ├─ workflow_status_for
│  │  └─ 新增："superseded" → "superseded"（避免 unknown / governance_blocked）
│  └─ 投影输出：decision=COMPLETE / action=NONE / next_action=finalize
│     └─ routing.reason 携带 superseding_task_id（明确「已替代」）
├─ 硬约束
│  ├─ 无合同裸卡（无 supersedence 指针）仍 BLOCKED/governance_blocked
│  ├─ 不改 claim/lease/lifecycle；不新增 action 枚举
│  └─ supersede 门禁（adjudicator + reviewer lease + evidence_hash）不放松
└─ 验收
   ├─ AC-1 终态投影（两笔现场实例可复现）
   ├─ AC-2 无合同裸卡反向不放松
   ├─ AC-3 closed/reverted 原行为不变
   ├─ AC-4 回归测试（含异常分支）
   └─ AC-5 代码版本与漂移记录
```
