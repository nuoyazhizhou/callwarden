# CG-D3-3 precheck：legacy 写路径收敛点与拦截位置（只读）

- 任务：`T-1796781683310-d4aa2858`
- 步骤：`S-1796781683324-d57ed288`（precheck，序号 0）
- Executor：`executor-adr-s3`
- 日期：2026-12-09
- 性质：只读枚举（`Grep`/`Read` 静态核对），零生产库写入、零配置改动
- 时序披露：`legacy_write_guard.rs` 与两个接入点在同一次会话中先于建卡完成于工作树（未提交、未评审），
  自本步起按四角色流程重走；precheck 结论按「现有代码事实 + 设计判据」独立给出。

## 1. 写路径收敛点（只有两个）

| # | 收敛点 | 位置 | 调用规模 | 承载的写命令 |
| --- | --- | --- | --- | --- |
| W1 | `fs_handlers::open_codegraph_write(Option<&Path>)` | `fs_handlers.rs:448` | **8 个调用点**（L2033/2849/2945/3006/3297/3441/4258/4525） | `file.refresh` / `file.build` / `file.remove` 等 `fs.*` 写路径；内部先 `storage::initialize_or_migrate` 再 `Connection::open` |
| W2 | `SnapshotDaemonState::open_codegraph_db_write(peer, ws)` | `snapshot_state.rs:537` | **13 个调用点** | `build_context.register/set_active/delete`、`resolved_edges.replace/rebuild`、`convergence.*` |

- 结论：两处即为全部 daemon 侧 legacy 写入口，**不需要**改 21 个调用点签名，
  在收敛点插入一次守卫即可全覆盖（op 归因由 `#[track_caller]` 的 `caller` 字段提供）。

## 2. 拦截位置判据

- W1 中 `initialize_or_migrate(path, SCHEMA_VERSION)` 会**创建/迁移**旧库文件，
  因此守卫必须在其**之前**；否则 enforce 模式下仍会改动旧库（等同拦截失效）。
- W2 中 `Connection::open_with_flags(READ_WRITE)` 对缺失路径会建库；
  守卫必须在该调用之前。
- telemetry 写入失败必须静默降级，避免观测设施成为新的可用性单点。

## 3. 模式与观测设计

| 模式（`CW_LEGACY_WRITE_GUARD`） | 行为 | 用途 |
| --- | --- | --- |
| `off` | 完全旁路（不写事件） | 紧急回退 |
| `observe`（**缺省**） | 记录 `allow` 事件后放行 | 观察期取证「谁还在写旧库」 |
| `enforce` | 记录 `deny` 事件并返回 `legacy_write_blocked` | 真停写 |

- 事件字段：`ts` / `pid` / `mode` / `entry` / `decision` / `caller`（`file:line`）/ `db_path`；
  落盘 `<data_root>/telemetry/legacy_write_events.jsonl`（追加）。
- 计数：`count_events()` 以 `entry|decision` 聚合；`cfg(test)` 下 telemetry 路径自动改到系统临时目录，
  避免测试污染真实数据根。

## 4. 红线与边界

- 缺省 `observe` 不改变现有写行为（8+13 个写路径继续可用），因此本卡不构成功能开关回退风险；
- 不写任何生产库数据面；不改 `daemon.json`；不启停 daemon；
- 未覆盖：Python 侧 local 模式直连 SQLite 的写路径（`db/db_build.py` 等）——daemon 权威模式下不生效，
  若需覆盖须独立卡（登记为 G-D3-3-P）。

## 5. 相邻缺口（owner_route=planner）

| 编号 | 缺口 | 说明 |
| --- | --- | --- |
| G-D3-3-P | Python local 模式写路径未接入守卫 | daemon 权威模式外才会命中；需评估是否仍保留 local 写能力 |
| G-D3-3-API | 计数目前通过 JSONL + `count_events()` 读取，无独立 RPC | 观察期需要看板时可加 `observability.*` RPC（本卡不做） |
