# CG-D2 test：legacy 回退与开关切换验证

- 任务：`T-1796655786359-29a34824`
- 步骤：`S-1796655786369-2a2d7724`（test，序号 2）
- Executor：`executor-adr-s3` / `executor-adr-s3-inst1` / `executor-adr-s3-20261203`
- 日期：2026-12-08
- 目标（卡内验收）：**切回 legacy 立即生效且无需重建库；开关状态与灰度级别可观测**

## 1. 静态验证

| 验证 | 命令 | 结果 |
| --- | --- | --- |
| 编译 | `cargo check -p callwarden-core --lib --no-default-features --features sqlite-bundled` | OK |
| 开关单测 | `cargo test ... daemon::codegraph_source` | **11 passed / 0 failed** |
| status 单测 | `cargo test ... daemon::metrics_handlers` | **13 passed / 0 failed** |
| 文件/正文 handler | `cargo test ... daemon::fs_handlers` | **72 passed / 1 ignored / 0 failed** |
| search handler | `cargo test ... daemon::daemon_client_handlers` | **26 passed / 0 failed** |
| query.file handler | `cargo test ... daemon::snapshot_state` | **69 passed / 0 failed** |
| Python 语法 | `python -m py_compile cli/main.py server/daemon_client.py` | OK |
| release 构建 | `cargo build --release --bin cw-daemon` | OK（7m08s，55,747,072 B） |

单测覆盖：默认 legacy、graph 全命令、未接入命令强制 legacy、命令白名单命中/未命中、
workspace 白名单命中/未命中/缺失、非法取值 fail-closed、白名单含未接入命令 fail-closed、
大小写不敏感、status JSON 形状、graph.db 路径覆盖、**解析阶段不创建/不写 graph.db**。

## 2. 活体切换演练（新二进制 + 显式任务库隔离）

部署脚本：`cgd2_deploy.py`（停 daemon → 备份 runtime → 替换 exe →
`CW_CODEGRAPH_SOURCE=<源>` + `CW_DAEMON_TASK_DB=callwarden.db` 启动）。
演练脚本与回滚脚本：`cgd2_deploy.py` / `cgd2_rollback_runtime.py`。

### 2.1 legacy（默认，`CW_CODEGRAPH_SOURCE` 未设置）

```text
codegraph_source: legacy (configured=default, commands=all, workspaces=all, graph_db=ok)
files: 2300   symbols: 38848   calls: 290281
search 'query_graph_search' -> 1 hit: rust_ext/src/daemon/services/search.query_graph_search (search.rs:52)
file rust_ext/src/daemon/services/search.rs -> 15 symbols
任务库: Progress 2/4（D 组卡可见，治理正常）
```

### 2.2 graph（`CW_CODEGRAPH_SOURCE=graph`）

```text
codegraph_source: graph (configured=graph, commands=all, workspaces=all, graph_db=ok)
files: 2300   symbols: 38848   calls: 290281
search 'query_graph_search' -> 1 hit（同 legacy）
file rust_ext/src/daemon/services/search.rs -> 15 symbols（同 legacy）
任务库: Progress 2/4（治理正常）
```

**披露（重要）**：graph 模式下 `files` 仍为 2300，因为 A3 的 K 层计数链
（`k_layer_file_count`）需要治理库 `workspaces.repo_id/scope_prefix`，而本次演练的
任务权威库为旧库（无这两列）⇒ 链路 fail-soft 返回 `None`，回落到 legacy 计数。
这是 A3 既有链路对「任务库 = 治理库」的隐式依赖，**不是 D2 开关失效**：
`codegraph_source.source=graph` 已证明决策生效，单测已覆盖命令级判定。
graph 模式的**数据级**对拍属 CG-D1（当前覆盖 1479/2300，且生产图库无 FTS5）。

### 2.3 切回 legacy（同一新二进制，重启）

```text
codegraph_source: legacy (configured=default, commands=all, workspaces=all, graph_db=ok)
files: 2300   symbols: 38848   calls: 290281
search 'query_graph_search' -> 1 hit（与 2.1 完全一致）
任务库: Progress 2/4（治理正常）
```

### 2.4 回滚到部署前 runtime

`cgd2_rollback_runtime.py` 恢复 `previous-20261208_002247/cw-daemon.exe` 并以
`CW_DAEMON_TASK_DB=callwarden.db` 启动；`task next-action D2` 返回
`lifecycle_status=in_progress`、`step_id=S-1796655786369-2a2d7724` ⇒ 治理面恢复正常。

## 3. 库文件不变性（切读只改路径，不重建库）

| 文件 | 演练前 SHA-256 | 演练后 SHA-256 | 判定 |
| --- | --- | --- | --- |
| `graph.db`（17,408,000 B） | `38304578…f172adc` | `38304578…f172adc` | **逐字节一致** |
| `cas.db`（126,443,520 B） | `5a571fc8…7ec355a` | `5a571fc8…7ec355a` | **逐字节一致** |
| `callwarden.db`（1,712,381,952 B） | `39ce10e8…0ce8898` | `a6fa05c1…a9b106` | 大小一致；hash 变化来自本卡 4 次 `task report` 写入 + WAL checkpoint，**非开关所致** |

- 全程未执行 schema 变更、未执行 FTS 重建、未执行 `initialize_or_migrate`；
- graph 读均使用 `SQLITE_OPEN_READ_ONLY`；
- 结论：**切回 legacy 无需重建库**（开关只影响解析结果）。

## 4. 演练中发现的环境缺口（阻断新 runtime 直接上线，owner_route=planner）

**现象**：首次用 `_start_daemon_windows()` 启动新二进制时（未显式钉任务库），
`cw task list` 显示的是 **governance.db** 的卡（A 组 sub-*），
`task next-action D2` 报 `E_TASK_NOT_FOUND_OR_UNAUTHORIZED`、
`lease status` 报 `E_TASK_WORKSPACE_UNBOUND`。

**根因**：`~/.callwarden/daemon/daemon.json` 声明
`"task_db_path": "C:\\Users\\wanpi\\.callwarden\\governance.db"`；
autostart 的 `_config_declared_task_db()` 会把它注入 `CW_DAEMON_TASK_DB`（env 优先）。
而 CG-A/C/D 组任务卡实际在 `callwarden.db`（`governance.db` 只有 A 组历史副本），
⇒ 一旦按配置重启，任务权威被切到治理库，D 组卡不可见。

**现状**：部署前运行中的 daemon 由更早会话以显式
`CW_DAEMON_TASK_DB=callwarden.db` 启动，因此一直正常；本次已按同一口径回滚恢复。

**处置**：本卡只记录缺口，不改 `daemon.json`、不迁移任务库（属 D3 冷加载/移库范围）：
- G-D2-ENV-1：`daemon.json.task_db_path=governance.db` 与真实任务权威（`callwarden.db`）不一致；
- G-D2-ENV-2：新二进制上线前必须先解决任务库权威一致 + binding（`task_workspace_bindings`）问题；
- G-D2-ENV-3：A3 K 层计数链对治理库 schema 的隐式依赖（旧库无 `repo_id/scope_prefix` 时静默回落）。

## 5. 结论

- **通过**：默认 legacy、命令级/观测字段、切回 legacy 结果一致且不重建库、库文件不变性；
- **带披露通过**：graph 模式数据级结果与 legacy 相同（A3 链路 fail-soft），
  实际 grayscale 数据验证依赖 CG-D1 的覆盖/FTS 修复；
- **未执行**：生产常态部署保持新二进制（因 §4 任务库权威缺口，已回滚到旧 runtime，
  待缺口修复后由部署卡上线）。
