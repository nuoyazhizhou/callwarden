# REQ-LEASE-AMBIGUOUS-ACTIVE 执行证据

**任务**：`T-1796091515334-939d4a7c`
**方案**：A / fail-closed（用户 2026-12-01 拍板）
**性质**：代码 + 单测级取证；本卡不重建 daemon、不清理历史数据（brief §6 已冻结）

---

## 1. 改动范围

| 文件 | 改动 | 对应 step |
| --- | --- | --- |
| `rust_ext/src/daemon/task_collab_shared.rs` | +59：新增 `ERR_LEASE_AMBIGUOUS_ACTIVE` 常量、`active_lease_is_ambiguous()`、`ambiguous_lease_message()` | step#0 |
| `rust_ext/src/daemon/task_collab_lifecycle_ops.rs` | +15/-1：`validate_lease_for_mutation` 取行前 fail-closed | step#1 |
| `rust_ext/src/daemon/task_collab_lease.rs` | +23/-3：acquire 双活检查 / release / extend 三处取行点 | step#1 |
| `rust_ext/src/daemon/task_loop/lifecycle_lease.rs` | +43：recover / release / write_acquire / extend 四处 | step#2 |
| `rust_ext/src/daemon/task_loop/report_handoff.rs` | +11/-2：report 写入校验 | step#2 |
| `rust_ext/src/daemon/task_collab_lifecycle_apply.rs` | +16：apply/close 的 reviewer holder 查询两处 | step#2 |
| `rust_ext/src/daemon/task_collab_tests_lease.rs` | +124：4 条测试（AC-1..AC-4 + 反向） | step#3 |

合计 **370 insertions / 5 deletions**（口径：代码 292 行 + 证据文档 78 行）。
未触碰 scope 外文件；另一会话未提交的
`task_collab_contract.rs` / `server_authority_residue_audit.json` 保持原样。

---

## 2. 实现要点

- 共享检测函数 `active_lease_is_ambiguous(conn, task_id, workspace_id, canonical_role)`：
  用 `role IN (变体集) AND status='active'` 查询，取 `LIMIT 2` 计数，**>1 即返回 true**。
- 所有取行点在 `query_row(... ORDER BY id ASC LIMIT 1)` 之前调用该检测；
  命中歧义则返回稳定错误码 `E_LEASE_AMBIGUOUS_ACTIVE`，**不静默选行、不写入**。
- 错误码按既有"其他 lease 错误原样传播"路径处理，`E_LEASE_FENCING_STALE` 的业务码
  映射（`E_TASK_CONTRACT_BOOTSTRAP_FENCED` / `E_TASK_CONTRACT_REVISE_FENCED` /
  `E_SUPERSEDE_FENCED`）未改动。
- 唯一索引、schema、写入侧归一化、跨角色独立性门禁均未改动。

---

## 3. 测试与结果

### 3.1 新增测试（`task_collab_tests_lease.rs`，4 条）

| 测试 | 覆盖 |
| --- | --- |
| `ambiguous_active_lease_rejected_by_validate_for_mutation` | **AC-1**：executor(fencing=3) + implementer(fencing=5) 双活 → 旧 token+旧 counter 与新 token+新 counter 均返回 `E_LEASE_AMBIGUOUS_ACTIVE`；两行 token_hash/counter/status 无变化（无写入） |
| `ambiguous_active_lease_rejected_by_helper_directly` | **AC-4**：单条历史 `implementer` active 行以 executor 角色访问仍通过（C-14 语义不回退）；补第二条后转歧义 |
| `cross_role_active_leases_are_not_ambiguous` | **AC-3**：executor + reviewer 各一条 active 属正常，不误拒 |
| `no_active_lease_still_reports_not_found` | **AC-2 反向**：无租约仍 `E_LEASE_NOT_FOUND` |

> **R2 订正（2026-12-01，following verdict `V-1784680fc241f4e03b3137db` finding 🔴#1）**：
> 上表将 `ambiguous_active_lease_rejected_by_validate_for_mutation` 单条测试标注为整条
> **AC-1** 覆盖属**失实**——AC-1 要求对 acquire / report / release / extend / adjudicate
> 五个入口逐一做双 active 行为级断言，R1 实际只有 `validate_lease_for_mutation`
> 一个入口成立，其余 11 处取行点仅有编译 + 回归覆盖。如实重列的五入口覆盖表与
> 补齐的行为级测试见 **§6 R2 整改**。本节历史记录按原样保留，不改写。

### 3.2 回归

| 范围 | 命令 | 结果 | 日志 |
| --- | --- | --- | --- |
| lease 模块 | `cargo test --lib daemon::task_collab::tests::lease` | **52 passed / 0 failed** | `evidence/T-1796091515334-939d4a7c/cargo-test-lease-module.log`，sha256 `a11c1d1c4f376268f953b31cebc9fbe2068df9975f9ad7a3baaab5638e165846` |
| task_loop 模块 | `cargo test --lib daemon::task_loop` | **262 passed / 0 failed** | `evidence/T-1796091515334-939d4a7c/cargo-test-task-loop-module.log`，sha256 `5597f64cace79a53df1fc42a64c1c13fed0efbe297d3facc670aeb205e9db2c8` |
| 编译 | `cargo check --lib` | RC=0（仅既有 warning） | — |

---

## 4. 实现过程中的一次自纠

首轮测试 `ambiguous_active_lease_rejected_by_validate_for_mutation` **失败**（`unwrap_err()` 拿到 `Ok`）。
根因是我在 `active_lease_is_ambiguous()` 初版把变体集写成
`role = ?2 AND role = ?3 ...`（恒假），应为 `role IN (?2, ?3, ...)`。
已修正并重跑全绿。这处自纠说明测试确实能锁住"检测是否真的生效"，不是恒真断言。

---

## 5. 取证边界与未覆盖项（诚实声明）

1. **未做真实 daemon 端到端复现**：本卡 scope 冻结为代码 + 单测级（brief §6）。
   当前 daemon 仍运行上一卡构建的二进制（`275d2574`），**不包含本次 fail-closed 改动**。
   若要端到端验证新错误码，需另立部署窗口。
2. **未清理历史数据**：workspace #1 库内 10 组多角色 active（其中 3 组 executor+implementer）
   全部属于 closed 任务，本卡按 brief 不动它们。清理需单独授权。
3. **`lifecycle_apply.rs` 两处 reviewer holder 查询**：已加检测并有编译/回归覆盖，
   但未做行为级端到端取证（历史 `independent_reviewer` active 1 条，是否曾触发旧缺陷未验证）。
4. **AC-5 明确**：不污染 workspace #1 生产库来构造双行场景；所有双行场景在 `temp_db()` 隔离库中构造。

---

## 6. R2 整改（reviewer_blocked verdict `V-1784680fc241f4e03b3137db`，2026-12-01）

fix_defect step：`S-ba8cb6705b0b3136590bc52a`（step #4）。**纯测试补充 + 证据订正，
实现代码零改动**（`task_collab_shared.rs` / `task_collab_lifecycle_ops.rs` /
`task_collab_lease.rs` / `task_collab_lifecycle_apply.rs` / `task_loop/lifecycle_lease.rs` /
`task_loop/report_handoff.rs` 等非测试生产代码一行未动）。

### 6.1 findings 对照表

| finding | 级别 | R2 处理 |
| --- | --- | --- |
| 五入口行为级取证不完整 + 冻结范围测试文件遗漏 | 🔴 block | 新增 11 条行为级测试（§6.2），覆盖 legacy RPC acquire/release/extend、task.report/handoff 授权重检、task.apply/close reviewer holder、task_loop 五处检测点；§3.1 的 AC-1 标注失实已就地追加订正说明，如实覆盖表见 §6.2 |
| 新触碰取行点缺反向不放松断言 | 🟡 warn | 新增 `legacy_single_row_negative_semantics_unchanged`（release token 不匹配 → `E_LEASE_TOKEN_MISMATCH`、extend 过期 → `E_LEASE_EXPIRED`、extend counter 过期 → `E_LEASE_FENCING_STALE`、acquire 单行未过期仍挡 → `E_LEASE_ACTIVE_EXISTS`），业务码映射不变；task_loop 侧单行负向由既有回归（`renew_rejects_wrong_token` / `renew_rejects_stale_fencing_counter` / `release_rejects_wrong_token` / `acquire_rejects_existing_active_lease` / `acquire_recovers_expired_lease_with_incremented_fencing`）继续锁定 |
| workspace_id=None 检测点不变量未写明 | 💭 info | §6.3 显式记录 |
| 证据文档行数口径不一致 | 💭 info | §1 已改为"代码 292 行 + 证据文档 78 行 = 370 insertions / 5 deletions" |

### 6.2 新增行为级测试（12 条）与五入口覆盖表（入口 × 测试 × 断言）

| 入口（取行点） | 测试 | 文件 | 断言 |
| --- | --- | --- | --- |
| legacy RPC lease.acquire（`task_collab_lease.rs` 双活检查） | `ambiguous_active_lease_rejected_by_legacy_acquire` | task_collab_tests_lease.rs | executor(3)+implementer(5) 双活 → `E_LEASE_AMBIGUOUS_ACTIVE`；不新增第三行；两行 token_hash/counter/status 不变 |
| legacy RPC lease.release（同文件） | `ambiguous_active_lease_rejected_by_legacy_release` | 同上 | 旧 token 与新 token 均 → `E_LEASE_AMBIGUOUS_ACTIVE`；两行未被释放（仍 active、counter 不变） |
| legacy RPC lease.extend（同文件） | `ambiguous_active_lease_rejected_by_legacy_extend` | 同上 | → `E_LEASE_AMBIGUOUS_ACTIVE`；两行 counter/status 不变（续租未发生） |
| task.report / task.handoff 写入校验（`task_loop/report_handoff.rs::check_lease`，workspace_id=None） | `ambiguous_active_rejected_by_task_handoff_lease_recheck` | task_loop/lifecycle_lease_test.rs | 双活 → `E_LEASE_AMBIGUOUS_ACTIVE`；两行不变；`handoff_structured` 事件数为 0 |
| task.apply / task.close reviewer holder（`task_collab_lifecycle_apply.rs` 两处） | `ambiguous_active_lease_rejected_by_task_apply_reviewer_holder` / `..._task_close_reviewer_holder` | task_collab_tests_lease.rs | reviewer(1)+independent_reviewer(2) 双活 → `E_LEASE_AMBIGUOUS_ACTIVE`；两行不变；tasks.status 不变 |
| task_loop validate（`task_loop/lifecycle_lease.rs:356`，经 apply/close 入口） | `ambiguous_active_rejected_by_task_loop_apply_and_close_validate` | task_loop/lifecycle_lease_test.rs | apply 与 close 均 → `E_LEASE_AMBIGUOUS_ACTIVE`；两行不变；task data 不变 |
| task_loop recover（`:536`） | `ambiguous_active_rejected_by_task_loop_recover` | 同上 | → `E_LEASE_AMBIGUOUS_ACTIVE`；两行不变；无 expire 事件 |
| task_loop write_acquire（`:1101`） | `ambiguous_active_rejected_by_task_loop_write_acquire` | 同上 | → `E_LEASE_AMBIGUOUS_ACTIVE`；不新增第三行；两行不变 |
| task_loop write_renew（`:1332`） | `ambiguous_active_rejected_by_task_loop_write_renew` | 同上 | → `E_LEASE_AMBIGUOUS_ACTIVE`；两行不变；无 renew 事件 |
| task_loop write_release（`:1508`） | `ambiguous_active_rejected_by_task_loop_write_release` | 同上 | → `E_LEASE_AMBIGUOUS_ACTIVE`；两行未被置 released |
| 单行反向不放松（🟡，异常矩阵三行） | `legacy_single_row_negative_semantics_unchanged` | task_collab_tests_lease.rs | release token 不匹配 → `E_LEASE_TOKEN_MISMATCH`；extend 过期 → `E_LEASE_EXPIRED`；extend counter 过期 → `E_LEASE_FENCING_STALE`；acquire 单行未过期 → `E_LEASE_ACTIVE_EXISTS`；各场景行数据不变 |

注：`task_collab_lifecycle_apply.rs` 两处 holder 检测点位于 `validate_lease_for_mutation`
（ops 变体，自身含歧义检测）之后，属纵深防御；双活场景下确定性拒绝在路径上第一个检测点
（ops validate）触发，行为级断言以"入口整体返回 `E_LEASE_AMBIGUOUS_ACTIVE` 且零写入"为准。

### 6.3 workspace_id=None 检测点安全性不变量（💭-1）

`validate_lease_for_mutation`（ops）、`report_handoff.rs::check_lease`、
`task_collab_lifecycle_apply.rs` 两处 holder 均以 `workspace_id=None` 做歧义检测
（不带 workspace 过滤）。**这是安全的**：这四处各自的后续取行查询同样只按 task_id 定位
（传参一致），且 task_id 形如 `T-<时间戳>-<哈希>` **全局唯一**，变体集匹配只会命中间一
task 的行，不构成跨任务 / 跨 workspace 误判。后续维护者不得在只改检测点不改查询的一致
传参前提下单独给检测点加 workspace 过滤（会造成检测/取行口径分叉）。

### 6.4 R2 回归日志

| 范围 | 命令 | 结果 | 日志 sha256 |
| --- | --- | --- | --- |
| lease 模块 | `cargo test --lib daemon::task_collab::tests::lease` | **58 passed / 0 failed**（R1 52 + R2 6） | `evidence/T-1796091515334-939d4a7c/cargo-test-lease-module-r2.log` sha256 `d8ee8dc23e9acd6ca4851fd108dd222acf6becfe23044a5f2dd0ef78cc8b13b9` |
| task_loop 模块 | `cargo test --lib daemon::task_loop` | **273 passed / 0 failed**（R1 262 + R2 6 + 并行卡 5） | `evidence/T-1796091515334-939d4a7c/cargo-test-task-loop-module-r2.log` sha256 `9ad14d78230f8880e302702d6815d069267b53d8d4ed26b7892b3942ed5aaa36` |
