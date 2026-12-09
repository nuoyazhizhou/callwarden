# CG-D3-4 precheck：回退判定点与「零回退」判据（只读）

- 任务：`T-1796782547813-1d1093b0`
- 步骤：`S-1796782547819-1d6cc02c`（precheck，序号 0）
- Executor：`executor-adr-s3`
- 日期：2026-12-09
- 性质：只读静态核对（`Grep`/`Read`），零库文件打开/写入、零配置改动、未启停 daemon

## 1. 需求回放（来源：`cgd3-precheck.md` §5）

| 编号 | 缺口 | 本卡回答 |
| --- | --- | --- |
| G-D3-4 | 「回退事件」无指标定义与采集 → 观察期「零回退」不可判定 | 定义事件字段（灰度级、命令、workspace、原因）→ 在决策终点采集 → 提供日聚合 |

观察期判据（同文档 §4）：「连续 ≥7 天零回退事件」= `aggregate_daily()` 在观察窗口内对所有
`reason` 的计数为 0，且 telemetry 文件不存在或为空。

## 2. 回退判定点枚举（daemon 侧全部决策终点）

| # | 决策终点 | 位置 | 命令/灰度级 | 回落语义 |
| --- | --- | --- | --- | --- |
| E1 | `codegraph_source::level_allows(commands, ws)` | `snapshot_state.rs` 8 处（`symbol`/`file`、`callers`、`evolution`×2、`tests`、`impact`、`top_callers` 组）+ `fs_handlers.rs:3259` | 命令集合任一命中 | 返回 false → 调用方走 legacy；返回 true 但 `graph_db_path().is_file()==false` 时调用方自行回落 |
| E2 | `codegraph_source::resolve_graph_db_for(command, ws)` | `daemon_client_handlers.rs:495`（`search`） | 单命令 | 返回 `None` → 调用方保持 legacy `db_path` |
| E3 | `codegraph_source::resolve(command, ws)` 直连 | `metrics_handlers.rs:97/135`（`stats`） | 单命令 | 未命中则 K 层计数不生效，保留旧表口径 |
| — | `status_json()` | `metrics_handlers.rs:111`（观测面） | — | 只读展示，不是决策终点，不采集 |

结论：本卡只接入 E1/E2（合同白名单仅 `codegraph_source.rs`）；E3 属相邻缺口（见 §6），
不得在本卡外扩文件。

## 3. 指标定义（事件 schema）

落盘 `<data_root>/telemetry/codegraph_rollback_events.jsonl`（JSONL 追加），一行一事件：

| 字段 | 类型 | 含义 |
| --- | --- | --- |
| `ts` | int | Unix 秒（`data_root::now_unix_secs()`） |
| `day` | string | `YYYY-MM-DD`（UTC，civil-from-days 计算，不引入 chrono） |
| `pid` | int | 进程号（区分 daemon 重启前后的窗口） |
| `event` | string | 固定 `codegraph_rollback` |
| `command` | string | 原始决策命令，如 `symbol`/`file`/`search`/`callers` |
| `workspace_instance_id` | string/null | 请求携带的 workspace 实例（缺失=fail-closed 到 legacy 时也如实记录） |
| `gray_level` | int/null | `GRAY_LEVELS` 的 1-based 序号（`symbol,file`=1、`callers,callees`=2、`impact,evolution,tests`=3、`search,stats`=4；未收录=null） |
| `reason` | string | 直接取 `SourceDecision.reason`（`source_legacy`/`invalid_config:*`/`command_not_in_allowlist:*`/`workspace_*`/`command_not_graph_capable:*`），或 `graph_db_missing` |
| `configured_source` | string | 开关原文（本卡采集门槛要求其为 `graph`） |
| `graph_db_exists` | bool | 记录时刻 `graph.db` 是否可读（stat，不打开） |

## 4. 采集门槛（防噪声）

- 仅当 `configured_source`（trim 后、case-insensitive）等于 `graph` 时采集；
  默认 `legacy` 配置期**零事件**，避免把「还没灰度」误判为「回退」。
- 记录时机：
  - 决策为 legacy（`use_graph()==false`）→ 以 `decision.reason` 记录；
  - 决策为 graph 但 `graph.db` 缺失 → 以 `graph_db_missing` 记录（调用方实际回落）。
- `level_allows` 的集合语义：全部命令都未命中才记一条（取首个未命中命令），
  避免 `["symbol","file"]` 中单命令未命中而产生的假回退。

## 5. 聚合与不变式

- `aggregate_daily(path) -> BTreeMap<day, BTreeMap<reason, usize>>`：只读解析 JSONL，
  跳过损坏行；文件不存在返回空表。
- `day` 由 `day_string(ts)` 生成（Howard Hinnant civil-from-days），已用已知时间戳校验
  （0 → `1970-01-01`，1704067200 → `2024-01-01`）。
- 不变式：
  1. 采集只读环境变量 + `stat` 元数据，**不打开、不创建、不写**任何 `.db` 文件；
  2. telemetry IO/序列化失败静默降级（与 `legacy_write_guard.rs` 同风格），不得影响请求；
  3. `cfg(test)` 下 telemetry 路径改到系统临时目录，测试不污染真实数据根；
  4. 默认 legacy 期 `resolve`/`level_allows` 语义与返回完全不变（仅多一次无副作用的门槛判断）。

## 6. 相邻缺口（owner_route=planner，本卡不扩文件）

| 编号 | 缺口 | 说明 |
| --- | --- | --- |
| G-D3-4-M | `metrics_handlers.rs` 的 `resolve("stats")` 直连判定未接入事件 | `stats` 级回退目前只体现在 `graph_db_exists/reason` 无法观测；需独立卡（白名单含 `metrics_handlers.rs`）或改走 `resolve_graph_db_for` |
| G-D3-4-API | telemetry 仅文件 + Rust 函数，无 RPC/CLI 读取入口 | 观察期看板需要时可加 `observability.*` RPC；本卡用 `aggregate_daily()` 取证 |
| G-D3-4-P | Python local 模式（非 daemon 权威）不走本采集 | 与 G-D3-3-P 同边界，daemon 权威模式下不生效 |

## 7. 本步未执行的动作

- 未运行 `cargo test`（留给 test 步）；未修改任何生产代码；未写任何库文件；
- 未触碰 EPIC `T-1796108999469-6b442af4` 与 CG-D1 其它卡；
- 未 `cw refresh --all`、未启停 daemon、未改 `daemon.json`。
