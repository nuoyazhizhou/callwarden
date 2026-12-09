# CG-D3-4 audit：回退事件埋点收口（指标定义 + 日聚合）

- 任务：`T-1796782547813-1d1093b0`
- 步骤：`S-1796782547820-1d6f8b68`（audit，序号 3）
- Executor：`executor-adr-s3`
- 日期：2026-12-09
- 结论：G-D3-4（`cgd3-precheck.md` §5「回退事件无指标定义与采集」）在本卡闭合；
  E3（`metrics_handlers.rs` 的 `resolve("stats")` 直连）登记为相邻缺口，未扩白名单。

## 1. 硬门禁

| 门禁 | 结论 | 证据 |
| --- | --- | --- |
| D1 指标口径（灰度级/命令/workspace/原因） | PASS | 事件字段 `gray_level`/`command`/`workspace_instance_id`/`reason`/`configured_source`/`graph_db_exists`（`cgd34-test.md` §2 对应断言） |
| D2 采集门槛（默认 legacy 零噪声） | PASS | `observes_rollbacks()` 要求 `configured_source=graph`；`default_legacy_config_records_no_rollback_event` |
| D3 日聚合 | PASS | `aggregate_daily() -> day→reason→次数`（跨日/损坏行/缺 `day` 按 `ts` 反推）；`day_string` 已知日期校验 |
| D4 无副作用 | PASS | 采集仅在决策终点记录 JSONL；不打开/创建 db；IO/序列化失败静默降级；`cfg(test)` 改临时目录 |
| D5 测试 | PASS | `cargo test --lib codegraph_source` = 18 passed / 0 failed |

## 2. 采集语义（观察期使用）

- 判定「回退」的三种形态（均落在 `reason` 字段）：
  1. 灰度未放量：`command_not_in_allowlist:*`、`workspace_not_in_allowlist:*`、`workspace_required_by_allowlist`；
  2. 配置非法：`invalid_config:*`（含未知开关值、白名单含未接入命令）；
  3. 库缺失：`graph_db_missing`（决策为 graph 但 `graph.db` 不存在，调用方实际回落）。
- `source_legacy` 只会出现在「配置了 graph 但 `SourceSpec` 被降级」的组合场景（如非法命令白名单），
  由 `invalid_config` 优先命中，便于运维定位。
- `level_allows` 的集合语义：**全部**命令未命中才记一条（取首个未命中命令），
  避免 `["symbol","file"]` 这类同级多命令出现假回退；graph 命中但库缺失时记 `graph_db_missing`。
- `search` 走 `resolve_graph_db_for`：决策回落 → 记 `decision.reason`；决策 graph 但库缺失 → `graph_db_missing`。

## 3. 「零回退」判定口径（观察期）

- 事件文件：`<data_root>/telemetry/codegraph_rollback_events.jsonl`（追加，单行一事件）；
- 判定顺序：
  1. 文件不存在或为空 → 观察窗口内零回退；
  2. 文件存在 → `aggregate_daily(path)` 对窗口内所有 `(day, reason)` 计数必须为 0；
- `day` 为 **UTC** 日期（`YYYY-MM-DD`），窗口起止需按 UTC 对齐后比对；
- 观察窗口起点仍按 `cgd3-precheck.md` §4：D1 全绿 + D2 按决策 5 放量 + 停写部署完成，起算 ≥7 天。

## 4. 运维口径

```powershell
# 采集前提：daemon 进程环境显式开启（缺省 legacy 期不采集）
$env:CW_CODEGRAPH_SOURCE = "graph"
# 事件文件（Windows 默认数据根）
#   %USERPROFILE%\.callwarden\daemon\telemetry\codegraph_rollback_events.jsonl
```

- 开关按请求实时读取（`SourceSpec::from_env`），改开关不需要迁库；但 `daemon` 进程环境变量需重启生效；
- 采集失败不影响请求（静默降级），观察期以文件内容为准，不以日志推断。

## 5. 相邻缺口（owner_route=planner）

| 编号 | 缺口 | 说明 |
| --- | --- | --- |
| G-D3-4-M | `metrics_handlers.rs:97/135` 的 `resolve("stats")` 直连判定未接入事件 | `stats` 级回退暂不可观测；需独立卡（白名单含 `metrics_handlers.rs`）或改走 `resolve_graph_db_for` |
| G-D3-4-API | 无 RPC/CLI 读取入口 | 观察期看板需要时可加 `observability.*`；当前用 `aggregate_daily()` 或直接读 JSONL |
| G-D3-4-P | Python local 模式不走本采集 | 与 G-D3-3-P 同边界，daemon 权威模式下不生效 |
| G-D3-4-ROOT | 数据根不可用时 telemetry 路径为相对路径（继承 `legacy_write_guard.rs` 既有行为） | Windows 主目录缺失为极端场景；如需收敛，应统一在 `data_root` 层返回空并让采集 no-op |

## 6. 红线核对

- 零生产库写入：未打开/创建 `callwarden.db`/`graph.db`，未写治理库数据面；
- 未改 `daemon.json`、未启停 daemon、未执行 `cw refresh --all`；
- 未触碰 EPIC `T-1796108999469-6b442af4` 与 CG-D1 其它卡；
- 未吸收 3 个无关 untracked（`deliverables/software-company/*.md`）；
- 生产代码改动仅 `rust_ext/src/daemon/codegraph_source.rs`（与合同 `allowed_edit_scope` 一致）。
