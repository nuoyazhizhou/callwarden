# [ADR-S2] 任务 8 执行证据清单（executor → reviewer 交接载体）

- 任务：T-1796109724132-2490eaa8（[ADR-S2] 阶段 2：迁移执行校验切换）
- 交接：executor_ready_for_review → reviewer（independence=required）
- 执行身份：executor-adr-s1 / executor-adr-s1-inst1 / executor-adr-s1-20261202（DeepSeek-V4.1-Flash）
- 日期：2026-12-02

## 六步交付一览（全部 commit 落 master）

| step | tasks.md | 交付 | commit | evidence 文件 |
| --- | --- | --- | --- | --- |
| #0 S-1796109724148-2581407d | 8.1 | split_governance 迁移执行（ro attach/G 层复制/workspaces 七列平价/init_authority_meta/失败清理） | a96507c…（ledger 为准） | task8-s8.1-split-evidence.md |
| #1 S-1796109724148-25816640 | 8.2 | verify_governance_migration 校验（摘要平价/fk/新增白名单/KHO 禁入/workspaces 例外） | 7a6b698… | task8-s8.2-verify-evidence.md |
| #2 S-1796109724148-25814cf0 | 8.3 | create_b2_backup（VACUUM INTO 源连接/integrity+摘要基线/E_B2_TARGET_EXISTS） | 5e318a2… | task8-s8.3-b2-backup-evidence.md |
| #3 S-1796109724148-25818d64 | 8.4 | 迁移与回滚子命令入口 cli.rs（正向编排 9 步 + 回滚 fail-closed 预留） | e12e4e8… | task8-s8.4-cli-entry-evidence.md |
| #4 S-1796109724148-2581c98c | 8.5 | config.rs 配置切换与回退（内存级+文件级字节备份/回退） | dd127eb… | task8-s8.5-config-switch-evidence.md |
| #5 S-1796109724148-258206e0 | 8.6 [可选] | 迁移零丢失属性测试（CP-13/CP-15，8 组 seed） | 0c7b01d… | task8-s8.6-zero-loss-evidence.md |

精确 commit hash 以 `cw_task_commit_ledger.json` s8.1–s8.6 条目与 daemon
task_evidence_events 为准；各 evidence 文件与其 report 请求的 evidence-hash 一致。

## 全量验证

- 最终全量 `cargo test --no-default-features --features sqlite-bundled`（s86）：
  **2507 passed / 5 failed**——5 个失败项全部为外部归属（见下「相邻缺陷披露」），
  本任务新增/触达测试全部通过（cli 6/6、config 34/34、migration 69/69、
  zero-loss 2/2），无新增失败、无回归。
- `cw refresh`：cli.rs / mod.rs / config.rs / migration_zero_loss.rs 逐文件成功。

## 相邻缺陷披露（reviewer 关注项）

1. **HEAD 3ca07c9**（任务 T-1796180848061-f90a0cfc，REQ-GOV-STEPLESS-ADJ）：
   `test_task_handoff_stepless_adjudicator_arms_and_step_guard` 失败——task_steps
   非空任务上 adjudicator_accepted step_id=null 返回 Ok(review)，测试断言
   fail-closed E_HANDOFF_STEP_REQUIRED。与本任务零交集（本任务不触碰
   task_collab）。
2. **并行会话未提交脏改动**：`sqlite_query.rs` RUST_SCHEMA_VERSION 61→62
   未同步 `task_loop/role_worker.rs:866` 硬编码 `== 61` 断言，4 个 role_worker
   测试失败（s84 之后写入工作区）。归属该任务线，建议其同步测试断言。
3. **观察项**：`test_default_config_paths` 出现一次并行 env 隔离竞态失败
   （IsolatedDaemonEnv 既有竞态面 U-08），重跑全绿，非本任务引入。

## scope 外交付披露（changes-json 白名单外的机械接线/既有文件扩展）

- rust_ext/src/daemon/migration/mod.rs：submodule 声明接线（b2_backup/cli），
  S1 4.1/4.7 先例；
- rust_ext/src/daemon/config.rs 为 step#4 白名单目标文件本身（既有文件扩展
  373 行，ConfigError 新增 StageSwitch 变体）。

## 计划缺口（交 Planner，reviewer 无需行动项）

1. 8.4 回滚入口依赖 tasks.md 10.1-10.3（任务 4f757208）与本任务顺序冲突——经
   主理人确认：本任务正向编排 + 回滚 fail-closed 预留（E_ROLLBACK_UNAVAILABLE），
   完整回滚接线归 4f757208；
2. design §6.4 未定义注册表 id 与主库 id 冲突——实现为注册表来源行统一新 id
   顺延、原 id 落 workspace_aliases.legacy_key；
3. 7.3 GovernanceReferences.counts 未区分来源空间（幻影计数，结果正确性经别名
   解析保持）；
4. repos.owner_key 使用迁移常量 stage2_migration；git_dir/workspace_instance_id
   留空由后续登记/刷新补齐；
5. cw_cli.rs/daemon 派发接线不在本任务白名单，作为机械必要后续接入。
