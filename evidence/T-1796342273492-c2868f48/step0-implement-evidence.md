# Step 0 Executor Evidence — 阶段 3 执行入口 daemon RPC

- 任务：`T-1796342273492-c2868f48`「[ADR-S3] 生产迁移/重新索引/切换执行入口（daemon RPC + CLI）」
- 步骤：`S-1796342273501-c3125744`（step#0 implement，目标文件 `rust_ext/src/daemon/handlers/graph_model_migration.rs`）
- 需求追溯：REQ-ADR-1.3、1.5、15.5、15.9
- 规格：`.kiro/specs/architecture-adr-convergence/remediation-A/spec.md`

## 交付内容

新增 `rust_ext/src/daemon/handlers/graph_model_migration.rs`（薄适配：参数校验 → 既有服务 → JSON）：

| 方法 | 类型 | 委托实现 |
| --- | --- | --- |
| `graph_model.migration.status` | 只读 | 只读打开三库 + H 层逐表 `COUNT(*)`（不做迁移） |
| `graph_model.migration.plan` | 只读 | `H_LAYER_MIGRATION_TABLES` 清单 + blockers/can_execute |
| `graph_model.migration.execute` | 写 | `migrate_h_layer_from_paths` + `compare_h_layer_counts` 独立复核 |
| `graph_model.migration.compare` | 只读 | `compare_from_paths`（偏差 ≤ tolerance，默认 1%） |
| `graph_model.migration.switch` | 写 | `DaemonConfig::switch_stage3_config_file` |
| `graph_model.migration.rollback` | 写 | `DaemonConfig::rollback_stage3_config_file` |

- 稳定错误码：`E_MIGRATION_UNKNOWN_METHOD` / `E_MIGRATION_PATH_REQUIRED` /
  `E_MIGRATION_LEGACY_UNREADABLE` / `E_MIGRATION_GRAPH_UNREADABLE` /
  `E_MIGRATION_SWITCH_FAILED` / `E_MIGRATION_ROLLBACK_FAILED`（后两者透传 `E_STAGE_SWITCH_*` 原因）。
- 路径参数全部显式要求（`legacy_path` / `graph_path` / `config_path`，`governance_path` 仅 compare 必填），
  **不推导 `$HOME/.callwarden` 等生产数据根**；`execute` 额外拒绝 `legacy_path == graph_path`。
- 处理器零业务算法：迁移/比对/切换全部复用 16.1/16.2/16.3 既有函数，未修改 `config.rs` 与 migration 模块。

## 白名单外接线披露

步骤声明的目标文件只有新 handler；RPC 可达性必须额外改动两处（已在 spec §3/§6 记录）：

1. `rust_ext/src/daemon/handlers/mod.rs`：`pub mod graph_model_migration;`
2. `rust_ext/src/daemon/dispatch.rs`：6 个独立 match 臂（每个方法一行，满足路由矩阵生成器
   `"name"\s*=>` 识别规则）+ `PROTECTED_MUTATION_METHODS` 追加
   `graph_model.migration.execute|switch|rollback`。

无 match 臂时 daemon 会返回 `method_not_found`，此接线是本步骤的必要条件，未扩大任何业务 scope。

## 测试证据

`cargo test --manifest-path rust_ext/Cargo.toml --lib graph_model_migration`

```
running 8 tests
method_set_is_complete_and_rejects_unknown ... ok
path_params_are_required_without_implicit_defaults ... ok
status_and_plan_are_read_only_for_missing_files ... ok
switch_fails_closed_on_missing_target_and_repeat_switch ... ok
switch_and_rollback_roundtrip_on_temp_config ... ok
execute_rejects_same_source_and_target ... ok
compare_uses_governance_baseline_and_tolerance ... ok
execute_migrates_and_verifies_counts ... ok
test result: ok. 8 passed; 0 failed; 0 ignored
```

覆盖点：

- 只读 status/plan 对缺失路径返回 `exists=false` / `blockers`，且**不创建**任何库文件；
- execute：迁移成功（`counts_match=true`、`verified=true`、写入 1 行）、旧库字节不变（Req 15.12）、
  重跑幂等（inserted=0 / skipped=1）；
- compare：governance 生产 repo 基线 + 偏差判定（legacy=1 / graph=0 → exceeded）；
- switch/rollback：临时配置文件上切换 → 回退字节级还原原配置；目标缺失
  （`E_STAGE_SWITCH_TARGET_MISSING`）、重复切换（`E_STAGE_SWITCH_NOT_SWITCHED`）均 fail-closed。

原始日志：`evidence/T-1796342273492-c2868f48/step0-cargo-test.log`

## 数据安全

全部用例在 `tempfile::tempdir()` 下的临时库/临时配置文件执行；未打开、未创建、未移动
`~/.callwarden/**` 生产数据根，也未运行真实迁移。
