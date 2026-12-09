# CG-D3-3 test：停写守卫单测与回归

- 任务：`T-1796781683310-d4aa2858`
- 步骤：`S-1796781683324-d58277bc`（test，序号 4）
- Executor：`executor-adr-s3`
- 时间：2026-12-09
- 命令目录：`c:\git_work\callwarden\rust_ext`

## 1. 结果

| 命令 | 结果 | 覆盖 |
| --- | --- | --- |
| `cargo test --lib legacy_write_guard` | **4 passed / 0 failed** | D1 三模式语义与计数 |
| `cargo test --lib snapshot_state` | **71 passed / 0 failed** | 接入守卫后冷加载/写收敛点不回归（守卫缺省 observe 放行） |

## 2. 用例

| 用例 | 断言 |
| --- | --- |
| `parse_mode_defaults_to_observe` | 空值/未知值 → observe；`OFF` → Off；`enforce`/` deny ` → Enforce |
| `off_mode_does_not_record_and_allows` | off 模式允许且**不产生** telemetry 文件 |
| `observe_mode_allows_and_counts` | 允许 + `t.observe\|allow` 计数 = 1 |
| `enforce_mode_blocks_with_stable_code` | 返回 `legacy_write_blocked` + `t.enforce\|deny` 计数 = 1 |

## 3. 测试隔离

- 单测通过 `guard_with_telemetry(..., &telemetry)` 注入临时路径，不写真实 `<data_root>/telemetry`；
- 生产路径 `telemetry_path()` 在 `cfg(test)` 下自动改到系统临时目录，避免其它用例（如 snapshot_state）
  触发 observe 事件时污染真实数据根。

## 4. 未运行项

- 未对真实 daemon 进程切换 `CW_LEGACY_WRITE_GUARD=enforce` 做端到端演练：本卡红线为不启停 daemon；
  enforce 端到端演练属 D3-4 之后的观察期收口步骤（届时需重启 daemon 生效）。
- 未覆盖 Python local 模式直连写路径（G-D3-3-P，仅 daemon 权威模式外命中）。
