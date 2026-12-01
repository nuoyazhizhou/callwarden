# db-audit-array-slot-tasks.md · 既有落库数组槽位任务只读审计（T-1796143096089-fd12897d step#3）

- 审计时间：2026-12-02 03:1x +0800（本地）｜ 开工登记 HEAD：`ad990d672c8e699f244ec9d8f8776b5c71fd0997`
- 审计库：`C:/Users/wanpi/.callwarden/callwarden.db`（daemon 权威库，1,712,381,952 字节，WAL 在读快照）
- 访问方式：Python `sqlite3.connect('file:...?mode=ro', uri=True)` **只读连接**，零写入；与并行会话零干扰。
- 对应 AC：AC-6 ｜ 证真/证伪对象：gate-card open-01（assumption：当前任务库中不存在已落库的数组槽位 revision）

## 查询语句（原文）

```sql
-- Q1：各任务最新 revision 的 envelope_payload 含 identity_policies 键的任务清单
SELECT task_id, revision, envelope_payload FROM task_contract_revisions r
WHERE revision = (SELECT MAX(revision) FROM task_contract_revisions r2 WHERE r2.task_id = r.task_id)
  AND envelope_payload LIKE '%"identity_policies"%'
ORDER BY task_id;

-- Q2：任意历史 revision 含键的全量分布（非最新亦登记）
SELECT task_id, revision FROM task_contract_revisions
WHERE envelope_payload LIKE '%"identity_policies"%'
ORDER BY task_id, revision;

-- Q0：总量参照
SELECT COUNT(DISTINCT task_id) FROM task_contract_revisions;
```

`identity_policies` 键的 LIKE 匹配带双引号定界（`%"identity_policies"%`），排除
`identity_policy`（单数）子串误命中——`identity_policy` 不含引号包裹的复数形态。

## 审计结果

| 指标 | 值 |
|---|---|
| 含 contract revision 的任务总数（Q0） | **732** |
| 最新 revision 含 `identity_policies` 键的任务数（Q1） | **0** |
| 任意历史 revision 含 `identity_policies` 键的 revision 数（Q2） | **0** |

## 结论

1. **open-01 证真（assumption 成立）**：当前权威库中不存在任何已落库的
   `identity_policies` 数组槽位 revision（历史 revision 亦为 0 条）。
   单 B（T-1796102753284-fb28ec7c）评审阶段的推测与库内实证一致。
2. **本单修复（方案 A read 侧对齐）在库内无既有数据需要自愈**：
   - 0 条任务踩中 → 不存在「落库后 Unresolved → claim fail-closed」的存量受害任务；
   - 无需任何数据迁移；落库 append-only 语义零触碰。
3. **未来数组槽位任务的预期行为（修复后）**：
   - `identity_policies: [legacy_identity_v1]` 落库 → `get_current_task_contract_policy_state`
     = `Declared("legacy_identity_v1")` → claim 正常放行（集成测试
     `test_contract_revise_array_slot_recovers_policy_state_and_rejects_malformed_arrays` /
     `test_task_create_array_slot_envelope_persists_policy_without_readback_misreject` /
     `test_contract_bootstrap_array_slot_envelope_resolves_declared_policy_state` 固化）；
   - `identity_policies: [role_worker_v1]` 落库 → `Declared("role_worker_v1")` →
     claim 走既有 worker 凭据门禁（task_collab_lease.rs 既有分流，零改动）；
   - 0/≥2 元素、双槽位、非法元素 → `Unresolved` fail-closed（与门禁臂 Err 方向一致）。

## 登记口径说明

「0 条亦须记录」（AC-6 判据）——本文件即 0 条结论的显式登记，含查询原文、
库路径、连接方式与逐项指标，可由 reviewer 以同一条 SQL 在同一权威库复现。
