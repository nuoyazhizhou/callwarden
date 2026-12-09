# CG-D3-4 test：回退事件埋点与日聚合（单测取证）

- 任务：`T-1796782547813-1d1093b0`
- 步骤：`S-1796782547820-1d6ed7b8`（implement 后的 test 证据）
- Executor：`executor-adr-s3`
- 日期：2026-12-09
- 工作目录：`rust_ext`

## 1. 执行命令与结果

```powershell
cd rust_ext
cargo test --lib codegraph_source
```

```
running 18 tests
test daemon::codegraph_source::tests::day_string_matches_known_dates ... ok
test daemon::codegraph_source::tests::default_is_legacy ... ok
test daemon::codegraph_source::tests::graph_db_path_prefers_env_override ... ok
test daemon::codegraph_source::tests::graph_without_allowlists_enables_known_commands ... ok
test daemon::codegraph_source::tests::gray_level_for_maps_gray_levels_order ... ok
test daemon::codegraph_source::tests::unsupported_command_stays_legacy ... ok
test daemon::codegraph_source::tests::command_allowlist_hit_and_miss ... ok
test daemon::codegraph_source::tests::workspace_allowlist_hit_miss_and_missing ... ok
test daemon::codegraph_source::tests::case_insensitive_source_and_commands ... ok
test daemon::codegraph_source::tests::unsupported_command_in_allowlist_fails_closed ... ok
test daemon::codegraph_source::tests::invalid_source_value_fails_closed_to_legacy ... ok
test daemon::codegraph_source::tests::status_json_surfaces_switch_state ... ok
test daemon::codegraph_source::tests::resolution_does_not_touch_graph_db ... ok
test daemon::codegraph_source::tests::graph_decision_with_existing_db_records_nothing ... ok
test daemon::codegraph_source::tests::default_legacy_config_records_no_rollback_event ... ok
test daemon::codegraph_source::tests::graph_decision_with_missing_db_is_recorded_as_rollback ... ok
test daemon::codegraph_source::tests::rollback_event_carries_gray_level_command_workspace_and_reason ... ok
test daemon::codegraph_source::tests::aggregate_daily_groups_by_day_and_reason ... ok

test result: ok. 18 passed; 0 failed; 0 ignored; 0 measured; 2771 filtered out; finished in 0.04s
```

结论：**18 passed / 0 failed**（原有 12 条 + 新增 6 条全绿）。

## 2. 用例 → 验收门禁映射

| 用例 | 门禁 | 断言要点 |
| --- | --- | --- |
| `default_legacy_config_records_no_rollback_event` | D2 采集门槛 | `configured_source=None` 时零事件文件（默认 legacy 期无噪声） |
| `rollback_event_carries_gray_level_command_workspace_and_reason` | D1 指标口径 | 事件含 `command=search` / `workspace_instance_id=ws-9` / `gray_level=4` / `reason=command_not_in_allowlist:search` / `configured_source=graph` / `graph_db_exists=true` / `day=day_string(ts)` |
| `graph_decision_with_missing_db_is_recorded_as_rollback` | D1+D2 | 决策 graph 但库缺失 → `reason=graph_db_missing`、`graph_db_exists=false`、`gray_level=1` |
| `graph_decision_with_existing_db_records_nothing` | D2 | graph 命中且库存在不是回退，不产事件 |
| `aggregate_daily_groups_by_day_and_reason` | D3 日聚合 | 跨日分组正确（2026-12-08=2、2026-12-09=1）；缺 `day` 时按 `ts` 反推；损坏行跳过；文件不存在返回空表 |
| `day_string_matches_known_dates` | D3 | `0→1970-01-01`、`1704067200→2024-01-01`、跨日边界 `86399/86400` |
| `gray_level_for_maps_gray_levels_order` | D1 | `symbol/file=1`、`callers=2`、`evolution=3`、`stats=4`、未收录=null |
| `resolution_does_not_touch_graph_db`（沿用） | D4 无副作用 | 解析与 `status_json` 不创建 `graph.db` |

## 3. 副作用核对

- 新增用例全部通过 `note_decision_with(..., &telemetry)` 注入临时目录（`tempfile::tempdir()`），
  不写真实 `<data_root>/telemetry/`；
- 测试过程未打开/创建任何 `.db`；`graph_db_path()` 仅被 `graph_db_exists_now()` 以 `stat` 语义调用，
  且测试路径不依赖环境变量；
- 未执行 `cw refresh --all`；未启停 daemon；未改 `daemon.json`。

## 4. 相邻缺口（沿用 precheck §6）

- `G-D3-4-M`：`metrics_handlers.rs` 的 `resolve("stats")` 直连判定仍未接入事件（本卡白名单外）；
- `G-D3-4-API`：无 RPC/CLI 读取入口，观察期以 `aggregate_daily()` / 直接读 JSONL 取证。
