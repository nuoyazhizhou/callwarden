# REQ-LEASE-AMBIGUOUS-ACTIVE 需求简要（建单依据）

**来源**：`.design/lease-role-canonical/root-cause-investigation.md`（只读调查，已核到代码行与库数据）
**方案**：A / fail-closed（用户 2026-12-01 拍板）
**优先级**：must
**目标**：消除"变体集匹配到多条 active 租约行时静默取最早行"的不确定性，改为明确拒绝。

---

## 一、问题陈述

C-24 把写入侧归一化（新行统一以治理角色落库），但库内仍有历史行以 runtime role
（`implementer` / `independent_reviewer`）落库。C-14 为兼容历史行，把读取侧从精确 role
改为变体集 `role_in_match(canonical_claim_role(role))`，却沿用了
`ORDER BY id ASC LIMIT 1`。当同一 task + 同一治理角色的变体集内有两条 active 行时，
查询**永远取最早那条**：

- 后签发的高 fencing 行被遮蔽 → 持旧行 token 的调用方照常通过（实测 `task.report` 复现）
- 新 acquire 被旧行挡住（`ERR_LEASE_ACTIVE_EXISTS`）
- release / extend / reviewer holder 查询全部作用于错误的行

不是"缺 fencing 校验"——`validate_lease_for_mutation` 的 token/counter/identity 校验都在，
是**读错了行**。

---

## 二、方案（A：fail-closed）

### 采纳

在租约读取路径上新增统一检测：**变体集命中 >1 条 active 行 → 返回新错误码
`E_LEASE_AMBIGUOUS_ACTIVE`，不静默选行**。调用方必须先清理历史双行再操作。

### 否决的方案（调查已证伪或代价过高）

- **B 取最新行**（`ORDER BY fencing_counter DESC, id DESC`）：符合 fencing 语义但改变既有
  隐含行为，且要覆盖 10+ 取行点；用户已选 A。
- **写库统一归一化**：两个生产入口已归一化（C-24 / `0bea95e`），无遗漏入口，非根因。
- **唯一索引键改为 `canonical_claim_role(role)`**：SQLite 不允许索引使用自定义函数；
  加 `normalized_role` 列需 schema 迁移且消不掉历史双行。

---

## 三、实现范围（冻结 scope）

| 文件 | 改动 |
| --- | --- |
| `rust_ext/src/daemon/task_collab_shared.rs` | 新增 `E_LEASE_AMBIGUOUS_ACTIVE` 常量与共享检测辅助（查询 >1 条 active 即拒绝） |
| `rust_ext/src/daemon/task_collab_lifecycle_ops.rs` | `validate_lease_for_mutation` 加检测 |
| `rust_ext/src/daemon/task_collab_lease.rs` | acquire 双活检查 / release / extend 的取行点加检测 |
| `rust_ext/src/daemon/task_loop/lifecycle_lease.rs` | recover / release / write_acquire / extend 等取行点加检测 |
| `rust_ext/src/daemon/task_loop/report_handoff.rs` | `task.report` 写入校验取行点加检测 |
| `rust_ext/src/daemon/task_collab_lifecycle_apply.rs` | reviewer holder 查询（apply/close）取行点加检测 |
| `rust_ext/src/daemon/task_collab_tests_lease.rs` | 新增 fail-closed 测试与单行反向测试 |
| `rust_ext/src/daemon/task_loop/lifecycle_lease_test.rs` | 领域路径测试补充 |

**不改**：`task_collab_contract.rs` / `task_supersede.rs` 的 `E_LEASE_FENCING_STALE`
业务码映射（新错误码按既有"其他 lease 错误原样传播"路径处理）；唯一索引与 schema；
任何治理状态；任何数据行。

---

## 四、验收标准

- **AC-1（正向）**：构造同 task + `executor`(fencing=N) + `implementer`(fencing=N+1) 双 active 行，
  对 acquire / report / release / extend / adjudicate 五个入口逐一调用，均返回
  `E_LEASE_AMBIGUOUS_ACTIVE`，且**无任何写入发生**（库内两行 token_hash / counter / status 不变）。
- **AC-2（反向不放松）**：单条 active 行时，正常 acquire / report / release / extend 行为
  与修复前逐项一致（错误码、fencing 递增、holder 校验均不变）。
- **AC-3（不误伤）**：不同治理角色各一条 active（如 executor + reviewer）属正常场景，
  不得触发歧义拒绝。
- **AC-4（兼容历史）**：单条历史 `implementer` active 行 + 调用方以 `executor` 角色访问时，
  仍按变体集命中并正常工作（C-14 修复语义不得回退）。
- **AC-5（取证边界）**：当前库内 10 组双行全部属于 closed 任务，本卡**不清理历史数据**；
  端到端真实 daemon 复现如需构造双行须在隔离测试环境完成，不得污染 workspace #1 生产库。
  取证以 Rust 单测 + 只读库快照为主。

---

## 五、异常场景矩阵

| 场景 | 期望 |
| --- | --- |
| 双 active 行 + 旧 token + 旧 counter | `E_LEASE_AMBIGUOUS_ACTIVE`，旧 token 不再能写入 |
| 双 active 行 + 新 token + 新 counter | 同上，不静默选新行 |
| 双 active 行 + acquire | 拒绝，不新增第三行、不回收任何一行 |
| 单行 + 过期 | 既有 `E_LEASE_EXPIRED` / 回收语义不变 |
| 单行 + token 不匹配 | `E_LEASE_TOKEN_MISMATCH` 不变 |
| 单行 + counter 过期 | `E_LEASE_FENCING_STALE` 及其业务码映射不变 |
| executor + reviewer 各一条 | 正常，不触发歧义 |
| 无 active 行 | `E_LEASE_NOT_FOUND` 不变 |

---

## 六、不做清单

1. 不清理历史双行数据（另立运维动作，需单独授权）。
2. 不改唯一索引 / schema。
3. 不改写入侧归一化逻辑（已正确）。
4. 不改跨角色独立性门禁。
5. 不重建 daemon / 不触发部署窗口（本卡为代码 + 单测级取证；若 reviewer 要求端到端，另立部署卡）。

---

## 七、步骤拆分建议

1. `fix`：共享错误码与检测辅助（`task_collab_shared.rs`）
2. `fix`：legacy RPC 路径取行点（`task_collab_lease.rs` + `task_collab_lifecycle_ops.rs`）
3. `fix`：task_loop 领域路径取行点（`lifecycle_lease.rs` + `report_handoff.rs` + `task_collab_lifecycle_apply.rs`）
4. `test`：两条测试文件补正向/反向断言 + 证据文档
