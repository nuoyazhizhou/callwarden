# -*- coding: utf-8 -*-
"""任务 19.5 step report（T-1796110677931-37641a54 / S-1796110677972-39d7a06c）。

snapshot_id 不再硬编码：从 task_workspace_bindings → daemon registry.db
daemon_workspaces 实时解析，避免 refresh --all 轮转快照后 mismatch。
"""
import json
import os
import sqlite3
import sys
import uuid

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.dirname(
    os.path.dirname(os.path.dirname(os.path.abspath(__file__)))))))

from callwarden.server.daemon_client import get_daemon_client  # noqa: E402

TASK_ID = "T-1796110677931-37641a54"
STEP_ID = "S-1796110677972-39d7a06c"
LEASE_TOKEN = "1f810117bb1c4671188fcb34d797549a422be173216f9986519586c54086263b"
FENCING = 2

GOV = r"C:\Users\wanpi\.callwarden\governance.db"
REG = os.path.expanduser(r"~\.callwarden\daemon\registry.db")

IDENTITY = {
    "agent_id": "trae-executor",
    "agent_instance_id": "inst-1793414579172-exec",
    "session_id": "sess-1793414579172",
    "model_id": "DeepSeek-V4.1-Flash",
    "role": "executor",
}

SUMMARY = (
    "19.5 完成：cw graph build-from-c 下线（判定：无使用记录）。"
    "排查面：生产代码仅 cli/main.py 定义本身与 categories.py 分类描述；"
    "tests/ 无任何针对该 CLI 命令的测试；cli_reference.md 引用的 examples/c_project "
    "目录不存在；唯一入口 from callwarden_core import build_graph_from_c_files "
    "在 20.7 删 cdylib 后将 ImportError，保留即死命令。"
    "变更：cli/main.py 删 _handle_graph（133 行）/_READONLY_GRAPH_ACTIONS/"
    "子命令注册/argparse+dispatch 两分支；cli/categories.py 删条目与 scope 同步；"
    "docs 4 处同步（cli_reference 删章节+概览表再生成/mcp_tools/TEST_CASES/"
    "abi-error-code-contract）；tests 2 处同步（顶层命令总数断言 88->87、"
    "已收口命令清单移除 graph build-from-c）。"
    "验证：py_compile OK；cw stats 冒烟 exit 0（symbol_count=940815）；"
    "cw --help 分类 1 不再列 graph（graph-model 保留）；"
    "_SUBCOMMANDS AST 解析 82 个无 graph；7 测试文件 156 passed 全绿"
    "（category_source/cli_main_help/cli_reference_sections/cli_docs_structure/"
    "phase5_1_cli_diff/cli_task_c9/i18n_placeholder）。"
    "影响：cli 层 callwarden_core 引用归零，20.6 db/ 删除与 20.7 cdylib 删除"
    "不再被 cli 层阻塞；顶层命令总数 88->87 已同步文档与断言。"
    "提交 3b7685c（含 task_id），台账已登记（ccac785）。"
)


def resolve_snapshot_id() -> str:
    """binding → capture → workspace_instance_id → registry snapshot_id。"""
    conn = sqlite3.connect(f"file:{GOV}?mode=ro", uri=True)
    row = conn.execute(
        "SELECT c.workspace_instance_id FROM task_workspace_bindings b "
        "JOIN workspace_authority_captures c "
        "ON c.workspace_capture_id = b.workspace_capture_id "
        "WHERE b.task_id=?", (TASK_ID,)).fetchone()
    conn.close()
    if not row or not row[0]:
        raise SystemExit(f"任务 {TASK_ID} 无 workspace binding/capture 记录")
    instance = row[0]
    conn = sqlite3.connect(f"file:{REG}?mode=ro", uri=True)
    row = conn.execute(
        "SELECT snapshot_id FROM daemon_workspaces WHERE workspace_instance_id=?",
        (instance,)).fetchone()
    conn.close()
    if not row or not row[0]:
        raise SystemExit(f"registry 无 instance {instance} 的 snapshot_id")
    return row[0]


def call(client, method, params):
    if getattr(client, "is_http_client", False) and hasattr(client, "call_with_autostart"):
        return client.call_with_autostart(method, params)
    call_fn = getattr(client, "call", None) or getattr(client, "_rpc").call
    return call_fn(method, params)


def main() -> int:
    snapshot_id = resolve_snapshot_id()
    print("resolved snapshot_id:", snapshot_id)
    client = get_daemon_client()
    result = call(client, "task.report", {
        "task_id": TASK_ID,
        "step_id": STEP_ID,
        "summary": SUMMARY,
        "evidence_path": ".design/architecture-adr-convergence/evidence/t19-deprecate-graph.md",
        "evidence_hash": "sha256:6b813a42a26d09de4a7fbe7244f234f8167f9ba3dc2bdc5dd8f4ee02f75070d1",
        "snapshot_id": snapshot_id,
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
