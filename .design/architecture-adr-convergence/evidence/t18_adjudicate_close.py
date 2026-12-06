# -*- coding: utf-8 -*-
"""任务 18 阶段 C：adjudicator 门禁核验 → adjudicator_accepted → reviewer lease → apply → close → release。

门禁核验（t18_adjudicate_check.py 输出）：status=review、3 steps 全 done、
2 子任务全 closed、verdict V-db1644186279c578e74b704a 已持久化（event 1165）。
"""
import json
import os
import sys
import uuid

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.dirname(
    os.path.dirname(os.path.dirname(os.path.abspath(__file__)))))))

from callwarden.server.daemon_client import get_daemon_client  # noqa: E402

TASK_ID = "T-1796110611001-a2144a64"
EVIDENCE_PATH = ".design/architecture-adr-convergence/evidence/stage3-checkpoint-task18.md"
EVIDENCE_HASH = "abc1b56904975a35e625154921580b04e680f5f2f64c536a7fcbaad03e5595ca"

ADJUDICATOR = {
    "agent_id": "trae-adjudicator",
    "agent_instance_id": "inst-1793414579172-adj",
    "session_id": "sess-1793414579172-adj",
    "model_id": "DeepSeek-V4.1-Flash",
    "role": "adjudicator",
}


def call(client, method, params):
    if getattr(client, "is_http_client", False) and hasattr(client, "call_with_autostart"):
        return client.call_with_autostart(method, params)
    call_fn = getattr(client, "call", None) or getattr(client, "_rpc").call
    return call_fn(method, params)


def acquire(client, role, identity):
    res = call(client, "lease.acquire", {
        "task_id": TASK_ID,
        "role": role,
        "ttl_seconds": 3600,
        "identity": identity,
        "request_id": f"req-acq-{uuid.uuid4().hex}",
    })
    print(f"lease.acquire[{role}]:", json.dumps(res, ensure_ascii=False, default=str)[:400])
    token = (res.get("lease_token") or res.get("token")
             or res.get("lease", {}).get("lease_token"))
    fencing = (res.get("fencing_counter") or res.get("fencing")
               or res.get("lease", {}).get("fencing_counter"))
    if not token:
        raise SystemExit(f"FATAL: no lease token for {role}")
    return token, fencing


def main() -> int:
    client = get_daemon_client()

    # 1. adjudicator lease
    token, fencing = acquire(client, "adjudicator", ADJUDICATOR)

    # 2. adjudicator_accepted（next_role=complete，independence not_applicable）
    handoff = call(client, "task.handoff", {
        "task_id": TASK_ID,
        "from_role": "adjudicator",
        "outcome": "adjudicator_accepted",
        "next_role": "complete",
        "next_action": "接受完成：adjudicator 以 reviewer 角色 lease 执行 apply/close",
        "reason": (
            "独立复核 PASS：verdict V-db1644186279c578e74b704a（blind_first_pass/pass）"
            "已持久化（event 1165）；reviewer handoff event 22583；任务 3 steps 全 done；"
            "2 子任务（T-1796368918742-9733db08、T-1796376421782-8739fbf4）全 closed；"
            "验收 #6 三项证据与 §19 一致，无 finding。"
        ),
        "independence_requirement": "not_applicable",
        "request_id": f"req-handoff-{uuid.uuid4().hex}",
        "report_request_id": "req-report-cee62aa934b8491cb77a849fa92ed8a1",
        "step_id": "S-f3457bde1e4b51eeaf140e98",
        "evidence_path": EVIDENCE_PATH,
        "evidence_hash": EVIDENCE_HASH,
        "identity": ADJUDICATOR,
        "lease_token": token,
        "fencing_counter": fencing,
    })
    print("task.handoff:", json.dumps(handoff, ensure_ascii=False, default=str)[:900])
    if handoff.get("error"):
        return 1

    # 3. adjudicator 以 reviewer 角色 acquire lease（fencing 递增）
    reviewer_identity = dict(ADJUDICATOR, role="reviewer")
    rtoken, rfencing = acquire(client, "reviewer", reviewer_identity)

    # 4. apply
    apply_res = call(client, "task.apply", {
        "task_id": TASK_ID,
        "reviewer": "trae-adjudicator",
        "request_id": f"req-apply-{uuid.uuid4().hex}",
        "identity": reviewer_identity,
        "lease_token": rtoken,
        "fencing_counter": rfencing,
    })
    print("task.apply:", json.dumps(apply_res, ensure_ascii=False, default=str)[:600])
    if apply_res.get("error"):
        return 1

    # 5. close
    close_res = call(client, "task.close", {
        "task_id": TASK_ID,
        "request_id": f"req-close-{uuid.uuid4().hex}",
        "identity": reviewer_identity,
        "lease_token": rtoken,
        "fencing_counter": rfencing,
    })
    print("task.close:", json.dumps(close_res, ensure_ascii=False, default=str)[:600])
    if close_res.get("error"):
        return 1

    # 6. release
    release = call(client, "lease.release", {
        "task_id": TASK_ID,
        "role": "reviewer",
        "token": rtoken,
        "request_id": f"req-rel-{uuid.uuid4().hex}",
        "identity": reviewer_identity,
    })
    print("lease.release:", json.dumps(release, ensure_ascii=False, default=str)[:400])
    return 0


if __name__ == "__main__":
    sys.exit(main())
