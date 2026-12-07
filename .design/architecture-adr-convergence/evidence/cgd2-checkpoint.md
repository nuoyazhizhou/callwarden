# CG-D2 checkpoint：灰度开关交付审计

- 任务：`T-1796655786359-29a34824`
- 步骤：`S-1796655786369-2a2dc9f4`（audit，序号 3）
- Executor：`executor-adr-s3` / `executor-adr-s3-inst1` / `executor-adr-s3-20261203`
- 日期：2026-12-08
- 代码提交：`60b5bff6f548e82ca8b2c0b10a7689b0f8413477`
  （8 files changed, +539/-32；新增 `codegraph_source.rs`）

## 1. 交付清单（与卡内范围对照）

| 交付 | 文件 | 说明 |
| --- | --- | --- |
| 开关解析与决策 | `rust_ext/src/daemon/codegraph_source.rs`（新增） | `SourceSpec`/`SourceDecision`/`resolve`/`level_allows`/`resolve_graph_db_for`/`status_json` + 11 单测 |
| 模块注册 | `rust_ext/src/daemon/mod.rs` | `pub mod codegraph_source;` |
| A1 读点 | `rust_ext/src/daemon/snapshot_state.rs` | `handle_query_file` 仅在 symbol/file 级放行时读 K 层 |
| A3 读点 + 观测 | `rust_ext/src/daemon/metrics_handlers.rs` | `status`/`metrics_summary` 的 `file_count` 受 `stats` 级控制；`query.status.codegraph_source` |
| C1 读点 | `rust_ext/src/daemon/fs_handlers.rs` | 符号正文：灰度放行 → graph.db 只读优先；否则 legacy；删除无条件表探测分支 |
| C2 读点 | `rust_ext/src/daemon/daemon_client_handlers.rs` | `search` 灰度放行时覆盖 `db_path`；支持 `workspace_instance_id` |
| thin client | `server/daemon_client.py` | search 透传 `workspace_instance_id` |
| 运维观测 | `cli/main.py` | `cw status` 打印 `codegraph_source` + 非法配置告警 |

证据：`cgd2-precheck.md` / `cgd2-switch.md` / `cgd2-legacy-fallback.md` /
`cgd2_deploy.py` / `cgd2_rollback_runtime.py`。

## 2. 审计核对项

### 2.1 口径正确性

| 核对项 | 期望 | 实测 |
| --- | --- | --- |
| 默认值 | `legacy` | 单测 `default_is_legacy` + 活体 `configured=default` |
| graph 能力集合 | `symbol/file/search/stats` | 常量 + 单测逐命令断言 |
| 未接入命令 | 强制 legacy | `callers/callees/impact/evolution/tests/""` 单测断言 |
| 命令白名单 | 命中 graph / 未命中 legacy | 单测 + 活体 `commands=all` |
| workspace 白名单 | 命中 graph / 未命中或缺失 legacy | 单测三态 |
| 非法 source | legacy + `invalid_reason` | 单测 + `status_json` 断言 |
| 白名单含未接入命令 | 整体 legacy + 原因 | 单测 `unsupported_command_in_allowlist_fails_closed` |
| graph.db 缺失 | legacy（不中断） | `resolve_graph_db_for` 仅在 `is_file()` 时返回路径 |
| 只读保证 | 不打开/不写库 | 单测 `resolution_does_not_touch_graph_db`；graph.db SHA-256 全程不变 |
| 无 schema/数据变更 | 是 | 无 DDL/无迁移/无 FTS 重建；仅读取 |

### 2.2 观测面

`query.status.codegraph_source` 字段：

```json
{
  "source": "legacy|graph",
  "configured_source": "graph|null",
  "command_allowlist": ["symbol","stats"] | null,
  "workspace_allowlist": ["ws-a"] | null,
  "invalid_reason": null | "invalid_config:...",
  "graph_capable_commands": ["symbol","file","search","stats"],
  "gray_levels": [["symbol","file"],["callers","callees"],["impact","evolution","tests"],["search","stats"]],
  "graph_db_path": "C:\\Users\\wanpi\\.callwarden\\graph.db",
  "graph_db_exists": true
}
```

`cw status` 输出示例（活体）：
`codegraph_source: legacy (configured=default, commands=all, workspaces=all, graph_db=ok)`

### 2.3 测试矩阵

| 套件 | 结果 |
| --- | --- |
| `daemon::codegraph_source` | 11 passed |
| `daemon::metrics_handlers` | 13 passed |
| `daemon::fs_handlers` | 72 passed / 1 ignored |
| `daemon::daemon_client_handlers` | 26 passed |
| `daemon::snapshot_state` | 69 passed |
| `py_compile`（2 文件） | OK |
| release build | OK（7m08s） |

### 2.4 活体演练（详见 `cgd2-legacy-fallback.md` §2）

`legacy → graph → legacy` 三态：
- 三态均 `status=ok`，任务治理正常（Progress 2/4）；
- 初始与切回后 `search`/`file` 输出逐项一致；
- `graph.db`、`cas.db` 前后 SHA-256 逐字节一致 ⇒ 无需重建库。

## 3. 披露与残留风险（Reviewer 重点）

1. **默认口径变化（有意）**：默认 legacy 下 `query.status.file_count` 由此前 A3 无条件 K 层值
   `1479` 变为 legacy `2300`；graph 模式才走 K 层。符合 §5 D2「默认 legacy」。
2. **graph 模式数据级结果未在活体验证**：A3 K 层计数链要求任务/治理库含
   `workspaces.repo_id/scope_prefix`，演练环境任务权威为旧库 ⇒ fail-soft 回落，`files` 仍 2300。
   开关状态 (`source=graph`) 与决策单测已证；数据级对拍归 CG-D1。
3. **新 runtime 未常态上线**：`daemon.json.task_db_path=governance.db` 与真实任务权威
   `callwarden.db` 不一致；未显式钉任务库启动会切走任务权威，D 组卡不可见
   （G-D2-ENV-1..3，详见 `cgd2-legacy-fallback.md` §4）。已回滚到部署前 runtime。
4. **A2/B 组不纳入灰度**：无 graph 读路径；白名单写入即 fail-closed。属 CG-D1 缺口 G-D1-1/2/6。
5. **生产 graph.db 无 FTS5**：graph 模式 search 走 LIKE 回退（G-D1-4）。
6. **search 的 workspace 灰度**依赖调用方传 `workspace_instance_id`；Python thin client 已透传，
   其他直连调用方缺失时 fail-closed 到 legacy。

## 4. 提交与台账

- 代码：`60b5bff6f548e82ca8b2c0b10a7689b0f8413477`
- 台账：`cw_task_commit_ledger.json` 新增 `t1796655786359_cgd2_delivery_20261208`
- 未提交无关 untracked 文件（`deliverables/software-company/*_20261207.md` 等保持原状）

## 5. 结论

实现与验证满足卡内验收（默认 legacy、命令级 + workspace 级灰度、切回 legacy 即时生效且
不重建库、开关可观测），并如实披露 3 项环境/范围限制。建议 Reviewer 重点复核：
`codegraph_source.rs` 的 fail-closed 边界、4 个读点的接线性、以及 `fs_handlers` 只读连接改造。
