# symbol-anchor.md — GAP#3-rust 符号锚定（R2）

- feature: rust-gap-write-audit-read
- R 阶段: R2
- 生成时间: 2026-12-02（蓝图远）
- 依据 HEAD: 0dbcd7e6ae5c906c3e195ec71209df27ec78e0a8
- 锚定方式: Grep 全仓符号回查 + 源码直读（本仓无 cw 代码图 MCP 可用，以源码实测代替，核验范围：rust_ext/src/daemon 全量 write_audit_events 引用面 + route/dispatch 注册面）

## 逐元素判定

| 设计元素 | 判定 | 源码依据 |
|---|---|---|
| 读 handler `handle_query_write_audit_events` | **extend** | rust_ext/src/daemon/query_compat_handlers.rs:2151 定义；prepare 失败当前无条件 `internal_error`（:2191-2193）；既有单测组 :9939-10110 均自建表（:9945 CREATE TABLE），未覆盖缺表场景——负向单测为 **new** |
| 写侧懒建 `ensure_write_governance_tables` | **reuse（零改动）** | rust_ext/src/daemon/fs_handlers.rs:3581 定义（CREATE TABLE IF NOT EXISTS write_audit_events :3615），调用点仅 :4208/:4475（write grant/commit 路径）+ 测试内 :5623/:5976 |
| MCP/HTTP 路由注册 | **reuse（零改动）** | dispatch.rs:2791、http_server.rs:4517-4518、route_matrix.rs:278（ReadOnly, T-1795584884815-7777ebbc migrated）、snapshot_state.rs:4003/4021-4022 分发入口 |
| 负向单测（fresh 库缺表→空集） | **new** | query_compat_handlers.rs tests 模块新增（对齐 :9939 既有最小 schema 测试夹具风格，但**不建表**） |
| daemon 二进制重建+重启 | **reuse（运维流程）** | 收口验证前置项；stale runtime 会产生 method_not_found 伪影（主理人派工注记），部署窗口由主理人统筹 |

## 影响面核验

- `write_audit_events` 全部写引用均在 fs_handlers.rs（append-only 触发器 :3640/:3693、INSERT :3922、UPDATE audit_record_id :3975）——本单禁改。
- `baseline_backup.rs:122` 将 write_audit_events 列入备份表清单——**旁路恢复库同样可能缺表**，支撑方案 a（读侧 fail-soft 对一切缺表来源鲁棒），见 contracts.md 方案对比。
- 锚定结论未推翻 R0 验收设计，ac-map 无需回改。

## open

- open-01: rusqlite 缺表错误的精确判别 API（`Error::SqliteFailure` 错误码 vs 错误消息串匹配 "no such table: write_audit_events"）由实施者按 rusqlite 版本实测定，契约只约束行为（精确匹配该表名，不宽匹配）——阻塞 S1，验证方式：cargo test 新单测 + 既有 internal_error 路径单测不回归。
