# T-1796109724132-2490eaa8 step#4（tasks.md 8.5）证据：配置切换与回退

- 任务：T-1796109724132-2490eaa8（[ADR-S2] 阶段 2：迁移执行校验切换）
- 步骤：S-1796109724148-2581c98c（step#4 / 8.5）
- 目标文件：`rust_ext/src/daemon/config.rs`（既有文件扩展，step 白名单）
- Requirements：15.8（阶段切换只改配置路径，不写旧文件）、15.9（验收失败恢复原配置路径并重启）

## 交付内容

### 内存级 API

- [`DaemonConfig::switch_stage2_task_db(governance_path)`]：`task_db_path` →
  `governance.db`，同时快照 `StageSwitchRecord`（原 task_db/codegraph 模板/
  toolchain 路径 + 目标 + 时间）。
  - Req 15.8：只改配置路径字段，**不打开、不写任何数据库文件**；
  - 图谱（`codegraph_db_path_template`）与 `toolchain_db_path` 保持原值——
    K 层数据（符号/调用边/toolchain，7.2 `LAYER_K_TOOLCHAIN`）暂留旧库，
    运行时**只读**使用；强制只读由任务 `T-1796109792551-129f25d4`（§9 双库
    运行语义）承接，本函数只负责路径；
  - fail-closed：治理库不存在 → `E_STAGE_SWITCH_TARGET_MISSING`；
    重复切换（已指向目标）→ `E_STAGE_SWITCH_NOT_SWITCHED`（防止把原值覆盖
    进记录破坏回退）。
- [`DaemonConfig::rollback_stage2_task_db(record)`]（Req 15.9）：按记录恢复
  三个路径字段；记录与当前 `task_db_path` 不符 → 拒绝（fail-closed）；重启
  由运维执行（runbook），本函数只恢复配置态。

### 文件级 API（持久化）

- [`DaemonConfig::save_to_file`]：序列化写配置 JSON。
- [`DaemonConfig::switch_stage2_config_file(config_path, governance_path)`]：
  配置文件存在 → 加载；不存在 → 从 `Default` 生成最小自洽配置。存在时先把
  原文件**字节级**复制为 `<config>.stage2-backup`；切换校验失败则删除刚生成
  的备份保持现场干净；最后落盘。返回 (记录, 备份路径)。
- [`DaemonConfig::rollback_stage2_config_file(config_path)`]：从备份**字节级**
  恢复原配置文件（最忠实回退）；备份不存在（切换前无配置文件或备份被删）→
  fail-closed `E_STAGE_SWITCH_NOT_SWITCHED`。返回被移除的切换记录供证据落档。

### `ConfigError` 扩展

新增变体 `StageSwitch(String)`（消息含稳定码 `E_STAGE_SWITCH_TARGET_MISSING` /
`E_STAGE_SWITCH_NOT_SWITCHED` / `E_STAGE_SWITCH_IO` / `E_STAGE_SWITCH_SERIALIZE`），
风格对齐既有 `StorageConflict(String)`。

## 测试

`cargo test --lib daemon::config` 34/34（新增 6 个）：
- `test_switch_stage2_updates_task_db_only`：切 task_db；图谱/toolchain 保持旧库；
- `test_switch_stage2_missing_target_fail_closed`：目标缺失拒绝、字段不变；
- `test_switch_stage2_repeated_rejected`：重复切换拒绝；
- `test_rollback_stage2_restores_paths`：回退恢复 + 错记录拒绝；
- `test_stage2_config_file_roundtrip_and_rollback`：备份生成 → 持久化切换 →
  字节级回退（恢复后字节与原文件一致）；
- `test_stage2_config_file_missing_target_keeps_site_clean`：校验失败现场干净
  （无备份残留、原文件未改写）；
- `test_stage2_config_file_absent_creates_minimal_and_rollback_fails_closed`：
  无配置文件时生成最小配置；无备份时文件级回退 fail-closed。

## 观察记录

- `test_default_config_paths` 出现过一次并行环境变量隔离竞态失败（USERPROFILE
  隔离被并发破坏，第一次运行 34/34 全绿，rustfmt 后一次失败，单独重跑与套件
  重跑均全绿）——既有 `IsolatedDaemonEnv` 隔离机制的偶发（U-08 已知竞态面），
  非本次改动引入；观察项披露。
- 全量回归结果随 report 上报（预期含 HEAD 3ca07c9 相邻缺陷失败项，见 step#3 披露）。
