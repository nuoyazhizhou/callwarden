# CG-D1P-RUNTIME implement：任务库权威统一 + 部署新 runtime

- 任务：`T-1796686653832-0e661544`「[ADR-S3] CG-D1P-RUNTIME：任务库权威统一 + 部署含 C1/C2/D2 的 runtime」
- 步骤：`S-1796686653858-0feddb68`（implement，序号 1）
- Executor：`executor-adr-s3` / `executor-adr-s3-inst1` / `executor-adr-s3-20261203`
- 日期：2026-12-08
- 脚本：`cgd1p_runtime_deploy.py`（同目录）

## 1. 变更清单

| 对象 | 变更前 | 变更后 |
| --- | --- | --- |
| `~/.callwarden/daemon/daemon.json` | SHA-256 `54D4F534…2038`；`task_db_path=…\governance.db` | SHA-256 `EE02040F…D22E`；`task_db_path=…\callwarden.db` |
| 配置备份 | — | `~/.callwarden/daemon/daemon.json.bak-cgd1p-20261208_073905`（SHA-256 `54D4F534…2038`，与变更前逐字节一致） |
| `~/.callwarden/runtime/current/cw-daemon.exe` | 56,235,520 B；SHA-256 `E6744F6D…E95B`（12-06 08:09:10） | 55,747,072 B；SHA-256 `89CC0D8B…3433`（12-08 00:20:38，含 C1/C2/D2） |
| runtime 备份 | — | `~/.callwarden/runtime/previous-20261208_073905`（exe SHA-256 `E6744F6D…E95B`） |

`daemon.json` 其余键（`registry_db_path`、`data_root`、`stage_toggle_db_path`、`toolchain_db_path` 等）**保持不变**。

## 2. 执行记录（脚本输出）

```text
daemon pid: 27584
old exe sha256: e6744f6d5fb20185a9cdb5c1f26f2e89280a5c7a93f96992cf0efaea7969e95b
daemon.json sha256: 54d4f534da97376ea7c3f248e6e3328d5e7b13b107b3edad38fb296b8aae2038
NEW_EXE sha256: 89cc0d8b55072bbf79d0b95dcb98d6f2f4050e984c186c3b8be8299dbbb33433 size=55747072
config backup: ...\daemon.json.bak-cgd1p-20261208_073905 sha256=54d4f534...2038
task_db_path: C:\Users\wanpi\.callwarden\governance.db -> C:\Users\wanpi\.callwarden\callwarden.db
daemon.json sha256 after: ee02040f1c6d0fa14887320f44330ffb8b7d050c3f7fb6cfe872a315f906d22e
daemon stopped
runtime backup: ...\runtime\previous-20261208_073905 exe_sha256=e6744f6d...e95b
deployed exe sha256: 89cc0d8b...3433
env CW_DAEMON_TASK_DB=<unset>
env CW_CODEGRAPH_SOURCE=<unset>
autostart: True
daemon ready pid=17828
```

## 3. 关键证明：按配置启动，而非 env 覆盖

- 停 daemon 后，启动前在**客户端进程内显式清除** `CW_DAEMON_TASK_DB` 与 `CW_CODEGRAPH_SOURCE`；
- `server/daemon_autostart._start_daemon_windows()` 的 `setdefault` 逻辑因此走
  `_config_declared_task_db(daemon.json)` = `C:\Users\wanpi\.callwarden\callwarden.db`；
- 新进程命令行仍为裸 `cw-daemon.exe`（与旧进程同口径），配置文件即权威来源。

## 4. 就绪与即时验证

| 验证 | 结果 |
| --- | --- |
| `cw daemon ping` | `status=ok`，`pid=17828`，`transport=https`，`task_db_fingerprint=4887dddc…204b42c` |
| 进程 | `cw-daemon.exe` pid=17828，Created 2026-12-08 07:39:10 |
| `cw status` | `status=ok`，`workspace_instance_id=4baea3ff12c2ea5c`，files=2301 / symbols=38875 / calls=290416 |
| **D2 观测面** | `codegraph_source: legacy (configured=default, commands=all, workspaces=all, graph_db=ok)` |
| 任务卡可见性 | D1 `T-1796655786003-145dc7b4`=in_progress；D2 `T-1796655786359-29a34824`=closed；D3 `T-1796654835333-bc0f8c10`=in_progress；本卡与 FTS 前置卡均可见 |
| **C1 冒烟** | `workspace.file.symbol_content`（`search.rs` / `query_graph_search`）返回 `content_source` + 2,190 字符正文，首行 `pub fn query_graph_search(` |
| **C2 冒烟** | `mcp.daemon_client.sql_fallback_search_symbols`（`query_graph_search`，limit=5）返回 1 条：`search.rs:52` |

## 5. 库文件不变性（部署前后）

| 文件 | 部署前 SHA-256 | 部署后 SHA-256 | 判定 |
| --- | --- | --- | --- |
| `graph.db`（17,408,000 B） | `38304578568E…F172ADC` | `38304578568E…F172ADC` | 一致 |
| `cas.db`（126,443,520 B） | `5A571FC8FA76…E7EC355A` | `5A571FC8FA76…E7EC355A` | 一致 |

本步未执行 schema 变更、未建 FTS、未移动/删除任何库文件。

## 6. 回滚预案（如需）

1. `taskkill /F /PID <新 daemon pid>`；
2. 复制 `runtime/previous-20261208_073905/cw-daemon.exe` → `runtime/current/cw-daemon.exe`；
3. 复制 `daemon/daemon.json.bak-cgd1p-20261208_073905` → `daemon/daemon.json`
   （SHA-256 应回到 `54D4F534…2038`）；
4. 以显式 `CW_DAEMON_TASK_DB=~/.callwarden/callwarden.db` 启动（D2 演练已实测治理面恢复）。

## 7. 红线核对

- 未删除/移动/改名任何 `*.db`；
- 未修改源码、未重建库、未建 FTS（FTS 归 `T-1796686658959-3ffdd30c`）；
- 未触碰 EPIC `T-1796108999469-6b442af4`；D1/D3 未被 claim。
