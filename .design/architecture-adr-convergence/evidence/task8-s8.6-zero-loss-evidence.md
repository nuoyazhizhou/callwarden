# T-1796109724132-2490eaa8 step#5（tasks.md 8.6）证据：迁移零丢失属性测试

- 任务：T-1796109724132-2490eaa8（[ADR-S2] 阶段 2：迁移执行校验切换）
- 步骤：S-1796109724148-258206e0（step#5 / 8.6，[可选]）
- 目标文件：`rust_ext/tests/migration_zero_loss.rs`（新增，step 白名单）
- Requirements：16.2（摘要平价）、16.3（workspaces 例外校验）、16.4（外键完整）
- Properties：CP-13 迁移零丢失、CP-15 外键完整

## 测试设计

随机治理数据集（LCG 固定 seed 可复现，与 `workspace_merge_props.rs` 同模式）：

- 旧库 G 层子集（workspaces / tasks / task_steps / task_workspace_bindings /
  task_events）随机行数与内容（含 NULL 描述、随机 status、随机文本），K/H/O
  各一行验证禁入与不受影响；
- workspaces root 从模板集派生：git 仓（`C:/repo/*` → 存活 view）、temp 残留
  （`C:/temp/ws*` → test_residue tombstone）、相对路径（`rel*` → relative_path
  tombstone），同 root 重复触发 §8.3 合并；
- task_workspace_bindings 约 15% 悬空引用（id 9000+，M-09 形态；fixture 显式
  `PRAGMA foreign_keys = OFF` 写入——模拟现实：悬空引用只能经关闭 FK 写入，
  编排的悬空补建负责恢复完整性）；
- 注册表 daemon_workspaces 0..=30 行同模板派生（view 别名 / tombstone 覆盖）。

迁移路径：完整编排 `run_migrate_stage2_with_env`（split → apply merge →
verify → B2），环境注入（规范化恒等 + fixture 探测，`Box::leak` 'static）。

## 断言

### Property 13（CP-13）`cp13_migration_zero_loss_random_datasets`（seeds 1/42/0xC0FFEE/7/0xDEADBEEF）

1. 编排成功且 8.2 `verify_passed`（编排内含摘要平价、workspaces 同 id/七列/
   display_root 校验）；
2. **独立复核**（不依赖 verify 内部）：`governance_table_digest` 对 4 张非
   workspaces G 表在 legacy 与 governance 之间逐位相等（CP-14 编码等价：
   行序/rowid/列序无关）；
3. workspaces 旧行全部存在且旧七列（name/root_path/created_at/is_active/
   description/active_task_id/runtime_policy）逐位相等——重复 root 行被合并
   为别名 tombstone 但旧列不触碰。

### Property 15（CP-15）`cp15_foreign_keys_intact_after_migration_with_dangling_refs`（seeds 11/22/33）

含悬空引用的数据集经完整编排（含悬空补建 tombstone）后
`PRAGMA foreign_key_check` 为空。

## 结果

`cargo test --test migration_zero_loss` 2/2 全绿（8 组 seed 场景，23.87s）。
最终全量回归结果随 report 上报（预期含既披露的外部失败项：3ca07c9 相邻缺陷 1
+ 并行会话 v62 脏改动未同步 role_worker 断言 4）。

## 实现记录

- 初版 fixture 写悬空引用触发 FK 约束失败——fixture 补 `PRAGMA foreign_keys = OFF`
  （模拟现实写入形态）后通过；
- `Box::leak` 实现 `'static` MergeEnvironment（集成测试进程短生命周期，泄漏无影响）。
