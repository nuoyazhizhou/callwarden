# T-1796109724132-2490eaa8 step#3（tasks.md 8.4）证据：迁移与回滚子命令入口

- 任务：T-1796109724132-2490eaa8（[ADR-S2] 阶段 2：迁移执行校验切换）
- 步骤：S-1796109724148-25818d64（step#3 / 8.4）
- 目标文件：`rust_ext/src/daemon/migration/cli.rs`（新增，step 白名单）+ `migration/mod.rs`（接线声明，机械必要）
- Requirements：15.12（只在 daemon 停机运行、旧库只读）、18.3（回滚入口要求 daemon 停机）

## 交付内容

### 编排序（run_migrate_stage2 / design §8.1 阶段 2）

1. **daemon 停机门禁**（`ensure_daemon_stopped`）：socket 文件存在即 fail-closed
   `E_DAEMON_RUNNING`；残留 socket 误报为保守方向（只阻止不放行），运维按 runbook
   确认进程后清理（与陈旧 `.git/index.lock` 同纪律）。
2. **合并输入收集**（`collect_merge_inputs`，全部只读）：主库 `workspaces` +
   注册表 `daemon_workspaces`（client_view_root 优先、host_real_root 兜底，F-05）
   + 旧库含 `workspace_id` 列的治理表引用计数（F-08 的 28 张表）+ 悬空 id 检测
   （M-09：被引用但两源都不存在）。注册表文件缺失按空输入（F-04 Windows 旧根可能
   不存在）；存在但缺表 fail-closed。
3. **合并计划**（7.3 纯函数 `dedupe_legacy_workspaces`）+ 确定性渲染（7.4）。
4. **治理引用映射自查**（Req 17.1）：`unmapped_referenced_ids` 非空 →
   `E_MERGE_UNMAPPED_REFS`。
5. **确认门**（Req 17.12）：`require_confirmation`，未确认 → `E_PLAN_NOT_CONFIRMED`。
6. **split_governance**（8.1，旧库 ro attach、G 层复制）。
7. **应用合并计划**（`apply_merge_plan`，单事务）：repos upsert（先于引用）→
   存活行回填（canonical_root/scope_prefix/display_root=root_path/kind/status，
   旧七列不触碰）→ 别名 tombstone → 终局 tombstone → 悬空补建（Req 17.5）→
   `workspace_aliases` 条目（视图别名 + 终局 tombstone 的 reason 唯一落点）→
   active 行部分唯一索引重建（Req 10.9，8.1 延后至此，见 split_governance.rs 注释）。
   失败整体回滚。
8. **verify_governance_migration_checked**（8.2，失败清理部分文件）。
9. **create_b2_backup**（8.3，Req 18.1）。

配置切换（task_db_path → governance.db）不在本入口，属 step#4（8.5 config.rs，
Req 15.8/15.9：切换只改配置路径）。

### 回滚入口 fail-closed 预留（主理人已确认，2026-12-02）

`MigrationCommand::Rollback` → `E_ROLLBACK_UNAVAILABLE`。依据：tasks.md 8.4 契约
"串行于 8.1-8.3、**10.1-10.3**"，而 10.1-10.3（delta_export.rs / delta_import.rs /
rollback_window.rs）归属任务 `T-1796109870881-4f757208`（open，文件均不存在），
且该任务声明依赖任务 8，与本任务内的 8.4 形成顺序冲突。经主理人确认：本入口只做
正向编排 + 回滚预留，完整回滚接线归 4f757208。

### apply 语义解释性决定（披露，交 Planner）

1. **注册表 id 与主库 id 冲突**：design §6.4 未定义两表 id 空间重叠（实测主库
   ws 1 与注册表 ws 1 并存）的处理。本实现：注册表来源行统一分配新 id（现有
   max(id) 与计划内注册表/悬空 id 最大值之后顺延），原注册表 id 保留在
   `workspace_aliases.legacy_key` 可追溯；治理外键只指向主库 id 空间，不受影响。
   建议 Planner 修订 design §6.4/§8.3 明确该规则。
2. **7.3 引用计数模型**：`GovernanceReferences.counts` 未区分来源空间，混合桶中
   注册表行可能读到同号主库行的幻影引用计数；即便存活选择翻转，治理绑定仍经别名
   tombstone 解析保留（结果正确性不变）。建议 Planner 评估 7.3 输入模型修订
   （按 source 分键）。
3. **repos.owner_key** 使用固定迁移常量 `stage2_migration`（计划未携带 owner）；
   `git_dir`/`workspace_instance_id` 留空由后续登记/刷新补齐；
   `external_repo_identity_keys` 中无对应 view 的键不建 repo 行（计划未携带 kind，
   不能安全满足 `CHECK (kind IN ('git','plain'))`）。

### cw_cli.rs 接线说明

本模块只提供入口 API（`dispatch_migration_command` 等）；`cw_cli.rs` / daemon
派发接线不在本任务白名单，作为机械必要的后续接入披露（S1 4.1/4.7 先例）。

## 测试

`cargo test --lib daemon::migration::cli`（6/6）：
- `test_stage2_end_to_end`：旧库+注册表 fixture → 完整编排（门禁→输入→计划→确认→
  split→apply→verify→B2）→ 断言存活行回填/别名 tombstone/悬空补建/注册表新 id
  顺延/aliases 5 条（原注册表 id 在 legacy_key）/repos 2 行/active 唯一索引重建/
  verify 通过/B2 存在/旧库只读未被改写。
- `test_daemon_running_gate_blocks_before_any_write`：探针报运行中 →
  `E_DAEMON_RUNNING`，目标库未创建。
- `test_unconfirmed_gate_blocks_before_any_write`：未确认 →
  `E_PLAN_NOT_CONFIRMED`，目标库未创建。
- `test_apply_rejects_unmapped_refs`：注入未映射引用 id → `E_MERGE_UNMAPPED_REFS`，
  零写入。
- `test_rollback_entry_is_fail_closed_placeholder`：回滚命令 →
  `E_ROLLBACK_UNAVAILABLE`（消息含 4f757208 任务号）。
- `test_default_probe_fails_on_existing_socket`：socket 存在 → 门禁拒绝。

回归：`cargo test --lib daemon::migration` 69/69 全绿（含 8.1/8.2/8.3 既有用例）；
全量 `cargo test --no-default-features --features sqlite-bundled` 结果随 report 上报。

## 环境记录

- cargo fmt 曾误格式化全 crate（190 个文件），已 `git checkout -- .` 回滚 rust_ext
  全部格式化波及，仅对 cli.rs 单文件执行 rustfmt；mod.rs 重新接线。
- 全量回归命令：`cargo test --manifest-path rust_ext/Cargo.toml --no-default-features
  --features sqlite-bundled`。
