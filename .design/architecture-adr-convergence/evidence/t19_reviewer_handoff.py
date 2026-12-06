# -*- coding: utf-8 -*-
"""任务 19 reviewer_pass handoff（verdict 已全部提交，单独补发 handoff）。"""
import json
import os
import sys
import uuid

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.dirname(
    os.path.dirname(os.path.dirname(os.path.abspath(__file__)))))))

from callwarden.server.daemon_client import get_daemon_client  # noqa: E402

TASK_ID = "T-1796110677931-37641a54"
LEASE_TOKEN = "37e94c3789161ff6da8514ac04daf3d48202203ac04830450364343ad0136223"
FENCING = 3

IDENTITY = {
    "agent_id": "trae-reviewer",
    "agent_instance_id": "inst-1793414579172-rev",
    "session_id": "sess-1793414579172-rev",
    "model_id": "DeepSeek-V4.1-Flash",
    "role": "reviewer",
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
        "from_role": "reviewer",
        "outcome": "reviewer_pass",
        "next_role": "adjudicator",
        "next_action": "adjudicate 任务 19 全部 5 step（门禁核验：step done、verdict 齐、无越界、基线一致）后 apply/close",
        "reason": "Reviewer 对 19.1-19.5 全部 5 step 独立盲审 PASS（verdict V-cc619ff4/V-9459128c/"
                  "V-3c62c706/V-6468b1ad/V-f8fe5c34）："
                  "19.1 迁移范围一致+0 残留+独立重跑 2818/4/1 与基线同名；"
                  "19.2/19.3 bin/ 只剩 cw_daemon.rs、Cargo.toml 只剩 cw-daemon 声明；"
                  "19.4 cli/ 只剩 6 基础模块+部署脚本同步；"
                  "19.5 cli 层 callwarden_core 归零+文档测试同步+156 passed。无 finding。",
        "independence_requirement": "required",
        "request_id": f"req-handoff-{uuid.uuid4().hex}",
        "report_request_id": "req-report-442a005cc6b34dceb9be55a38291c7f1",
        "step_id": "S-1796110677972-39d7a06c",
        "evidence_path": ".design/architecture-adr-convergence/evidence/t19-deprecate-graph.md",
        "evidence_hash": "sha256:6b813a42a26d09de4a7fbe7244f234f8167f9ba3dc2bdc5dd8f4ee02f75070d1",
        "identity": IDENTITY,
        "lease_token": LEASE_TOKEN,
        "fencing_counter": FENCING,
    })
    print("handoff:", json.dumps(handoff, ensure_ascii=False, default=str)[:600])
    return 0


if __name__ == "__main__":
    sys.exit(main())
