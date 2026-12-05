# T-1795584884815-7777ebbc 独立评审（mcpreceipt-reviewer-r1，blind_first_pass）

评审人：mcpreceipt-reviewer-r1（sess-mcpreceipt-r1-20260603a，hunyuan-hy，role=reviewer）
Lease：L-1d8d6dced25683c4，fencing_counter=1
代码版本：dcc461b（step#0）→ dfcd815（step#1）→ bba4939（step#2），HEAD=bba4939
合同：TC-T-1795584884815-7777ebbc r1 sha256:2c20e972883d14242b0347369d0fb99ff97e96f54dd55d4710c84516969562c3

## 结论：PASS（0 🔴 / 1 🟡 / 3 💭）

## AC 核验

| AC | 核验结果 |
| --- | --- |
| ① 新读面 handler：workspace_id（registry 权威列）+ start/end（recorded_at）+ limit，倒序，build_receipt 12 字段展开 | ✅ query_compat_handlers.rs:2151 handle_query_write_audit_events(conn, workspace_id, params)；workspace_id 取快照连接解析的权威 id（snapshot_state.rs:4022 传入，不信任 params）；start>=、end< 半开区间（tests time_bounds 断言）；ORDER BY recorded_at DESC, event_id DESC；kind=build_receipt 行展开 12 字段（kind/build_seq/root/scanned/inserted/unchanged/deleted/elapsed_ms/ok/error/message/completed_at） |
| ② op_class ReadOnly；limit<=0 对齐 handle_audit_verify_chain | ✅ route_matrix.rs:251 OpClass::ReadOnly；http_server.rs:4519 "read_only"；limit<0 → invalid_params（query_compat_handlers.rs:2159-2163），limit==0 → 空数组，与 handle_audit_verify_chain（同文件 :2119）语义一致，单测 limit_semantics 断言 |
| ③ RPC 路由接线 + MCP 工具面注册；不新增 schema/不触碰写入路径 | ✅ 四处接线齐备：snapshot_state.rs:4003/:4021 match 臂、dispatch.rs:2791 CONVERGENCE_RPC_METHODS、http_server.rs:4515 /v1/rpc capability registry（read_only/workspace，与邻近只读工具同模式）、route_matrix.rs:251 ToolRoute(ReadOnly)。git diff dcc461b~1..bba4939 仅 5 文件 +321/-4，fs_handlers.rs（write_audit_events schema/触发器/挂链/SAVEPOINT 所在）零改动 |
| ④ cargo check 0 error | ✅ 实测 Finished dev profile，0 error（2 个既有 warning，与本次改动无关） |
| ⑤ 既有只读面回归全绿 | ✅ cargo test --lib audit：21 passed / 0 failed（含 audit_log_handlers、cli::readonly、cli::security 等只读面） |
| ⑥ cargo test daemon:: --lib 全绿 | ✅ 实测 1829 passed / 0 failed / 1 ignored；定向 write_audit_query_tests 5/5 passed |

## 越界合理性评估（🟡）

合同卡步骤 File=audit_log_handlers.rs，executor 实现落在 query_compat_handlers.rs。核验结果：executor 判断成立——
- audit_log_handlers.rs 是 audit.db 兼容面（:24 `CREATE TABLE audit_log`，handler 集 get_conn/init_db/append/query/count/clear/get_stats，对应 AuditLogger），不含 write_audit_events；
- write_audit_events 表由 fs_handlers.rs:3615（治理主库 ensure_write_governance_tables）创建，属治理主库面；
- 既有同签名只读治理面路由 handle_audit_verify_chain(conn, _workspace_id, params) 位于 query_compat_handlers.rs:2119，新 handler 与之同签名同文件是最小越界。
结论：越界合理（非阻塞记录），归属错误的是合同卡步骤标注而非实现。

## Findings

- 🟡 OB-1 越界落位（非阻塞）：实现与测试落 query_compat_handlers.rs，合同步骤标注 audit_log_handlers.rs。证据：audit_log_handlers.rs 仅含 audit_log 表（:24），无 write_audit_events；handle_audit_verify_chain(query_compat_handlers.rs:2119) 签名 (conn, _workspace_id, params) 与新 handler 一致。结论：executor 判断成立，越界合理，建议 adjudicator 在裁决时修正合同步骤 File 标注。
- 💭 N-1 build_receipt detail 合并存在潜在键覆盖：query_compat_handlers.rs:2226-2231 将 detail 对象全量 merge 到行顶层，若回执字段未来新增与行列同名键（如 path）会静默覆盖行值。当前 append_build_receipt（fs_handlers.rs:3837+）字段集固定无冲突，建议后续加键冲突防护或注释。
- 💭 N-2 detail_json 解析失败静默降级：query_compat_handlers.rs:2207-2210 解析失败时 unwrap_or 空对象，损坏行返回时无任何信号。只读面可接受，建议后续至少记录一条日志。
- 💭 N-3 测试 fixture 触发器覆盖不全：write_audit_query_tests 的 receipt_db() 只建 trg_write_audit_events_no_delete，未复刻 fs_handlers.rs:3693 的 trg_write_audit_events_no_update。对本只读 handler 无功能影响。

## 覆盖矩阵

| 改动点 | 调用方 | 覆盖 | 缺口 |
| --- | --- | --- | --- |
| handle_query_write_audit_events（query_compat_handlers.rs:2151） | snapshot_state.rs:4021 tools_task match 臂 | write_audit_query_tests 5 例（receipt 展开/时间半开/workspace 过滤/limit 语义/只读幂等+触发器旁证） | 无 dispatch→http 端到端 RPC 调用测试（单测直调 handler） |
| dispatch.rs:2791 CONVERGENCE_RPC_METHODS | dispatch 路由收敛集 | route_matrix test_coverage_is_245 | — |
| http_server.rs:4515 capability registry /v1/rpc read_only | /v1/rpc 只读网关 | 编译验证 + 邻近模式一致 | 无运行时 fixture 调用 |
| route_matrix.rs:251 ToolRoute(ReadOnly, tools_task, migrated) | ToolRegistry / meta_tools | test_coverage_is_245 + test_meta_tools_length(245) | — |
| 写路径（fs_handlers.rs schema/触发器/挂链/SAVEPOINT） | 写入方 append_build_receipt 等 | git diff dcc461b~1..bba4939 全范围确认零改动 | — |

## 未覆盖路径

1. start/end 传非数值类型（如字符串）→ as_f64 返回 None → 该边界被静默忽略（不过滤），测试未覆盖此宽容行为；
2. RPC 层端到端（dispatch 收敛集 → http_server /v1/rpc）未做运行时调用验证，仅编译与注册矩阵验证；
3. recorded_at 相同时 event_id DESC 平局次序未单测（SQL 层面保证，风险极低）。

## cargo 实测记录

- cargo check --manifest-path rust_ext/Cargo.toml：Finished dev profile，error=0
- cargo test --lib daemon::：1829 passed / 0 failed / 1 ignored（102.74s，无 flaky，一次通过）
- cargo test --lib daemon::query_compat_handlers::write_audit_query_tests：5 passed / 0 failed
- cargo test --lib audit（只读面回归）：21 passed / 0 failed
