# T-1796109870881-4f757208 / S-1796109870896-505f6958（10.3 rollback_window.rs）执行证据

- Executor: executor-adr-s1 / executor-adr-s1-inst1 / executor-adr-s1-20261202
- Commit: 3f7351e89b28028f77bc1af7cd9f46ac4b259db7
- 白名单: rust_ext/src/daemon/migration/rollback_window.rs（新增）、rust_ext/src/daemon/migration/mod.rs（接线一行）

## 合同对照（tasks.md 10.3 / design §8.6 / Req 15.11、18.2、18.10）

| 合同要求 | 实现 |
| --- | --- |
| 18.2 窗口自配置切换起 24 小时 | `RollbackWindow::from_switch_record`（config.rs 8.5 `StageSwitchRecord.switched_at`）+ `ROLLBACK_WINDOW_SECS=86400`；区间 `[switched_at, +24h)`，边界即关闭 |
| 18.2 窗口内不暂停任务写入 | 本模块纯只读判定，无写锁/暂停机制；daemon 窗口内行为零改动（模块文档明确声明） |
| 18.10 窗口结束后不再提供回滚路径 | `availability_at → Closed` + `ensure_rollback_allowed_at → E_ROLLBACK_WINDOW_CLOSED`（fail-closed，供后续 cli.rs 回滚接线消费） |
| 18.10/15.11 保留 B2 与阶段 0 备份 | `verify_backups_retained`：核验 B2 + 阶段 0 + 导入前备份（可选）在位，缺失 `E_BACKUP_NOT_RETAINED`；只读核验、从不删除文件（`verify_backups_never_deletes` 测试钉住） |

## 关键实现决策

- now 来源：默认 `data_root::now_unix_secs()`（真实时钟），测试/证据重放用 `availability_at`/`ensure_rollback_allowed_at` 注入。
- 边界语义：恰好到达结束时刻即视为窗口关闭（fail-closed，测试 `boundary_semantics_are_fail_closed` 钉住）。
- 回滚前置语义披露：窗口 Open 只表示「允许发起回滚」，完整回滚 = 停机 → 增量导出（10.1）→ 导回（10.2）→ 配置切回（8.5 rollback）——编排接线归 cli.rs 回滚接线任务（8.4 E_ROLLBACK_UNAVAILABLE 预留的解除点）。

## 验收命令与结果

1. `cargo test ... --lib rollback_window` → **8 passed / 0 failed**
2. `cargo test ... --lib migration` → **123 passed / 0 failed**
3. 全量 `cargo test ... -j 2` → **2552 passed / 5 failed**（5 个失败全部为已披露外部归属：stepless adjudicator 1 + role_worker schema 61/62 4；与本步零交集）

## 测试覆盖映射

| 测试 | 覆盖点 |
| --- | --- |
| window_is_exactly_24_hours | 18.2 时长常量 |
| builds_from_switch_record | 与 config.rs 8.5 switched_at 的接线 |
| boundary_semantics_are_fail_closed | 边界 fail-closed |
| remaining_secs_decreases_to_zero | 剩余秒数递减、关闭后归零 |
| availability_reflects_window_state | Open/Closed 投影 |
| ensure_rollback_allowed_guards_window | 18.10 回滚守卫 |
| verify_backups_retained_checks_presence | 18.10/15.11 备份保留核验（含 pre-import 可选项） |
| verify_backups_never_deletes | 只读承诺 |
