# 代码图谱读路径切库 A 组剩余卡实施计划（CG-A1 / CG-A2 / CG-A3）

- 依据：`.design/architecture-adr-convergence/codegraph-cutover-plan.md` §5 A 组任务树、§9 决策 1-5（已定稿）
- 父任务：`T-1796108999469-6b442af4`（EPIC architecture-adr-convergence）
- 前置：CG-A0（`T-1796380203323-fc9ffb78`）已 closed，`graph_store/view_api.rs` 的 `view_files` 已就绪
- 关联整改：任务 18 fix_defect step `S-f3457bde1e4b51eeaf140e98`（finding F-cp-6，owner_route=planner）

## CG-A1 query.file 符号查询走 K 层（双读对拍差异 0）

REQ-ADR-15.6 | spec=architecture-adr-convergence | task=CG-A1
【来源】codegraph-cutover-plan.md §5 CG-A1：daemon `query.file`（symbols_in_file）从旧库 file_symbols 切到 K 层 blob_symbols 解析产物，替代 file_symbol_versions 读。
【范围】`rust_ext/src/daemon/graph_store/view_api.rs` 增加 file_symbols 读取（view_files → parse_id → blob_symbols 行 → 旧 RPC 返回结构）；`rust_ext/src/daemon/snapshot_state.rs` `handle_query_file` 增加切面（K 层可用走 view_api，否则回落旧 `query_local_file_symbols`）；返回 JSON 结构与旧路径字节级兼容。
【allowed paths】rust_ext/src/daemon/graph_store/view_api.rs, rust_ext/src/daemon/snapshot_state.rs
【验收】cargo test -p callwarden-core --lib 全绿；双读对拍：query.file 旧库结果 vs K 层结果符号集合一致（差异 0）；cw status=ok。
【回滚】切面开关（K 层可用性判断），回退即恢复旧读路径。

- implement @ rust_ext/src/daemon/graph_store/view_api.rs
- implement @ rust_ext/src/daemon/snapshot_state.rs
- test @ rust_ext/src/daemon/graph_store/view_api.rs

## CG-A2 raw_calls 读路径走 K 层 blob_raw_calls（保留原 RPC）

REQ-ADR-15.6 | spec=architecture-adr-convergence | task=CG-A2
【来源】codegraph-cutover-plan.md §5 CG-A2：raw_calls 读改从 K 层 blob_raw_calls 取数，RPC 名称保持不动。
【范围】先定位 raw_calls 读的真实 handler（规划稿写 daemon/query_compat_handlers.rs，实测该文件无 raw_calls handler；daemon dispatch 亦未检索到 query.raw_calls 路由——若 RPC 不存在，本卡范围改为「K 层 raw_calls 读路径补建」并在 report 中披露规划偏差，必要时交 Planner 修正任务树）。切面原则：K 层可用走 blob_raw_calls，否则回落旧表。
【allowed paths】rust_ext/src/daemon/query_compat_handlers.rs, rust_ext/src/daemon/cas.rs
【验收】cargo test -p callwarden-core --lib 全绿；raw_calls 双读对拍差异 0（或补建路径的单测全绿）；cw status=ok。
【回滚】切面开关，回退即恢复旧读路径。

- implement @ rust_ext/src/daemon/query_compat_handlers.rs
- test @ rust_ext/src/daemon/query_compat_handlers.rs

## CG-A3 stats 基础计数走 K 层

REQ-ADR-15.6 | spec=architecture-adr-convergence | task=CG-A3
【来源】codegraph-cutover-plan.md §5 CG-A3：metrics_handlers.rs stats/files/recent_files 基础计数从旧表切到 K 层文件路径集合。
【范围】`rust_ext/src/daemon/metrics_handlers.rs`（handle_status / handle_metrics_summary）基础计数增加切面：K 层可用走 view_files 计数，否则回落旧表。
【allowed paths】rust_ext/src/daemon/metrics_handlers.rs
【验收】cargo test -p callwarden-core --lib 全绿；stats 计数双读对拍一致；cw status=ok。
【回滚】切面开关，回退即恢复旧读路径。

- implement @ rust_ext/src/daemon/metrics_handlers.rs
- test @ rust_ext/src/daemon/metrics_handlers.rs
