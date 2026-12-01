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

合计 **292 insertions / 5 deletions**。未触碰 scope 外文件；另一会话未提交的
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
