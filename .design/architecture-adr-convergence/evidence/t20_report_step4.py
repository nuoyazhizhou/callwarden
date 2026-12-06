# -*- coding: utf-8 -*-
"""任务 20.4 step report（T-1796110768178-3a8e23cc / S-1796110768207-3c3e57f0）。"""
import json
import os
import sys
import uuid

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.dirname(
    os.path.dirname(os.path.dirname(os.path.abspath(__file__)))))))

from callwarden.server.daemon_client import get_daemon_client  # noqa: E402

TASK_ID = "T-1796110768178-3a8e23cc"
STEP_ID = "S-1796110768207-3c3e57f0"
LEASE_TOKEN = "6ac8ab9c5076c4f1256bbd28f5380049b5f5d2376f1f5ab315128945fb6c1cca"
FENCING = 1

IDENTITY = {
    "agent_id": "trae-executor",
    "agent_instance_id": "inst-1793414579172-exec",
    "session_id": "sess-1793414579172",
    "model_id": "DeepSeek-V4.1-Flash",
    "role": "executor",
}

SUMMARY = (
    "20.4 完成：server 层 3 文件 callwarden_core Rust 短路全部拆除，"
    "实际导入/调用归零（残余仅注释/docstring 历史说明）。"
    "server/daemon_protocol.py 删除 import callwarden_core try/except、_RUST_PROTOCOL_AVAILABLE、"
    "rollback 缓存（_ROLLBACK_CACHE/_ROLLBACK_CACHE_TTL/_ROLLBACK_QUERY_STATE）、"
    "_is_rust_protocol_rolled_back、_call_daemon_rpc 与 5 个 _rust_* 包装；"
    "send_message/recv_message/parse_response 改纯 Python 实现；保留 DaemonRemoteError/ProtocolError"
    "（25+ 生产文件 import，文件不删——清单 §7.2/§7.4「生产 0 引用」前提有误，偏差已在证据文档登记，"
    "文件删除与异常类迁移延后至 20.6/20.8 评估）。"
    "server/metrics.py 删除 _RUST_METRICS_AVAILABLE、rollback 缓存、_is_rust_metrics_rolled_back、"
    "_call_daemon_rpc、_rust_metrics_available；_percentile/_format_labels 纯 Python 化（语义不变）。"
    "server/snapshot_manager.py 删除 _try_import_rust_snapshot 与 _RUST_AVAILABLE 及 __init__ 死分支；"
    "_cache/_rust_stores 恒空，rust_available 恒 False，本地快速路径随 20.6 收敛。"
    "验证：三文件 py_compile OK；AST 残留检查无 callwarden_core/_rust 可执行标识符；"
    "test_phase8_metrics / test_phase4_3_metrics_audit_backup_diff / test_phase4_3_health_check_diff / "
    "test_phase4_1_daemon_protocol_diff（Rust-vs-Python 差分，纯 Python 行为一致）/ "
    "test_build_graph_async_client / test_http_daemon_transport 全绿；"
    "预期失败 30 例登记 20.8 迁移清单（snapshot_service 14 + multi_workspace 5 + compare_snapshots 5 + srv_012 6，"
    "均断言已移除的 Rust 本地路径）；基线失败 1 例（mcp_tool_count 244 vs 257，mcp_server.py 未修改，与本步无关）。"
    "server/ 残余 db/ 延迟 import 5 文件（job_handlers 6、job_executor:63、_mcp_common:127、tools_workspace:253）"
    "按清单 §7.3 留给 20.6。提交 25f2575（含 task_id），台账已登记（dfc0918）。"
)


def call(client, method, params):
    if getattr(client, "is_http_client", False) and hasattr(client, "call_with_autostart"):
        return client.call_with_autostart(method, params)
    call_fn = getattr(client, "call", None) or getattr(client, "_rpc").call
    return call_fn(method, params)


def main() -> int:
    client = get_daemon_client()
    result = call(client, "task.report", {
        "task_id": TASK_ID,
        "step_id": STEP_ID,
        "summary": SUMMARY,
        "evidence_path": ".design/architecture-adr-convergence/evidence/t20-replace-server-callsites.md",
        "evidence_hash": "sha256:39b1797a815d0cffeec9b6a7a7b2ba20f3a61194c1547cc9705430d08900c376",
        "snapshot_id": "7a4d80c648cc3600",
        "success": True,
        "request_id": f"req-report-{uuid.uuid4().hex}",
        "identity": IDENTITY,
        "lease_token": LEASE_TOKEN,
        "fencing_counter": FENCING,
    })
    print(json.dumps(result, ensure_ascii=False, default=str)[:1200])
    return 0


if __name__ == "__main__":
    sys.exit(main())
