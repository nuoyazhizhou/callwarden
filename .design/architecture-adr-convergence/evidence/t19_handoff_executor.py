# -*- coding: utf-8 -*-
"""任务 19.1 executor handoff：executor_ready_for_review → reviewer。"""
import json
import os
import sys
import uuid

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.dirname(
    os.path.dirname(os.path.dirname(os.path.abspath(__file__)))))))

from callwarden.server.daemon_client import get_daemon_client  # noqa: E402

TASK_ID = "T-1796110677931-37641a54"
STEP_ID = "S-1796110677972-39d0c0a8"
REPORT_REQUEST_ID = "req-report-326ad6dac9be49389086003d34998baf"
EVIDENCE_PATH = ".design/architecture-adr-convergence/evidence/t19-move-modules.md"
EVIDENCE_HASH = "sha256:0732cfdfe0e40e1ed35314a98a75d3fb27656cf78b3e15f07dc9b0cb7b959faa"
LEASE_TOKEN = "e4b3ab2513bbdb30ec2e94b4458b20320df9e6e3cec2dba7b48a8e27c0d23345"
FENCING = 1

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
        "next_action": "blind review 19.1 模块迁移（git mv + 引用路径更新 + 过渡 re-export），核对行为不变与基线一致性",
        "reason": "19.1 完成：10 模块迁入 daemon/services，daemon 侧 24 处引用改指 services::*，"
                  "cli/mod.rs 过渡 re-export，runtime.rs 2 处 pub(super)→pub(crate)，cw_daemon.rs pki 4 处改指。"
                  "cargo check 0 errors；cargo test 2818/4 基线一致。交付提交 b5385c9。",
        "independence_requirement": "required",
        "request_id": f"req-handoff-{uuid.uuid4().hex}",
        "report_request_id": REPORT_REQUEST_ID,
        "step_id": STEP_ID,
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
