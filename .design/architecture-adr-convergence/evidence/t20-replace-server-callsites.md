# 任务 20.4：server/ 调用点替换（Rust 短路拆除）

> Task: T-1796110768178-3a8e23cc / Step: S-1796110768207-3c3e57f0
> 日期：2026-12-06
> 依据：docs/design/pyo3-callsite-inventory.md §2.3/§2.7/§4.3/§7.2/§7.3；ADR-003（Rust daemon 唯一 authority，Python 只保留薄客户端）

## 1. 变更清单

| 文件 | 变更 | 对应清单条目 |
| --- | --- | --- |
| server/daemon_protocol.py | 拆除 Rust PyO3 短路机器：`import callwarden_core` try/except、`_RUST_PROTOCOL_AVAILABLE`、rollback 缓存（`_ROLLBACK_CACHE`/`_ROLLBACK_CACHE_TTL`/`_ROLLBACK_QUERY_STATE`）、`_is_rust_protocol_rolled_back()`、`_call_daemon_rpc()`、5 个 `_rust_*` 包装（encode_payload/build_frame/parse_header/decode_payload/parse_response）；`send_message`/`recv_message`/`parse_response` 改为纯 Python 实现；保留 `ProtocolError`/`DaemonRemoteError`/`HEADER`/`DEFAULT_MAX_MESSAGE_BYTES`/`DEFAULT_MAX_FDS` | §7.2 D 组 daemon_protocol 5 处 |
| server/metrics.py | 拆除 Rust 机器：`_RUST_METRICS_AVAILABLE`、callwarden_core import try/except、`_METRICS_ROLLBACK_CACHE`/`_METRICS_ROLLBACK_CACHE_TTL`、`_is_rust_metrics_rolled_back()`、`_call_daemon_rpc()`、`_rust_metrics_available()`；`_percentile`/`_format_labels` 纯 Python 化（线性插值/标签解析语义不变）；契约引用 docs/design/phase4-3-metrics-health-audit-contract.md §3.2 | §7.2 D 组 metrics 2 处 |
| server/snapshot_manager.py | 移除 `_try_import_rust_snapshot()` 与 `_RUST_AVAILABLE` 标记及 `__init__` 死分支；`_cache`/`_rust_stores` 恒空（本地快速路径自 20.2 起已是死路径）；模块/类 docstring 更新为 20.4 语义；`rust_available` 恒 False、publish/query 返回空值 | §2.3/§2.7 exists 1 处（§4.3） |

## 2. 计划偏差登记（重要）

清单 §7.2/§7.4 称 daemon_protocol.py「生产代码无引用，20.4 删除文件」。**实测前提有误**：
`DaemonRemoteError` 被 25+ 生产文件 import（cli/main.py、cli/daemon_commands.py、server/web_gateway.py、
server/daemon_client.py、server/daemon_autostart.py、server/agent_protocol.py、server/tools_workspace.py、
server/tools_collab.py、server/daemon_health.py、server/toolchain_manager.py、server/workspace_instance_manager.py、
server/http_client.py、server/mcp_server.py 等）。

处置：
- 20.4 只拆 Rust 机器，保留文件与异常类；「生产 0 引用」结论仅对帧函数成立（send_message/recv_message/parse_response 确认 0 生产调用）。
- 帧函数保留的另一个原因：test_phase4_1_daemon_protocol_diff.py import `parse_response` 等，callwarden_core 仍可导入（cdylib 至 20.7 才删），删帧函数会让该测试 collection 失败；差分测试迁移归 20.8。
- 文件删除 + `DaemonRemoteError` 迁移延后至 20.6/20.8 评估（需先给异常类找新归属模块）。

## 3. 验证结果

- **py_compile**：server/daemon_protocol.py、server/metrics.py、server/snapshot_manager.py 全部通过（exit 0）。
- **AST 残留检查**（t204_verify.py）：三文件无 callwarden_core/PySnapshotCache/PySnapshotManager/GraphStore/_rust_/ _RUST_ 可执行标识符（仅注释与 docstring 保留历史说明）；snapshot_manager 的 Optional/Any/Dict/List 仍被存续方法签名使用，不清理。
- **测试**（t204_pytest.txt / t204_pytest2.txt，2026-12-06）：
  - PASS：
    - tests/test_phase8_metrics.py（纯 Python metrics 全绿）
    - tests/test_phase4_3_metrics_audit_backup_diff.py、tests/test_phase4_3_health_check_diff.py（契约测试全绿）
    - tests/test_phase4_1_daemon_protocol_diff.py（Rust-vs-Python 差分，纯 Python 实现行为一致）
    - tests/test_build_graph_async_client.py、tests/test_http_daemon_transport.py（DaemonRemoteError import 正常）
  - 预期失败（登记为 20.8 迁移清单，非本步回归）：
    - tests/test_phase4_snapshot_service.py 14 例、tests/test_phase4_multi_workspace.py 5 例、tests/test_phase4_compare_snapshots.py 5 例：断言 Rust 本地快照后端可用（`rust_available is True`、publish 返回 dict 等）；20.4 移除后按设计失败（日志「Rust 后端不可用，仅 local 模式」），20.8 迁移为 daemon RPC 语义或删除。
    - tests/test_srv_012.py 6 例（4 error + 2 fail）：直接测试已删除的 `metrics._call_daemon_rpc` 回滚探测机器，20.8 删除/改写。
  - 基线失败（与 20.4 无关）：tests/test_phase8_metrics_endpoint.py::test_get_metrics_mcp_tool_count_increased（MCP 工具数应 244、实测 257；server/mcp_server.py 本步骤未修改，属此前遗留的工具数漂移）。
- **环境确认**：callwarden_core 仍可导入（cdylib 存在至 20.7），故 skipif 类差分测试实际运行且通过；24 个 snapshot 测试失败源于 Rust 路径按设计移除，非环境问题。

## 4. 影响与后续

- snapshot_manager 本地快速路径失效：daemon_client 的 `_svc` 查询路径与 job_handlers 的 snapshot diff job 将走 RPC 或返回 error（本地任务随 20.6 收敛，见 §7.3）。
- server/ 残余 db/ 延迟 import（job_handlers 6 处、job_executor.py:63、_mcp_common.py:127、tools_workspace.py:253）按清单 §7.3 留给 20.6 清零。
- 20.5（cli/main.py stats 输出 Python 格式化 + cicd/artifact_e2e.py）与 19.5（cw graph 处置）按清单串行次序推进。

## 5. 证据文件

- t204_verify.py：AST 残留检查脚本（三文件 OK）
- t204_pytest.txt：第一批 8 个测试文件输出（25 失败 = 24 预期 + 1 基线）
- t204_pytest2.txt：metrics 契约 + srv_012 输出（43+ 全绿，srv_012 6 例预期失败）
