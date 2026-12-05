# ac-map.md — GAP#3-rust 验收映射

- feature: rust-gap-write-audit-read
- R 阶段: R0（精简链初版）→ R2 复核（锚定未推翻，原样维持）
- 生成时间: 2026-12-02（蓝图远）
- 依据 HEAD: 0dbcd7e6ae5c906c3e195ec71209df27ec78e0a8

## AC 列表

| # | AC | 证据采集方式 |
|---|---|---|
| AC-1 | Given fresh 库（无 write_audit_events 表的 SQLite 连接），When 调 `handle_query_write_audit_events`（任意合法 workspace_id/params），Then 返回 `Ok([])`（空数组），而非 `internal_error`；且 prepare 的其他失败（非缺表）仍保持 internal_error 语义 | rust 单测 `test_query_write_audit_events_missing_table_returns_empty`（新建内存库不建表）+ 既有 `test_query_write_audit_events_*` 4 测组全绿；输出归档 .design/rust-gap-write-audit-read/evidence/ |
| AC-2 | Given daemon **新构建 binary 并重启**（运维前置项，窗口主理人统筹），When 跑 T2 wire 全调用，Then `tests/convergence/test_t2_mcp_full_invocation.py::test_all_mcp_tools_no_defect` 通过（245 工具全调用无 defect） | pytest 单 nodeid 输出归档 evidence/t2-green.txt；附 daemon 重建时间戳与 HEAD 登记 |
| AC-3 | Given 本单全部改动，When 对账写路径，Then `fs_handlers.rs` 零改动（diff 为空），写治理表懒建/append-only 触发器/审计链写入语义零变化 | git diff --stat 对账（fs_handlers.rs 不出现）+ cargo test fs_handlers 治理表既有测试组全绿归档 |
| AC-4 | Given 全部 git diff，When 触面对账，Then 改动限于 rust_ext/src/daemon/query_compat_handlers.rs（读臂+测试）与 .design/rust-gap-write-audit-read/**，且开工/收尾双 HEAD 登记 | git diff --stat 归档 evidence/diff-scope.txt + closure-evidence.md 双 HEAD |

## 判据说明

- AC-1 的"其他失败仍 internal_error"由既有错误路径不回归隐式保障（无专门注入单测要求，open-01 判别实现由实施者实测后落最小改动）。
- AC-2 依赖 daemon 重建：若部署窗口未开，S3 允许先归档 rust 单测证据并把 T2 复跑登记为待主理人放行的运维项，AC-2 不得单方面豁免。
