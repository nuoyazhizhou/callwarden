# CG-D1I：Rust 权威任务库默认路径支持 CALLWARDEN_HOME —— 交付证据

- 任务：`T-1796427840487-60dd7ab0`
- 关联：CG-D1H（`T-1796426619683-234e9728`）复核相邻 finding
- 范围：`rust_ext/src/daemon/config.rs`（`default_authority_task_db_path` + 测试隔离）
- 结论：**已修复**。裸启动且 `daemon.json` 未声明 `task_db_path` 时，权威任务库
  默认路径不再越过 `CALLWARDEN_HOME` 落到生产库。

---

## 1. 缺陷

```rust
pub fn default_authority_task_db_path() -> PathBuf {
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .unwrap_or_default();
    ...
    home.join(".callwarden").join("callwarden.db")
}
```

只读 `USERPROFILE/HOME`，忽略 `CALLWARDEN_HOME`。影响：隔离 harness 只设
`CALLWARDEN_HOME`（不设 `USERPROFILE/HOME`）并裸启动 daemon 时，
`resolve_authority_task_db_path()` 解析出的默认任务库仍是生产
`%USERPROFILE%\.callwarden\callwarden.db`；若 `daemon.json` 未声明
`task_db_path`，隔离运行会直接打开生产任务库。

## 2. 修复

- 新增 `user_home_root()`：`CALLWARDEN_HOME`（trim 后非空，复用 CG-D1H 的
  `callwarden_home_override()`）> `USERPROFILE` > `HOME`；
- `default_authority_task_db_path()` 改用该 home 根；
- 三者全缺失仍返回空 `PathBuf`（保持 `resolve_task_db_path()` fail-closed 语义，
  绝不回退 registry 父目录或相对路径）。

优先级链保持不变：
`CW_DAEMON_TASK_DB` > `--config` 显式声明 `task_db_path` > `CALLWARDEN_HOME/.callwarden/callwarden.db` > `USERPROFILE/HOME/.callwarden/callwarden.db`。

## 3. 顺带修复：测试隔离竞态（诚实披露）

新增用例使 `config` 模块的环境变量竞争概率上升，重复运行 10 次暴露
**4/10 偶发失败**：

```text
test daemon::config::tests::test_default_config_paths ... FAILED
panicked at src\daemon\config.rs:1095:
assertion `left == right` failed
```

根因：`test_default_config_paths` 直接读取 `USERPROFILE/HOME` 却**未持**
`DAEMON_ENV_LOCK`，与并行执行的环境改写用例（`set_home` 临时改
`USERPROFILE`）竞态。该缺陷在本次改动前已存在，只是新用例放大了触发概率。

修复：该用例改用 `IsolatedDaemonEnv::new()` 持锁并固定主目录
（`set_home("/home/e2e")`），期望值由同一状态下的
`data_root::default_data_root()` 推导，跨平台一致。

修复后连续 10 次：`failures=0/10`。

## 4. 新增测试

| 用例 | 断言 |
| --- | --- |
| `test_default_task_db_path_prefers_callwarden_home` | 仅设 `CALLWARDEN_HOME=/home/run-root`（`USERPROFILE/HOME=/home/platform`）→ `<home>/.callwarden/callwarden.db`；`DaemonConfig::default().task_db_path` 与 `resolve_task_db_path()` 同值 |
| `test_default_task_db_path_ignores_blank_callwarden_home` | `CALLWARDEN_HOME="   "` → 回落 `/home/platform/.callwarden/callwarden.db` |

既有 `test_default_task_db_path_is_authority` / `test_resolve_task_db_path_*` /
`test_apply_env_overrides_task_db` 全部保持通过（无 CALLWARDEN_HOME 时行为不变）。

## 5. 验证

```text
rustfmt --edition 2021 rust_ext/src/daemon/config.rs    → 无额外改动

cargo test --no-default-features --features sqlite-bundled --lib daemon::config::tests
→ 48 passed; 0 failed（含新增 2 例；重复 10 次 failures=0/10）

cargo check --lib（默认 features）
→ Finished dev profile in 5.73s；EXIT=0（212 条 warning 均为既有文件）
```

## 6. 边界

- 不改 `data_root` / registry / 配置文件路径（CG-D1H 已修）；
- 不改 Python `config.py`（其 `DB_PATH` 仍按 `USERPROFILE/HOME`；隔离 harness
  同时设置两者，实际行为一致）；
- 不改任务库优先级链路，仅补 home 根的第三来源。
