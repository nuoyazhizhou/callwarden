# -*- coding: utf-8 -*-
"""任务 20.3 step report（T-1796110768178-3a8e23cc / S-1796110768207-3c3ced4）。"""
import json
import os
import sys
import uuid

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.dirname(
    os.path.dirname(os.path.dirname(os.path.abspath(__file__)))))))

from callwarden.server.daemon_client import get_daemon_client  # noqa: E402

TASK_ID = "T-1796110768178-3a8e23cc"
STEP_ID = "S-1796110768207-3c3dced4"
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
    "20.3 完成：db 向量/影响/演化/克隆检测 4 文件 callwarden_core 调用点全部替换为 Python 路径，"
    "实际导入/调用归零（残余仅 docstring 提及）。"
    "db/db_vector.py 删除 batch_cosine_similarity/py_vector_topk 调用点与 Rust 批量余弦分支，"
    "semantic_search/find_similar_functions 直接 _batch_cosine + numpy 排序；"
    "db/db_impact.py 删除 py_cross_layer_impact 调用点与 _cross_layer_impact_via_rust 方法"
    "（cross_layer_impact 三层正则走 Python）；"
    "db/db_evolution.py 删除 py_defect_correlation 调用点与 _defect_correlation_via_rust 方法；"
    "db/db_clone_detection.py 删除 py_detect_clones_core 调用点及 _detect_clone_groups_via_rust/"
    "_detect_clone_pairs_via_rust/_persist_clone_pairs_result 三个 Rust 专用辅助，"
    "detect_clones 走 Python 全路径（MinHash/LSH/Jaccard）。"
    "tests/test_clone_detection.py 删除 Rust 专属测试（monkeypatch 已删方法，保留将永久失败）。"
    "验证：4 db 文件+测试文件 py_compile OK；8 个测试文件 135 passed + 1 failed"
    "（唯一失败即被删除的 Rust 专属测试），删除后 test_clone_detection.py 单独 11 passed；"
    "各 *_diff 双读对拍测试全部通过（Rust 路径缺失时按既有 skip 语义跳过）。"
    "db_audit_chain 2 处 missing（audit_compute_signature/audit_canonical_json）按 20.1 登记保留随 20.6 删除。"
    "生产 RPC（semantic_search/find_similar_functions/cross_layer_impact/defect_correlation/detect_clones）"
    "已存在且行为不变。提交 c14a755（含 task_id），台账已登记（726b6a2）。"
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
        "evidence_path": ".design/architecture-adr-convergence/evidence/t20-replace-vector-impact-evolution-clone.md",
        "evidence_hash": "sha256:8b3e40c8e7354fc9aa2abf0a236479c679587a44a174e34d7a6bf477faadb608",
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
