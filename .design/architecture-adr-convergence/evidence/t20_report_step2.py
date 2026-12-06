# -*- coding: utf-8 -*-
"""任务 20.2 step report（T-1796110768178-3a8e23cc / S-1796110768207-3c3cff68）。"""
import json
import os
import sys
import uuid

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.dirname(
    os.path.dirname(os.path.dirname(os.path.abspath(__file__)))))))

from callwarden.server.daemon_client import get_daemon_client  # noqa: E402

TASK_ID = "T-1796110768178-3a8e23cc"
STEP_ID = "S-1796110768207-3c3cff68"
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
    "20.2 完成：db/db_base.py 移除全部 callwarden_core 调用点（4 处），Python 路径成为唯一本地路径。"
    "_get_graph_store 恒定 return None（调用方既有 None→SQL 降级语义，生产查询走 daemon query.* RPC）；"
    "_init_schema 删除 storage_initialize_or_migrate 与 sqlite_migrate_schema 两个 Rust 调用块，"
    "compat 校验 + 9 项辅助 schema 幂等补齐保留为无条件 Python 迁移路径；"
    "_get_current_version 删除 Rust 短路直接 SQL。"
    "_connect 的 CW_USE_RUST_STORAGE foreign_keys 环境开关行为保留未动（非 callwarden_core 调用点，"
    "改动会破坏依赖 FK=OFF 的测试路径）。"
    "验证：py_compile+import OK；冒烟 4 断言 PASS（schema 版本 / 恒定 None / SQL 降级查询 / 辅助 schema）；"
    "测试子集（audit_chain+multi_llm_p4+db_risk+rollback_config）109 passed 0 failed；"
    "GraphStore 断言类 5 项预期失败（unexpectedly None / full_started 超时）与恒定 None 预期一致，归 20.8 迁移。"
    "db_build.py（12 处 missing）与 rust_parser_facade.py（13 处 missing）按 20.1 登记保留，"
    "待 D-INV-01/02/03 RPC 就位后另行处理。提交 3b7bf4c（含 task_id），台账已登记。"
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
        "evidence_path": ".design/architecture-adr-convergence/evidence/t20-replace-build-base-callsites.md",
        "evidence_hash": "sha256:35632f6702a197678519dd8c817619e676c6e51a844d0142045c07ae7446f880",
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
