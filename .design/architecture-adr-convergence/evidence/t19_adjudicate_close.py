# -*- coding: utf-8 -*-
"""任务 19 阶段 C：adjudicator 门禁核验 → adjudicator_accepted → reviewer lease → apply → close → release。

门禁核验（t19_adjudicate_check.py / t19_check_verdicts.py 输出）：status=review、
5 steps 全 done、无子任务、5 verdicts 已持久化（event 1166-1170，全部
blind_first_pass/pass/findings=[]，与 5 个 step 一一对应）。
"""
import json
import os
import sys
import uuid

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.dirname(
    os.path.dirname(os.path.dirname(os.path.abspath(__file__)))))))

from callwarden.server.daemon_client import get_daemon_client  # noqa: E402

TASK_ID = "T-1796110677931-37641a54"
STEP_ID = "S-1796110677972-39d7a06c"
EVIDENCE_PATH = ".design/architecture-adr-convergence/evidence/t19-reviewer-review.md"
EVIDENCE_HASH = "fad91b4bd5961ffe7fd66423bc2fd82e1a33a33aab7357e87606743896cde3c3"
REPORT_REQUEST_ID = "req-report-442a005cc6b34dceb9be55a38291c7f1"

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
            "独立复核 PASS：5 verdicts（V-cc619ff46c61981a8ca11272 / V-9459128c1f8756ac7efacfe6 / "
            "V-3c62c706534896a6e0397042 / V-6468b1ad7ee2227c6cbebe31 / V-f8fe5c34006cd30f0efecc16，"
            "event 1166-1170，全部 blind_first_pass/pass/findings=[]）与 5 个 step 一一对应；"
            "5 steps 全 done；无子任务；reviewer_pass handoff event 22614（assignment A-2ba6b5d19b66e0262db2f53b）；"
            "交付提交链 b5385c9（19.1 模块迁移）/ ec67f74（19.2）/ 3f6a36f（19.3）/ 7488823（19.4）/ "
            "3b7685c（19.5）+ 台账 ccac785 + 证据归档 54ff248，范围与各 step 描述一致、无越界；"
            "Reviewer 独立重跑 cargo test 2818/4/1 与既有基线逐项同名；cli 层 callwarden_core 引用归零、"
            "bin/ 只剩 cw_daemon。无 finding，接受完成。"
        ),
        "independence_requirement": "not_applicable",
        "request_id": f"req-handoff-{uuid.uuid4().hex}",
        "report_request_id": REPORT_REQUEST_ID,
        "step_id": STEP_ID,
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
