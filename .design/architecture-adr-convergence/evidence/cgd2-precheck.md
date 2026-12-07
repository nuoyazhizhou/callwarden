# CG-D2 precheck：`CW_CODEGRAPH_SOURCE` 灰度开关

- 任务：`T-1796655786359-29a34824`「[ADR-S3] CG-D2：`CW_CODEGRAPH_SOURCE` 灰度开关（命令级 + workspace 级）」
- 步骤：`S-1796655786366-29b5f7cb`（precheck，序号 0）
- Executor：`executor-adr-s3` / `executor-adr-s3-inst1` / `executor-adr-s3-20261203`
- 日期：2026-12-07
- 依据：`codegraph-cutover-plan.md` §5 D 组、§8.4（禁止 D1 全绿前执行 #6）、§9 决策 5（灰度顺序）

## 1. 前置：graph / legacy 两条读路径均可用

| 读路径 | 证据 | 判定 |
| --- | --- | --- |
| legacy | `callwarden.db` 1,712,381,952 B；workspace_id=1 非 archived 文件 2,300、符号 38,848；`cw search`/`cw symbol` 运行正常 | 可用 |
| graph（A1 `query.file`） | `snapshot_state.rs:2970` → `query_file_symbols_via_graph`，graph.db 1 snapshot / 1,479 可见路径 / 25,166 符号 | 可用（子集） |
| graph（A3 stats） | `metrics_handlers.rs:73-159` K 层 `file_count` 当前运行态为 1,479 | 可用（子集） |
| graph（C1 正文/符号正文） | `fs_handlers.rs:3251` + `fs_body_read.rs`；CAS 2403 文件 / 25218 符号正文 | 可用 |
| graph（C2 检索） | `services/search.rs` `query_graph_search`；生产 graph.db **无 FTS5**，实际走 `LIKE` 回退 | 可用（降级） |
| graph（A2 raw_calls） | 仅 `view_api.rs` 函数 + 单测，无 RPC | 不可对拍（不纳入灰度） |
| graph（B 组 callers/impact/evolution/tests） | 无 graph 读路径 | **不得纳入灰度** |

结论：两条读路径均可用；graph 侧为子集 + 检索降级。本卡只做**开关与灰度**，不修数据覆盖（属 CG-D1）。

## 2. 现状：缺少灰度机制

- 已有 `codegraph_db_path_template`（阶段 3）是**整库路径切换**，不是命令级/workspace 级灰度；
- A1/A3/C1/C2 当前用「表存在即切」的自动探测，无法按命令或 workspace 控制，也无法统一观测；
- 结论：需要新增 `CW_CODEGRAPH_SOURCE` 单开关，默认 `legacy`，支持命令白名单 + workspace 灰度，
  并在 `query.status` 暴露状态。

## 3. 设计（本卡冻结口径）

### 3.1 环境变量

| 变量 | 取值 | 默认 | 语义 |
| --- | --- | --- | --- |
| `CW_CODEGRAPH_SOURCE` | `legacy` \| `graph` | `legacy` | 总开关 |
| `CW_CODEGRAPH_SOURCE_COMMANDS` | 逗号分隔命令名 | 空 = 全部已接入命令 | 命令级白名单 |
| `CW_CODEGRAPH_SOURCE_WORKSPACES` | 逗号分隔 `workspace_instance_id`（大小写敏感） | 空 = 全部 workspace | workspace 级灰度 |
| `CW_CODEGRAPH_GRAPH_DB` | 路径 | `<codegraph 单库目录>/graph.db` | 图库位置覆盖 |

### 3.2 已接入命令（唯一允许进入 graph 的集合）

`GRAPH_CAPABLE_COMMANDS = ["symbol", "file", "search", "stats"]`
（对应 A1 + C1 / C2 / A3；`symbol` 与 `file` 同属 §9 第 1 灰度级，任一命中即放行）

### 3.3 fail-closed 规则（不静默切错）

1. `CW_CODEGRAPH_SOURCE` 非法 → `legacy` + `invalid_reason`；
2. 白名单含未接入命令（如 `callers`）→ 整体 `legacy` + `invalid_reason`；
3. 命令不在 `GRAPH_CAPABLE_COMMANDS` → `legacy`（reason `command_not_graph_capable:<cmd>`）；
4. 配置 workspace 白名单但请求缺 `workspace_instance_id` → `legacy`（`workspace_required_by_allowlist`）；
5. `graph.db` 不存在 → `legacy`（调用方继续旧路径，服务不中断）。

### 3.4 不变式

- 解析只读环境变量与文件系统元数据，**不打开、不建、不写任何库文件**（切回 legacy 不重建库）；
- graph 读一律只读连接（`SQLITE_OPEN_READ_ONLY`），不触发 `initialize_or_migrate`；
- 开关只决定读路径，不改变任何表结构或数据。

### 3.5 观测面

- `query.status` 新增 `codegraph_source`：`source` / `configured_source` / 两个白名单 /
  `invalid_reason` / `graph_capable_commands` / `gray_levels` / `graph_db_path` / `graph_db_exists`；
- `cw status` 打印一行 `codegraph_source: ...`，非法配置额外打印 `codegraph_source_invalid: ...`。

### 3.6 明确非目标（交 CG-D1 / 后续卡）

- 不修数据覆盖（1,479 / 2,300）；
- 不建生产 graph.db 的 FTS5 索引（写操作）；
- 不给 A2 补 RPC；不为 B 组实现 graph 读路径；
- 不改变阶段 3 `codegraph_db_path_template` 语义，不执行 #6 移库。

## 4. 验收口径

1. 默认（无环境变量）：所有命令走 legacy，`query.status.codegraph_source.source=legacy`；
2. `CW_CODEGRAPH_SOURCE=graph`：仅 `symbol/file/search/stats` 走 graph，其余命令保持 legacy；
3. 命令白名单 / workspace 白名单命中与未命中行为可复现；缺 ws 时 fail-closed；
4. 非法配置 fail-closed 且 `invalid_reason` 可见；
5. 切回 `legacy` 后结果与切换前一致，且**两个库文件不被修改**（hash/mtime 不变）。
