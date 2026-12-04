# T-1796368918742-9733db08 证据清单（阶段 3 缺陷：config 的 task_db_path 被 env 无条件压制）

任务：`T-1796368918742-9733db08`（父=`T-1796110611001-a2144a64`）
角色：Executor（`executor-adr-s3` / `executor-adr-s3-inst1` / session `executor-adr-s3-20261204`）
日期：2026-12-04

## 1. 变更白名单（本任务实际修改）

| 文件 | 改动要点 |
| --- | --- |
| `rust_ext/src/daemon/config.rs` | 新增单一权威解析入口：`set_config_path()` + `CONFIG_PATH: OnceLock` + `candidate_config_path()` + `configured_task_db_path()` + `resolve_authority_task_db_path()`；测试隔离常量补 `CW_DAEMON_CONFIG`；新增 3 个单测 |
| `rust_ext/src/daemon/dispatch.rs` | `task_db_path_from_env()` 改为委托统一入口（保留空路径→`None` fail-closed） |
| `rust_ext/src/daemon/auth_principal.rs` | `PrincipalRegistry::from_env` 改为委托统一入口（PKI principal 台账） |
| `rust_ext/src/cli/pki.rs` | `resolve_db_path()` 改为委托统一入口（`cw pki` 台账） |
| `rust_ext/src/bin/cw_daemon.rs` | unix/windows 两个 `main()` 在 CLI 解析后登记 `--config`（`set_config_path`） |
| `rust_ext/src/daemon/handlers/graph_model.rs` | governance 连接路径改用统一入口（原 `DaemonConfig::default()` 读不到 `--config`） |
| `rust_ext/src/daemon/_mcp_common_handlers.rs` | `mcp.common.get_db_path_for_daemon` 改用统一入口 |
| `server/daemon_autostart.py` | 新增 `_config_declared_task_db()`；两个 spawn 点的 `CW_DAEMON_TASK_DB` 注入改为 `setdefault(配置声明值 or 历史默认值)` |
| `tests/test_daemon_autostart_windows.py` | 覆盖「配置未声明→注入默认值」与「配置已声明→注入声明值」两分支 |

## 2. 解析优先级（验收 a）

`config::resolve_authority_task_db_path()`：

1. 环境变量 `CW_DAEMON_TASK_DB`（非空，显式覆盖）；
2. `--config` 配置文件**显式声明**的 `task_db_path`（原始 JSON 键存在性判定，
   与 serde `default` 区分）；
3. `default_authority_task_db_path()`（`~/.callwarden/callwarden.db`）。

配置文件定位：进程登记 `--config`（`cw_daemon`）> `CW_DAEMON_CONFIG` >
`<data_root>/daemon.json`（与 `daemon_autostart._daemon_config_json_path()` /
`refresh_shared_runtime.ps1` 一致）。

## 3. 测试证据

### 3.1 Rust 编译

```
cargo check --no-default-features --features sqlite-bundled --lib --bins
EXIT=0
```

### 3.2 Rust 单测（`rust_ext/`）

```
cargo test --no-default-features --features sqlite-bundled --lib daemon::config::tests
test result: ok. 41 passed; 0 failed; 0 ignored; 0 measured; 2696 filtered out
```

新增用例（均通过）：

- `test_configured_task_db_path_declared_vs_undeclared`
- `test_resolve_authority_task_db_path_env_wins_over_config`
- `test_resolve_authority_task_db_path_missing_config_falls_back`

```
cargo test --no-default-features --features sqlite-bundled --lib mcp_common
test result: ok. 2 passed; 0 failed
```

```
cargo test --no-default-features --features sqlite-bundled --lib graph_model
test result: FAILED. 15 passed; 1 failed
  失败用例：daemon::handlers::graph_model_migration::tests::compare_uses_governance_baseline_and_tolerance
  根因（pre-existing，与本任务无关）：commit c54937f「compare 改为逐路径符号比对」把
  偏差口径改为「共有路径」，但未同步该用例期望（仍断言 within_tolerance=false）。
  证据：reindex_compare.rs 未被本任务修改（git status 无该文件），
  compare 主流程只对 graph/legacy 同相对路径计数（reindex_compare.rs:298-319）。
```

### 3.3 Python 测试

```
python -m pytest tests/test_daemon_autostart_windows.py tests/test_daemon_autostart.py tests/test_host_process_registry.py -q
118 passed
```

其中新增/改写：

- `test_start_daemon_windows_injects_authority_task_db`（配置未声明 → `CW_DAEMON_TASK_DB == config.DB_PATH`）
- `test_start_daemon_windows_respects_config_declared_task_db`（配置声明 governance.db → 注入声明值，不等于旧库默认）

## 4. 验收项对照

| 验收 | 结论 | 证据 |
| --- | --- | --- |
| a) 单一权威解析入口 + 三条优先级 | PASS | §2 + §3.2 三个新测 |
| b) autostart 在配置已声明时不再注入默认值 | PASS | §3.3 两个新测 |
| c) 新增单测覆盖三条优先级分支 | PASS | §3.2 |
| d) 相关模块 cargo test 通过 | PASS（1 项 pre-existing 失败已定位为 c54937f 遗留） | §3.1/§3.2 |
| e) 部署后 `cw daemon health` + `cw task status-tree` 在新库可见 1950 条任务 | 待部署步骤执行 | 本证据不含部署 |

## 5. 残留与相邻缺陷

- `graph_model_migration::compare_uses_governance_baseline_and_tolerance` 期望过期
  （c54937f 引入逐路径口径时漏改），建议另立测试修复任务。
- `codegraph_db_path_template` 缺省仍回落 `~/.callwarden/callwarden.db`（代码图谱
  读路径未 cutover），因此 #6「移动旧库」仍不可执行（见检查点 §16.2）。
