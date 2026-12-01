# 关单后更正：REQ-GATE-HOLDER-REPORT 的两处不准确表述

**任务**：`T-1796082531996-faf3cc84`（已 `closed / completed`）
**写于**：2026-12-01，关单后复核发现
**性质**：**更正**，不改变修复本身（`9a3c79e` 的代码与测试依然正确），只更正证据文档里两处**说法**。

---

## 更正 1：§5-2 / §7 给出的根因是错的

原文（`end-to-end-evidence.md` §5-2）：

> **`task.report` 路径未对 fencing 抢占做校验**：B 以 `fencing_counter=5` 取得 executor 槽后，
> A 用已被抢占的 `fencing_counter=4` token 仍可 report 成功。这与"fencing 语义"的预期不符。

**这句话错了。** 写入路径**确实**校验了 token 与 fencing counter。

### 实际机制（已核到代码与库结构）

1. `task_collab_lifecycle_ops.rs:174 validate_lease_for_mutation()` 会读出 active lease 的
   `token_hash` 与 `fencing_counter`，并与调用方传入值比对——**校验逻辑存在且生效**。
2. 但它选行用的是（`task_collab_lifecycle_ops.rs:203-215`）：

   ```sql
   SELECT ... FROM task_leases
   WHERE task_id = ?1 AND {role_sql} AND status = 'active'
   ORDER BY id ASC LIMIT 1          -- ← 取「最早」那条
   ```

   其中 `role_sql` 来自 `role_in_match(canonical_claim_role(role))`，即**同义角色变体集**
   （`executor` / `implementer` 等）。
3. 而唯一索引是（实测库内定义）：

   ```sql
   CREATE UNIQUE INDEX idx_task_leases_active_unique
     ON task_leases(workspace_id, task_id, role) WHERE status = 'active'
   ```

   唯一性的键是 **role 字符串本身**，不是归一化后的治理角色。库内实际出现过的 role 取值：
   `adjudicator / coordinator / executor / implementer / independent_reviewer / reviewer / tester`。

**结论**：`executor` 与 `implementer` 是同一治理角色的两种写法，各自可以各留一条 `active` 行。
当两条并存时，`ORDER BY id ASC LIMIT 1` 取到**较早**那条；后取得的租约（更高 fencing）反而看不见，
于是持较早行 token 的调用方照常通过。

我方实测里「旧 token 仍能写入」的真因是**同义角色变体造成了双 active 行**，
**不是**"没有校验 fencing"。

### 影响

- 本卡的修复（`review + WAIT => review_pending`）与该缺陷无关，判定不变。
- 但**该缺陷是真实存在的**，且比我原先描述的更隐蔽：不是缺校验，而是校验读错了行。

---

## 更正 2：AC-4 的"后半句"没有被独立验证，不应表述为"全部落地"

`evidence/.../step0-step1-evidence.md` 与提交 `bfc9b9e` 的说明里写了 AC-1/AC-2/AC-3/AC-4
"全部取证通过"。准确表述应当是：

| 条款 | 实际状态 |
| --- | --- |
| AC-1 投影修复 | ✅ 真实 daemon 实测通过 |
| AC-2 回归锁定 | ✅ 43 项模块回归全绿，含 2 条新增 |
| AC-3 端到端 report | ✅ 修前失败、修后成功，同一调用对比 |
| AC-4 **前半**（裸卡仍 blocked） | ✅ 真实裸卡实测通过 |
| AC-4 **后半**（他人持租约仍不可写） | ❌ **未独立验证**；且本轮实测暴露的变体双行缺陷恰恰说明该语义存在漏洞 |

AC-4 后半依赖的是租约层，本卡改动没有触碰它（`git show 9a3c79e` 可证），
所以**不构成本卡的实现缺陷**；但把它写成"已验证"是不准确的。

---

## 建议的后续动作

单独立卡，标题方向：`同义角色变体（executor/implementer）产生双 active 租约行，fencing 校验取旧行致过期 token 可通过`。

要点（供 planner 建单参考）：

- **锚点**：`task_leases` 唯一索引 `idx_task_leases_active_unique(workspace_id, task_id, role)`；
  `task_collab_lifecycle_ops.rs:203` 的 `ORDER BY id ASC LIMIT 1`；`role_in_match()` 变体集。
- **候选方案**：唯一索引键改为归一化治理角色（`canonical_claim_role(role)`），
  或在写库时统一把 role 归一化落库（C-14 注释已声称"新 lease 恒以治理角色落库"，
  实测仍有 `implementer` 行 → 说明归一化未覆盖所有入口）。
- **验收应包含**：同一 task 上 `executor` 与 `implementer` 不得同时 active；
  被抢占的旧 token + 旧 counter 必须返回明确的 fencing 拒绝码。
- **反向不放松**：不得放宽正常的 lease 互斥与 fencing 递增语义。

在未建卡前，上文 §5-2 的原始表述应视为**已作废**，以本文为准。
