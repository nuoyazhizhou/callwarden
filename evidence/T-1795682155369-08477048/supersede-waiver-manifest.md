# 废单 supersede 治理依据（Phase 5 裁决关单）

## 结论

以下 5 张卡为 planner 创建废单：创建时通过裸 RPC 漏传 `role_contracts`，daemon 判定
Task Contract 缺失 → `governance_blocked`，不可领取、零步骤、零代码产出。其标题、描述
与步骤同批正式整改单（R1–R5）完全一致，创建时间早于对应 R 单约 140 秒，属重复建卡。
现以 task.supersede 声明"废单 → 对应 R 单"替代关系，再 cascade-close 废单。

## 废单清单与映射

| 废单 ID | 对应 R 单 | 内容 | R 单关闭回执 |
|---|---|---|---|
| T-1795750084538-064ff4bc | T-1795750226259-057fdb08 (R1) | F1 空符号组 | closed_at 1795775788.0 |
| T-1795750084580-08d1e128 | T-1795750243195-f6f69ba4 (R2) | F2+F5 取证 | closed_at 1795775805.9 |
| T-1795750084620-0b2c4738 | T-1795750243362-00f0ad70 (R3) | F3 import_shards 对账 | closed_at 1795775806.9 |
| T-1795750084655-0d3e55c0 | T-1795750251586-eb2810f8 (R4) | F4 commit_batch 回滚/幂等 | closed_at 1795775814.2 |
| T-1795750084691-0f62fd38 | T-1795750251733-f3e6e278 (R5) | F8/F9 注释/文档对齐 | closed_at 1795775815.0 |

## 上位治理依据

- 主任务 T-1795682155369-08477048 已关单：apply applied_at 1795775606.8 → close
  closed_at 1795775610.4，workflow decision = COMPLETE，6/6 assignments completed。
- 覆盖性 PASS verdict：V-8911330d1dd269ac7a221c22（event_id=919，reviewer 柯明察），
  覆盖 F1–F12 全部关闭。
- tester（纪有据）六条件判据全过：revision 零漂移（HEAD=dfabf6d）、60/60 required
  passed、0 failure、required 集 skip=0、无 deselect、rc=0 collected=61。
  证据：evidence/T-1795682155369-08477048/tester-acceptance.md
- N1 留档：V3 性能 1.26x 已裁决接受；DB 写优化转 REQ-07 新单
  T-1795773359203-146ba600（不在本批 scope）。
- N2 留档：V4 内存无旧对照，作为已知约束记录。

## 裁决人身份

- agent_id: callwarden-alm-adjudicator
- session_id: sess-adjudicator-dinglun-2026x5k1-phase5
- model_id: claude-adjudicator-dinglun
- role: adjudicator（supersede）/ reviewer（废单 lease）

## 声明

废单无任何实质产出（零步骤、零代码、governance_blocked），其治理目标已由对应 R 单
完整实现并关闭。替代关系成立，cascade-close 对废单 pending 步骤的豁免依
"superseded by <R 单 id> (leaf steps waived)" 语义执行。
