# CG-D1H：Rust 裸启动默认配置路径支持 CALLWARDEN_HOME —— 交付证据

- 任务：`T-1796426619683-234e9728`
- 关联：CG-D1G（`T-1796426138543-1d1a5dd0`）复核相邻 finding
- 范围：`rust_ext/src/daemon/config.rs`（`candidate_config_path` 默认根 + 单测）、
  `docs/deployment.md`、本证据
- 结论：**已修复**。裸启动（不带 `--config` / `CW_DAEMON_CONFIG`）的默认配置根
  现在与部署脚本、Python autostart 同口径；`data_root` / registry / task_db
  的默认语义不变。

---

## 1. 缺陷

`config.rs::candidate_config_path()` 在无 `--config` / `CW_DAEMON_CONFIG` 时：

```rust
let data_root = match std::env::var("CW_DAEMON_DATA_ROOT") {
    Ok(v) if !v.trim().is_empty() => PathBuf::from(v.trim()),
    _ => super::data_root::default_data_root(),   // USERPROFILE/HOME，忽略 CALLWARDEN_HOME
};
```

`data_root::default_data_root()` 只认 `USERPROFILE`（Windows）或 `HOME`（其他），
不读 `CALLWARDEN_HOME`。而 CG-D1G 已把部署脚本与
`server/daemon_autostart.py::_daemon_config_json_path` 改为
`CALLWARDEN_HOME > USERPROFILE > HOME`，导致隔离 harness 裸启动 daemon 时
仍会自举/读写生产 `~/.callwarden/daemon/daemon.json`。

## 2. 修复

新增两个私有辅助函数并由 `candidate_config_path()` 使用：

```text
--config（CONFIG_PATH） > CW_DAEMON_CONFIG
  > CW_DAEMON_DATA_ROOT
  > <CALLWARDEN_HOME>/.callwarden/daemon/daemon.json
  > 平台默认（Windows %USERPROFILE%\.callwarden\daemon；其他 /var/lib/callwarden）
```

- `callwarden_home_override()`：读取 `CALLWARDEN_HOME` 并 trim，空白视为未设置；
- `bare_config_root()`：`CW_DAEMON_DATA_ROOT` → `CALLWARDEN_HOME` →
  `data_root::default_data_root()`；
- 空白 `CW_DAEMON_DATA_ROOT` 仍按未设置处理（与原实现一致）。

边界（刻意不改）：
- `data_root` / `registry_db_path` / `stage_toggle_db_path` 的默认推导不变
  （`default_data_root()` 未改），避免扩大数据根语义变更面；
- `default_authority_task_db_path()`（`~/.callwarden/callwarden.db`）不变，
  权威任务库仍按 ADR-S3 配置（`task_db_path`）或环境变量解析。

## 3. 测试

新增 5 个 Rust 单测（`config.rs` 测试模块），并把握手守卫的隔离变量扩展为
`USERPROFILE / HOME / CALLWARDEN_HOME`（避免宿主环境泄漏）：

| 用例 | 断言 |
| --- | --- |
| `test_bare_config_root_prefers_callwarden_home` | `CALLWARDEN_HOME=<tmp>/run` → `<tmp>/run/.callwarden/daemon/daemon.json` |
| `test_bare_config_root_data_root_env_wins_over_callwarden_home` | 同时设置两者 → `CW_DAEMON_DATA_ROOT/daemon.json` |
| `test_bare_config_root_defaults_without_overrides` | 仅设主目录 → 平台默认数据根 + `/daemon.json` |
| `test_bare_config_root_whitespace_callwarden_home_is_ignored` | `CALLWARDEN_HOME="   "` → 平台默认（不生成空相对路径） |
| `test_configured_task_db_path_reads_from_callwarden_home` | 端到端：`<CALLWARDEN_HOME>/.callwarden/daemon/daemon.json` 中 `task_db_path` 被正确读出 |

命令与结果见 §4（构建日志 `C:\git_work\cw-deploy\cargo-test-d1h.log`）。

## 4. 验证记录

```text
# 全局 rustfmt 禁用，仅单文件格式化（改动量与格式化前一致：116+/11-）
rustfmt --edition 2021 rust_ext/src/daemon/config.rs   → 无额外改动

# 单测（项目权威 feature 集）
cd rust_ext
cargo test --no-default-features --features sqlite-bundled --lib daemon::config::tests
→ test result: ok. 46 passed; 0 failed; 0 ignored; 2728 filtered out; finished in 0.08s
   （日志 C:\git_work\cw-deploy\cargo-test-d1h.log，EXIT=0；
     含新增 5 用例与全部既有 config 用例，无回归）

# 默认 features 编译检查（CG-G4F 教训：不能只验 sqlite-bundled）
cargo check --lib
→ Finished `dev` profile ... in 59.88s，EXIT=0
   （日志 C:\git_work\cw-deploy\cargo-check-d1h.log；212 条 warning 均为
     既有文件（cli/external.rs 等），本次新增符号均被 `candidate_config_path`
     使用，未新增 dead_code / unused 警告）
```

## 5. 边界与不做的事

- `data_root::default_data_root()` 未改：数据根 / registry / stage_toggle 的默认
  路径语义保持原状（`USERPROFILE/HOME` 或 `/var/lib/callwarden`），本卡只修
  **配置路径**推导。
- `default_authority_task_db_path()` 未改：权威任务库仍按
  `CW_DAEMON_TASK_DB` > `--config` 声明 `task_db_path` > `~/.callwarden/callwarden.db`
  解析（ADR-S3 口径）。
- 无 CALLWARDEN_HOME 时行为逐字不变（平台默认分支原样保留）。
- 本卡无 runtime 二进制变更；部署脚本与 autostart 已在 CG-D1G 修复，本卡只补齐
  第三条启动链（裸启动）。若需让运行中的 `runtime/current` 也带上该修复，需要
  后续按部署流程重新构建部署（本卡未执行，避免未经授权的维护窗口）。

## 6. 提交

见任务 `T-1796426619683-234e9728` 的提交（含 task_id）。

