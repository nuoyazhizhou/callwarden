# -*- coding: utf-8 -*-
"""任务 18 阶段 A：executor handoff（executor_ready_for_review）。"""
import json
import os
import sys
import uuid

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.dirname(
    os.path.dirname(os.path.dirname(os.path.abspath(__file__)))))))

from callwarden.server.daemon_client import get_daemon_client  # noqa: E402

TASK_ID = "T-1796110611001-a2144a64"
STEP_ID = "S-f3457bde1e4b51eeaf140e98"
REPORT_REQ = "req-report-cee62aa934b8491cb77a849fa92ed8a1"
EVIDENCE_PATH = ".design/architecture-adr-convergence/evidence/stage3-checkpoint-task18.md"
EVIDENCE_HASH = "abc1b56904975a35e625154921580b04e680f5f2f64c536a7fcbaad03e5595ca"

EXECUTOR = {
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

    acquire = call(client, "lease.acquire", {
        "task_id": TASK_ID,
        "role": "executor",
        "ttl_seconds": 3600,
        "identity": EXECUTOR,
        "request_id": f"req-acq-{uuid.uuid4().hex}",
    })
    print("lease.acquire:", json.dumps(acquire, ensure_ascii=False, default=str)[:600])
    token = (acquire.get("lease_token") or acquire.get("token")
             or acquire.get("lease", {}).get("lease_token"))
    fencing = (acquire.get("fencing_counter") or acquire.get("fencing")
               or acquire.get("lease", {}).get("fencing_counter"))
    if not token:
        print("FATAL: no lease token")
        return 1

    handoff = call(client, "task.handoff", {
        "task_id": TASK_ID,
        "from_role": "executor",
        "outcome": "executor_ready_for_review",
        "next_role": "reviewer",
        "next_action": "独立复核验收 #6 三项证据（回滚演练 PASS、删除重建 PASS、移库执行后服务不可用已回滚）与 §19 记录",
        "reason": (
            "step S-f3457bde1e4b51eeaf140e98（fix_defect F-cp-6）完成："
            "验收 #6 回滚演练 PASS（drill_ok=true，K 层 fail-soft 回落旧表 2563）；"
            "删除重建 PASS（rebuild_ok=true，snapshot_id=1，1473+6=1479）；"
            "移库执行后服务不可用（daemon 冷加载与任务路径仍依赖旧库，"
            "snapshot_state.rs L268-404）已回滚 rollback_ok=true；"
            "移库前置=C 组+CG-D3 观察期未开始，gap 登记 owner_route=planner。"
            f"证据 {EVIDENCE_PATH} §19，evidence_hash={EVIDENCE_HASH}。"
        ),
        "independence_requirement": "required",
        "request_id": f"req-handoff-{uuid.uuid4().hex}",
        "step_id": STEP_ID,
        "report_request_id": REPORT_REQ,
        "evidence_path": EVIDENCE_PATH,
        "evidence_hash": EVIDENCE_HASH,
        "identity": EXECUTOR,
        "lease_token": token,
        "fencing_counter": fencing,
    })
    print("task.handoff:", json.dumps(handoff, ensure_ascii=False, default=str)[:1000])
    if handoff.get("error"):
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
