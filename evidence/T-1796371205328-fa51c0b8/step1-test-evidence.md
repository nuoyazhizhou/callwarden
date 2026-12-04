# T-1796371205328-fa51c0b8 证据：mcp.common.get_db_path_for_daemon 切库回归

## 1. 现象（部署后切库验证捕获）

时间：2026-12-04 15:58（runtime `20261204-154042`，commit `9c103ab`）。
操作：`~/.callwarden/daemon/daemon.json` 的 `task_db_path` 指向
`C:\Users\wanpi\.callwarden\governance.db`，`cw daemon start` 后执行 `cw search`：

```
✗ 执行子命令 'search' 失败: internal_error: build_and_publish 失败:
  prepare file_instances query failed: no such table: file_instances
```

同一时刻 `cw task show T-1796368918742-9733db08` 与 `cw task status-tree
T-1796110611001-a2144a64` 正常（治理库 1951 条任务可见），即故障面**只在代码图谱**。

回滚 `task_db_path` → `callwarden.db` 并重启 daemon 后，`cw search` 立即恢复：

```
搜索结果: 'resolve_authority_task_db_path' （共 1 个）:
  [ 1] fn rust_ext/src/daemon/config.resolve_authority_task_db_path
       rust_ext/src/daemon/config.rs:194
```

## 2. 根因

`mcp.common.get_db_path_for_daemon` 的消费方是
`server/_mcp_common.py::_get_db_path_for_daemon()`，该方法把返回值当作 daemon
`snapshot.publish` 的**源库**（代码图谱库，含 `file_instances` / `file_contents` /
`symbols`）。提交 `9c103ab` 把它一并改为 `config::resolve_authority_task_db_path()`，
切库后返回 `governance.db`（G 层 70 表，无代码图谱表），publish 预编译 SQL 时失败。

即：该 RPC 名虽为 "db_path_for_daemon"，但语义是**代码图谱源库**，不是任务库。

## 3. 修复

`rust_ext/src/daemon/_mcp_common_handlers.rs`：

- `handle_get_db_path_for_daemon` 改用 `config::default_codegraph_db_path()`
  （切库前由 `default_authority_task_db_path()` 提供，两者同为
  `~/.callwarden/callwarden.db`，行为等价，故切库前不会暴露）；
- 模块与函数 docstring 记录切库回归根因与「不跟随 `task_db_path`」不变量；
- 新增 `test_does_not_follow_task_db_env`：持
  `config::test_env_lock::DAEMON_ENV_LOCK` 将 `CW_DAEMON_TASK_DB` 指向
  `C:\fake\governance.db`，断言返回值仍以 `callwarden.db` 结尾。

## 4. 测试

```
cargo test --no-default-features --features sqlite-bundled --lib mcp_common
test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 2735 filtered out
```

## 5. 切库安全性旁证（本次只读核查）

`governance.db` 与 `callwarden.db` 的治理/PKI 表逐项同名（70 表 vs 126 表，
`pki_principals` / `pki_issued_certs` / `pki_revocations` / `pki_enrollment_tokens` /
`agent_registrations` / `task_*` / `workspace_principal_grants` 全在），
故 `task_db_path` 切到治理库不会让 PKI/principal 台账失表。

## 6. 待执行（不属本任务验收）

修复需重新部署 release（daemon 二进制），随后再次 `task_db_path` →
`governance.db` 并复跑 `cw search` + `cw task status-tree`。
