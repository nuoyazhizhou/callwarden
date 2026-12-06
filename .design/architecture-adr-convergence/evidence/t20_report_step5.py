# -*- coding: utf-8 -*-
"""任务 20.5 step report（T-1796110768178-3a8e23cc / S-1796110768207-3c3ed61c）。"""
import json
import os
import sys
import uuid

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.dirname(
    os.path.dirname(os.path.dirname(os.path.abspath(__file__)))))))

from callwarden.server.daemon_client import get_daemon_client  # noqa: E402

TASK_ID = "T-1796110768178-3a8e23cc"
STEP_ID = "S-1796110768207-3c3ed61c"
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
    "20.5 完成：cli/ 与 cicd/ 调用点替换。"
    "cli/main.py _handle_stats 删除 Rust 短路（from callwarden_core import stats_command_run_py "
    "try/except 与 fail-soft 降级分支整体移除），直接 Python json.dumps(stats, indent=2) 输出；"
    "docstring 更新为 20.5 语义。"
    "cicd/artifact_e2e.py 新增 wheel_no_ext 门禁：wheel 构建后用 zipfile 扫描条目，"
    "存在 callwarden_core*.pyd/.so 即 fail-closed 拒绝；模块 docstring 流程与 honesty 声明同步更新。"
    "边界：cli/main.py L11280 cw graph（build_graph_from_c_files）属任务 19.5 范围（串行于 20.5），本步未触碰；"
    "wheel_no_ext 门禁当前预期为红（工作树仍有 callwarden_core.pyd，20.7 移除扩展构建后转绿，fail-closed 语义）；"
    "全量 artifact_e2e 未运行（发布门禁场景：wheel 构建+venv+隔离 daemon+MCP wire）。"
    "验证：cli/main.py 与 cicd/artifact_e2e.py py_compile OK；cw stats 冒烟输出 JSON 正常 exit 0；"
    "test_phase5_1c_stats_diff（5 例，测试文件内联 Rust-vs-Python 对拍，不引用 cli/main.py）与 "
    "test_cli_062_http_rpc 全绿；test_phase5_1c_stats_diff 登记 20.8 迁移清单。"
    "提交 2fe1110（含 task_id），台账已登记（75eb1f6）。"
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
        "evidence_path": ".design/architecture-adr-convergence/evidence/t20-replace-cli-cicd.md",
        "evidence_hash": "sha256:bd75d873159c35be2653ab100b74a473d33e157924578ceaddad61a5e0bd6451",
        "snapshot_id": "c7bddea6692a90ca",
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
