# CG-D2 实现：`CW_CODEGRAPH_SOURCE` 灰度开关

- 任务：`T-1796655786359-29a34824`
- 步骤：`S-1796655786368-29b5f7cb`（implement，序号 1）
- Executor：`executor-adr-s3` / `executor-adr-s3-inst1` / `executor-adr-s3-20261203`
- 日期：2026-12-07
- 设计口径：`cgd2-precheck.md` §3（本卡冻结）

## 1. 变更清单

| # | 文件 | 变更 |
| --- | --- | --- |
| 1 | `rust_ext/src/daemon/codegraph_source.rs` | **新增**：`CW_CODEGRAPH_SOURCE` 解析、`SourceSpec`/`SourceDecision`、命令级+workspace 级灰度、graph.db 路径解析、观测 JSON、11 个单测 |
| 2 | `rust_ext/src/daemon/mod.rs` | 注册 `pub mod codegraph_source;` |
| 3 | `rust_ext/src/daemon/snapshot_state.rs` | `handle_query_file`：仅当 `symbol`/`file` 灰度级放行时才尝试 K 层；默认 legacy 不读 graph.db |
| 4 | `rust_ext/src/daemon/metrics_handlers.rs` | `handle_status`/`handle_metrics_summary`：K 层 `file_count` 受 `stats` 级开关控制；`query.status` 新增 `codegraph_source` 观测字段 |
| 5 | `rust_ext/src/daemon/fs_handlers.rs` | `handle_file_symbol_content`：灰度放行时用**只读连接**读 graph.db（行重切 + CAS），未命中回落 legacy；删除原「表存在即读 graph」的无条件分支 |
| 6 | `rust_ext/src/daemon/daemon_client_handlers.rs` | `handle_sql_fallback_search_symbols`：`search` 级放行且 graph.db 可用时覆盖 `db_path`；支持 `workspace_instance_id` |
| 7 | `server/daemon_client.py` | `_sql_fallback_search_symbols` 透传 `workspace_instance_id`（workspace 级灰度需要） |
| 8 | `cli/main.py` | `cw status` 增加 `codegraph_source` 一行观测 + 非法配置告警 |

## 2. 核心语义

### 2.1 解析（`codegraph_source.rs`）

```text
resolve(command, workspace_instance_id):
  invalid_config            -> legacy（reason=invalid_config:*）
  source=legacy             -> legacy（source_legacy）
  command ∉ GRAPH_CAPABLE   -> legacy（command_not_graph_capable:<cmd>）
  command ∉ 命令白名单       -> legacy（command_not_in_allowlist:<cmd>）
  ws 白名单存在且 ws 缺失/未命中 -> legacy（workspace_required_by_allowlist / workspace_not_in_allowlist:<ws>）
  否则                       -> graph
```

- `GRAPH_CAPABLE_COMMANDS = ["symbol","file","search","stats"]`；
- `level_allows(["symbol","file"], ws)`：同一灰度级任一命令命中即放行（`query.file`、符号正文共用）；
- `resolve_graph_db_for`：仅当决策为 graph **且** `graph.db` 为常规文件时返回路径，否则 `None`（调用方走 legacy）。

### 2.2 graph.db 位置

`CW_CODEGRAPH_GRAPH_DB` > `default_codegraph_db_path().parent()/graph.db`（即 `~/.callwarden/graph.db`，
受 `CALLWARDEN_HOME` 影响）。纯函数 `graph_db_path_from` 便于测试注入。

### 2.3 只读保证

- 解析只读环境变量与 `Path::is_file`，**不打开任何库**；
- `fs_handlers` graph 分支使用 `SQLITE_OPEN_READ_ONLY | SQLITE_OPEN_NO_MUTEX`，
  不调用 `initialize_or_migrate`（避免误迁移 graph.db）；
- 切回 legacy 只改变解析结果，不重建库（单测 `resolution_does_not_touch_graph_db` 钉住"解析不建文件"）。

## 3. 行为变化（有意，需 Reviewer 确认）

1. **默认 legacy 生效**：`query.status.file_count` 由此前 A3 无条件 K 层值 `1479` 变为 legacy 口径
   `2300`；`CW_CODEGRAPH_SOURCE=graph` 时为 `1479`。这是"默认 legacy"的必然结果。
2. `handle_file_symbol_content` 不再"表存在即读 graph"；graph 读取由开关显式控制。
3. `cw status` 多一行 `codegraph_source:` 输出；`query.status` 多一个 `codegraph_source` 字段（均为增量）。

## 4. 披露与限制

1. **A2 / B 组不纳入灰度**：`query.raw_calls` RPC 不存在，callers/callees/impact/evolution/tests 无 graph
   读路径；若白名单写入这些命令，配置整体 fail-closed 到 legacy 并给出 `unsupported_command`。
2. **生产 graph.db 无 FTS5**（`blob_symbols_fts` 缺失）：graph 模式的 search 走 `LIKE` 回退，
   功能可用、C2 的 trigram 性能口径未在生产生效（缺口 G-D1-4）。
3. **workspace 级灰度对 search 的约束**：直连 RPC 调用方必须显式传 `workspace_instance_id`，
   否则在配置了 workspace 白名单时 fail-closed 到 legacy；Python thin client 已透传。
4. **不改变阶段 3 整库切换**：`codegraph_db_path_template` 语义未触碰；本卡不做 #6 移库。
5. **未修改任何库数据/表结构**；未执行生产 graph.db 的 FTS 重建。
