# 任务 21.4 证据：daemon 不可用行为测试

- 任务：`T-1796110856410-c592f59c`（step 3 / `S-1796110856428-c69f7fb4`）
- 日期：2026-12-06
- Requirements：1.4

## 1. 交付内容

新增 `tests/convergence/test_daemon_unavailable.py`，三层断言 daemon 不可用时的 fail-closed 行为：

| 层 | 测试 | 断言 |
|---|---|---|
| RPC | `test_rpc_client_reports_daemon_unavailable` | `HttpDaemonRpcClient(endpoint="https://127.0.0.1:9")` 调用抛 `DaemonUnavailableError`（不回退本地 SQLite / Python 影子 daemon） |
| CLI（真实子进程） | `test_cli_exits_nonzero_without_opening_any_db` | `python cw.py graph-model repo list --json` 在隔离 `CALLWARDEN_HOME`（`CALLWARDEN_SKIP_AUTO_SETUP=1`、`CW_DAEMON_HTTP_ENDPOINT=https://127.0.0.1:9`、`CW_DAEMON_BIN` 不存在、autostart/probe 窗口 0）下：退出码非零、stderr 出现 `DaemonUnavailableError`、home 下 **零个 `*.db`** |
| 命令 | `test_command_propagates_without_sqlite` | `run_graph_model_command(["repo","list"])` 在 `call_daemon` 抛 `DaemonUnavailableError` 时原样上抛，且 `sqlite3.connect` 一次都不被调用 |

## 2. 验收执行

```
python -m pytest tests/convergence/test_daemon_unavailable.py -q
... [100%]  3 passed
```

- 子进程实测 stderr 尾部：`DaemonUnavailableError: mTLS 客户端证书缺失…（ADR-002 单轨，禁止回退明文）`，
  exit=1；隔离 home 仅创建 `.callwarden/` 目录，无任何数据库文件。

## 3. 回滚条件

删除 `tests/convergence/test_daemon_unavailable.py` 即可（纯测试，无运行时影响）。
