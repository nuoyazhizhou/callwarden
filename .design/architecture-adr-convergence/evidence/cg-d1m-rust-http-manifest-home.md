# CG-D1M：Rust `http_manifest_dir()` 支持 CALLWARDEN_HOME —— 交付证据

- 任务：`T-1796431338851-e7a05d5c`
- 关联：CG-D1L（`T-1796430957222-0cc11b34`）证据 §5 登记的 Rust 侧相邻缺口；
  `tests/acceptance/harness/bootstrap/BOOTSTRAP_CONTRACT.md` §3 标注的最高优先隔离漏洞
- 范围：`rust_ext/src/daemon/http_server.rs`、`rust_ext/src/daemon/config.rs`、
  harness 文档两处
- 结论：**已修复**。manifest 目录与权威任务库/配置根共用同一 home 解析。

---

## 1. 缺陷

```rust
pub fn http_manifest_dir() -> PathBuf {
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .unwrap_or_default();
    ...
}
```

只读 `USERPROFILE/HOME`。隔离 harness 只设 `CALLWARDEN_HOME` 时，daemon 仍把
`http-daemon.<authority>.manifest.json` 写进生产 `~/.callwarden`；Windows 上
`authority_id` 为 `current_daemon_owner_key()`（同 owner 同名），测试 daemon
会覆盖生产 manifest，对生产客户端制造 `E_HTTP_MANIFEST_STALE`
（`BOOTSTRAP_CONTRACT.md` §3 的「🔴 关键坑」）。

## 2. 修复

- `config.rs`：`user_home_root()` 提升为 `pub(crate)`（逻辑不变：`CALLWARDEN_HOME`
  trim 后非空 > `USERPROFILE` > `HOME`，空白忽略）；
- `http_server.rs::http_manifest_dir()` 改为
  `super::config::user_home_root()` → `home.join(".callwarden")`；
  三者全缺失仍回退 `DEFAULT_DATA_ROOT`（保持原有「可写不阻断启动」语义）；
- 与 `default_authority_task_db_path()`（CG-D1I）、`bare_config_root()`（CG-D1H）、
  Python `config.CALLWARDEN_DIR`（CG-D1K/D1L）同源，Rust 侧 home 解析收敛为单函数。

## 3. 新增测试（http_server.rs `mod tests`）

新增 `HomeEnvGuard`：持 `crate::daemon::config::test_env_lock::DAEMON_ENV_LOCK`
（与 `IsolatedDaemonEnv` 共用同一把锁，避免跨模块 env 竞态），drop 时精确恢复
`CALLWARDEN_HOME/USERPROFILE/HOME`。

| 用例 | 断言 |
| --- | --- |
| `test_http_manifest_dir_prefers_callwarden_home` | `CALLWARDEN_HOME=/home/run-root`（另有 `USERPROFILE/HOME=/home/platform`）→ `<run-root>/.callwarden` |
| `test_http_manifest_dir_trims_callwarden_home` | `"  /home/run-root  "` → trim 后生效 |
| `test_http_manifest_dir_ignores_blank_callwarden_home` | `"   "` → 回落 `USERPROFILE/.callwarden` |
| `test_http_manifest_dir_falls_back_to_default_data_root` | 三来源全缺失 → `DEFAULT_DATA_ROOT` |

## 4. 文档同步

- `BOOTSTRAP_CONTRACT.md` §3：`http_manifest_dir()` 读取顺序更新为
  `CALLWARDEN_HOME → USERPROFILE → HOME`，历史「关键坑」改为已修复说明；
  harness 仍同时覆盖 `USERPROFILE`，因为被启动的**冻结候选二进制可能早于 CG-D1M**；
- `daemon_bootstrap.py` 模块 doc 同步（隔离手段说明更新，代码逻辑未改）。

## 5. 验证

```text
rustfmt --edition 2021 <两文件> → 无语法错误
cargo test --no-default-features --features sqlite-bundled --lib \
    daemon::http_server::tests::test_http_manifest_dir
→ 4 passed; 0 failed

cargo test --no-default-features --features sqlite-bundled --lib daemon::config::tests
→ 48 passed; 0 failed

cargo check --lib（默认 features）
→ Finished dev profile in 19.20s；exit 0（warning 均为既有文件）
```

## 6. 诚实披露：rustfmt 整文件改动已回退

首次对 `http_server.rs` 执行单文件 `rustfmt` 时，该文件历史区域本就不符合
rustfmt（`mod` 重排、长表达式换行等），产生约 100 行与本任务无关的格式化差异。
为避免把未归属的格式化变更带入提交：

1. `git checkout -- rust_ext/src/daemon/http_server.rs` 恢复；
2. 只重新应用两处目标 hunk（`http_manifest_dir` + 测试块）。

最终 `git diff` 仅 2 个 hunk（`@@ -2380`、`@@ -6030`），无无关格式化噪声；
`config.rs` 仅「可见性 + doc」5 行。

## 7. 边界

- 未改 harness 运行时逻辑（仍同时覆盖 `USERPROFILE`，兼容旧候选）；
- 不改 Python / 部署脚本；
- 未触发重新部署（运行时仍为既有构建；本改动需下次部署才进入 runtime）。
