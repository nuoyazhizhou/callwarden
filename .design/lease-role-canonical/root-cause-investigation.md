# 同义角色变体双 active 租约行 + fencing 取旧行：根因调查

**性质**：只读调查结论，供 planner 建单参考。**未建卡、未改生产代码、未改治理状态。**
**日期**：2026-12-01
**触发**：`REQ-GATE-HOLDER-REPORT` 关单后深度复核发现证据根因写错（更正见
`.design/gate-holder-report/corrections-after-close.md`）。

---

## 一、结论先行

1. **缺陷真实存在**，但根因不是"没有校验 fencing"，也不是"写库未归一化"。
2. **写库两个生产入口都已归一化**（C-24，提交 `0bea95e`，2026-09-14 19:12）。
   库里残留的 `implementer` active 行是 **C-24 之前的历史数据**，不是当前入口仍在产生。
3. 真正的问题是**读取侧**：C-14（提交 `8a5f83c`，2026-09-20）为兼容历史行把查询从精确 role
   改成变体集 `role_in_match(canonical_claim_role(role))`，却沿用了原有的
   `ORDER BY id ASC LIMIT 1`——在"同任务同治理角色存在两条 active 行"时，
   **永远取最早那条**，把后签发的租约遮蔽掉。
4. 影响面**不止 `task.report`**：变体集 + 取最早行的组合遍布 acquire 双活检查、validate、
   release、extend/renew、report_handoff、reviewer holder 查询等 10+ 处。
5. 当前库内 10 组多角色 active（其中 3 组是 `executor` + `implementer`）**全部属于 closed 任务**，
   暂无活跃任务正在受害；但代码缺陷仍在，历史行一旦被重新激活即触发。

---

## 二、因果时间线

| 阶段 | 时间 | 发生了什么 | 依据 |
| --- | --- | --- | --- |
| ① 历史写入 | 2026-08-11 ~ 09-15 | `lease.acquire` 以 **runtime role 原样**落库（`implementer`）；唯一索引按 raw role 判重 → 同任务可同时有 `executor` 与 `implementer` 两条 active 行；双活检查当时也按精确 role，看不见另一变体 | 库内 `implementer` active 174 行，最早 08-11 22:22、最晚 09-15 05:03 |
| ② C-24 归一化 | 提交 `0bea95e`，09-14 19:12 | 两个生产写入口都加 `canonical_claim_role`：新行统一以治理角色（`implementer`→`executor`）落库，双活检查改变体集 | `task_collab_lease.rs:1286`；`task_loop/lifecycle_lease.rs:1075`；`git log -S` 两处同源提交 |
| ③ C-14 读取兼容 | 提交 `8a5f83c`，09-20 15:25 | `validate_lease_for_mutation` 从 `role = ?2` 改 `role_in_match(canonical_claim_role(role))`，解决"implementer 调用方查不到归一化后的 executor 行"致任务卡死 | 提交说明 + diff：仅改 role 匹配，**保留** `ORDER BY id ASC LIMIT 1` |
| ④ 缺陷显形 | 2026-12-01 | 在 review 卡上实测：B 以 fencing=5 取 executor 槽后，A 用 fencing=4 旧 token 仍能 report 成功 | `.design/gate-holder-report/end-to-end-evidence.md` §5-2 |

**关键分叉**：C-14 修复把"精确匹配"换成"变体集匹配"时，隐含假设变成了"变体集内最多一条 active 行"。
这个假设在 C-24 之后对新写入成立，但对**历史双行不成立**——唯一索引
`idx_task_leases_active_unique(workspace_id, task_id, role)` 的键是 role 字符串本身，
`executor` 与 `implementer` 是两个不同的键值，可以同时 active。

---

## 三、代码与库的精确锚点

```sql
-- 库内实测索引定义：唯一性键是 raw role 字符串
CREATE UNIQUE INDEX idx_task_leases_active_unique
  ON task_leases(workspace_id, task_id, role) WHERE status = 'active'
```

```rust
// rust_ext/src/daemon/task_collab_shared.rs:328, 366-385
pub(crate) fn canonical_claim_role(role: &str) -> &str {
    match role.trim() {
        "executor" | "planner" | "implementer" | "tester" | "evidence" => "executor",
        "reviewer" | "independent_reviewer" => "reviewer",
        ...
    }
}
pub(crate) fn runtime_role_variants(canonical: &str) -> Vec<String> {
    "executor" => &["executor", "planner", "implementer", "tester", "evidence"],
    ...
}
```

```rust
// rust_ext/src/daemon/task_collab_lifecycle_ops.rs:196-223（C-14 修复点）
// C-14：... canonical_claim_role 归一化后新 lease 恒以治理角色落库
let (role_sql, role_params) = role_in_match(&canonical_claim_role(role));
... "WHERE task_id = ?1 AND {role_sql} AND status = 'active'
     ORDER BY id ASC LIMIT 1"   // ← 双行时取最早
// 第 238 行起确实校验 token_hash / expires_at / fencing_counter / identity：
// 校验不缺，读错了行。
```

**同类取行点（均变体集 + `ORDER BY id ASC LIMIT 1`）**：

| 文件 | 行号 | 用途 |
| --- | --- | --- |
| `task_collab_lease.rs` | 1325/1335 | acquire 双活检查（旧行未过期 → 新 acquire 被挡） |
| `task_collab_lease.rs` | 1591/1603 | lease.release |
| `task_collab_lease.rs` | 1783/1795 | lease.extend / renew |
| `task_collab_lease.rs` | 2115/2121 | 租约列表（ASC 无 LIMIT） |
| `task_loop/lifecycle_lease.rs` | 353/365, 525/537 | recover / release 领域路径 |
| `task_loop/lifecycle_lease.rs` | 1082/1094 | write_acquire 双活检查 |
| `task_loop/lifecycle_lease.rs` | 1305/1317, 1473/1485 | 领域 release / extend |
| `task_loop/report_handoff.rs` | 693/705 | task.report 写入校验 |
| `task_collab_lifecycle_apply.rs` | 136/144, 269/279 | reviewer holder 查询（apply/close） |

---

## 四、实测数据面

- `role IN ('executor','implementer') AND status='active'` 同 workspace+task 双角色：**3 组**
  - `T-1787321708568-d292ab3c`：executor fencing=3（08-28）、implementer fencing=5（09-01）
  - `T-1787323460652-c2eaada8`：executor fencing=1（08-22）、implementer fencing=1（08-29）
  - `T-1787402257549-67ba81e6`：executor fencing=1、implementer fencing=5、reviewer fencing=3
- 同任务多角色 active 共 10 组，**10 组对应任务全部 `status=closed`** → 当前无活跃任务受害。
- `implementer` active 最后写入 2026-09-15 05:03；C-24 归一化提交 09-14 19:12。
  该条比提交晚约 10 小时，最合理解释是归一化上线前启动的会话在之后写入（库内无法进一步证实）。
  **09-20 C-14 之后至今无新增 implementer active 行** → 当前写入路径确实已归一化。
- 非测试 `INSERT INTO task_leases` 共 5 处：两个生产入口（均归一化）、`bootstrap_review_bridge`
  （硬编码 `reviewer`，已归一化）、`task_supersede`（`#[cfg(test)]` 内的 seed）、
  `workspace_migration`（仅写 workspace_id/lease_id）。Python 侧无直接写入。

---

## 五、方向修正（重要）

上一轮更正文档给 planner 的两个候选方案都需要修正：

| 原候选 | 核实结论 |
| --- | --- |
| 写库统一归一化（"未覆盖所有入口"） | **不成立**。两个生产入口都已归一化，无遗漏入口。库里的 implementer 行是历史数据。 |
| 唯一索引键改为 `canonical_claim_role(role)` | SQLite 不允许在索引中使用自定义函数；改加 `normalized_role` 列需 schema 迁移，且**无法消除已存在的历史双行**。 |

**建议方向**：在**读取侧**消除"静默取最早行"，二选一（需你拍板）：

- **方案 A（fail-closed）**：变体集命中 >1 条 active 行 → 明确拒绝（如 `E_LEASE_AMBIGUOUS_ACTIVE`），
  要求先清理历史行。安全性最高，但受影响的卡在清理前不可写。
- **方案 B（取最新）**：改 `ORDER BY fencing_counter DESC, id DESC LIMIT 1`，
  让最新签发的租约生效，旧 token 自然被 `E_LEASE_TOKEN_MISMATCH` / `E_LEASE_FENCING_STALE` 拒绝。
  符合 fencing 语义，但改变"按 id 最早"的隐含行为，需覆盖全部 10+ 取行点或明确限定范围。

**配套（独立于方案选择）**：清理 closed 任务的僵尸 active 租约行（10 组）——属数据运维动作，
需单独授权，不应混进代码卡。

---

## 六、验收要点（供建单）

1. 同一 task + 同一治理角色的变体集内**不得**同时出现两条 active 行（写入侧回归，C-24 已具备，需补断言）。
2. 被 fencing 抢占的旧 token + 旧 counter 必须返回**明确拒绝码**，不得写入成功。
3. 反向不放松：正常互斥、fencing 单调递增、跨角色独立性门禁语义一字不改。
4. 回归范围需覆盖第五节表格列出的全部取行点，而非只修 `validate_lease_for_mutation` 一处。
5. AC 中必须区分"代码缺陷已修"与"历史数据已清理"——本次实测的旧 token 成功**源于历史双行**，
   若只改读取侧而不清数据，端到端复现场景会变化，取证需重新设计。

---

## 七、仍待确认的一个小缺口

`task_collab_lifecycle_apply.rs:136/269` 的 reviewer holder 查询用 `role_in_match("reviewer")` +
`ORDER BY id ASC LIMIT 1`；历史行里有 `independent_reviewer` active 1 条（2026-08-18）。
它是否曾导致 apply/close 读到旧 holder，本轮未做行为级验证，建单时应纳入范围但标为"未取证"。
