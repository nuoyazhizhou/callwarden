# -*- coding: utf-8 -*-
"""任务 19 最终 executor handoff：全部 5 step done → executor_ready_for_review。"""
import json
import os
import sys
import uuid

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.dirname(
    os.path.dirname(os.path.dirname(os.path.abspath(__file__)))))))

from callwarden.server.daemon_client import get_daemon_client  # noqa: E402

TASK_ID = "T-1796110677931-37641a54"
REPORT_REQUEST_ID = "req-report-442a005cc6b34dceb9be55a38291c7f1"
EVIDENCE_PATH = ".design/architecture-adr-convergence/evidence/t19-deprecate-graph.md"
EVIDENCE_HASH = "sha256:6b813a42a26d09de4a7fbe7244f234f8167f9ba3dc2bdc5dd8f4ee02f75070d1"
LEASE_TOKEN = "1f810117bb1c4671188fcb34d797549a422be173216f9986519586c54086263b"
FENCING = 2

IDENTITY = {
    "agent_id": "trae-executor",
    "agent_instance_id": "inst-1793414579172-exec",
    "session_id": "sess-1793414579172",
    "model_id": "DeepSeek-V4.1-Flash",
    "role": "executor",
}


def call(client, method, params):
    if getattr(client, "is_http_client", False) and hasattr(client, "call_with_autostart"):
        return client.call_with_autostart(method, params)
    call_fn = getattr(client, "call", None) or getattr(client, "_rpc").call
    return call_fn(method, params)


def main() -> int:
    client = get_daemon_client()
    handoff = call(client, "task.handoff", {
        "task_id": TASK_ID,
        "from_role": "executor",
        "outcome": "executor_ready_for_review",
        "next_role": "reviewer",
        "next_action": "blind review 任务 19 全部 5 step（Rust CLI 与半成品二进制下线），核对删除范围、行为不变与基线一致性",
        "reason": "任务 19 全部 5 step done："
                  "19.1 迁移 10 个 daemon 复用 CLI 库模块至 daemon/services（b5385c9）；"
                  "19.2 git rm cw_agent.rs 占位二进制 + autobins=false（ec67f74）；"
                  "19.3 git rm cw_client.rs 占位二进制（3f6a36f）；"
                  "19.4 git rm cw_cli.rs 7000+ 行 clap 骨架与 7 个仅 CLI 模块，部署脚本同步（7488823）；"
                  "19.5 cw graph build-from-c 下线（无使用记录判定），cli 层 callwarden_core 引用归零（3b7685c）。"
                  "各 step cargo check/python 验证全过，cargo test 失败项与基线逐项一致。",
        "independence_requirement": "required",
        "request_id": f"req-handoff-{uuid.uuid4().hex}",
        "report_request_id": REPORT_REQUEST_ID,
        "step_id": "S-1796110677972-39d7a06c",
        "evidence_path": EVIDENCE_PATH,
        "evidence_hash": EVIDENCE_HASH,
        "identity": IDENTITY,
        "lease_token": LEASE_TOKEN,
        "fencing_counter": FENCING,
    })
    print(json.dumps(handoff, ensure_ascii=False, default=str)[:1200])
    return 0


if __name__ == "__main__":
    sys.exit(main())
