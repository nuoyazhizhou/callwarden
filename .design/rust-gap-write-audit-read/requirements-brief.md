# requirements-brief.md — GAP#3-rust：fresh 库读面 query_write_audit_events internal_error

- feature: rust-gap-write-audit-read
- R 阶段: R0（精简链：存量仓功能迭代，单缺陷生产修复）
- 生成时间: 2026-12-02（蓝图远）
- 依据 HEAD: 0dbcd7e6ae5c906c3e195ec71209df27ec78e0a8
- 派工: team-lead 依主理人裁决派工；缺陷登记于 726d977，归属第三方 T-1795584884815-7777ebbc 域

## 需求一句话

fresh/全新库直接调 MCP 读面 `query_write_audit_events` 返回 `internal_error`（"no such table: write_audit_events"）而非空集——写治理表 `write_audit_events` 仅在 write grant/commit 懒建，读 handler 裸 prepare 未处理表缺失。

## 澄清记录

精简链，主理人派工已给全量上下文，无需额外澄清（0 轮）。方案取舍 a/b 由 planner 实测后裁决（见 contracts.md 方案对比）。

## 符号锚定结论（详见 symbol-anchor.md）

- 读臂 `handle_query_write_audit_events`（query_compat_handlers.rs:2151，prepare 在 :2191-2193）：extend
- 写侧懒建 `ensure_write_governance_tables`（fs_handlers.rs:3581，调用点 :4208/:4475）：本单**零改动**
- T2 红锚点：`tests/convergence/test_t2_mcp_full_invocation.py::test_all_mcp_tools_no_defect`（wire 245 工具全调用，唯一红）

## 验收设计（详见 ac-map.md）

4 条 AC：fresh 库返空集 / T2 全绿（daemon 新构建）/ 写路径语义零变化 / diff 触面对账。

## 未决项

见 contracts.md 未决项三态表。无 R0 级阻塞项。
