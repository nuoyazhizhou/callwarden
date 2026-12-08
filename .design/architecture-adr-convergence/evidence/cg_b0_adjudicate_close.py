#!/usr/bin/env python3
"""CG-B0 阶段 C：adjudicator 门禁核验 → adjudicator_accepted → reviewer lease → apply → close → release。

门禁核验（只读已核实）：status=review、4 steps 全 done、无子任务、4 verdicts 已持久化
（event 1155-1158，全部 blind_first_pass/pass/findings=[]，与 4 个 step 一一对应）。
"""
from __future__ import annotations

import json
import os
import sys
import uuid

sys.path.insert(0, "C:/git_work")

from callwarden.server.daemon_client import get_daemon_client  # noqa: E402

TASK_ID = "T-1796709865455-6eefecb0"
STEP_ID = "S-1796709865489-70f22eb0"
EVIDENCE_PATH = ".design/architecture-adr-convergence/evidence/cg-b0-checkpoint.md"
EVIDENCE_HASH = "37284018c84215712495613bd551e9282b60cbd5e51de1f70b7f9ddd10e48e0c"
REPORT_REQUEST_ID = "req-cgb0-reviewer-pass-20261208-03"

ADJUDICATOR = {
    "agent_id": "adjudicator-adr-s3",
    "agent_instance_id": "adjudicator-adr-s3-inst1",
    "session_id": "adjudicator-adr-s3-20261203",
    "model_id": "DeepSeek-V4.1-Flash",
    "role": "adjudicator",
}

VERDICT_IDS = [
    "V-0f0f1e3f6c8a0d2cb0e91ca0",
    "V-e8b785029ce082da190b9a28",
    "V-0e69052271c51a60ec890d66",
    "V-a57a2a8791ab713f3bf942ff",
]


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
            "独立复核 PASS：4 verdicts（" + " / ".join(VERDICT_IDS) + "，"
            "event 1155-1158，全部 blind_first_pass/pass/findings=[]）与 4 个 step 一一对应；"
            "4 steps 全 done；无子任务；reviewer_pass handoff event 21659"
            "（assignment A-b6415d8f649c3ef6d8067da4）；交付提交 7cd9fec"
            "（7 files +748：3 源码 + 4 证据）+ 台账 9f16f47，DDL 与 cutover-plan §9 决策 1 逐字一致；"
            "Reviewer 独立重跑 cargo test --lib -- file_instance_map 7 passed/0 failed；"
            "证据 SHA-256 4/4 与 report 事件（21640/21645/21650/21655）一致；"
            "既有失败 compare_uses_governance_baseline_and_tolerance 经基线复现披露与本卡无关。"
            "无 finding，接受完成。"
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

    # 3. 释放 adjudicator lease
    call(client, "lease.release", {
        "task_id": TASK_ID,
        "role": "adjudicator",
        "token": token,
        "request_id": f"req-rel-{uuid.uuid4().hex}",
        "identity": ADJUDICATOR,
    })
    print("adjudicator lease released")

    # 4. adjudicator 以 reviewer 角色 acquire lease（fencing 递增）
    reviewer_identity = dict(ADJUDICATOR, role="reviewer")
    rtoken, rfencing = acquire(client, "reviewer", reviewer_identity)

    # 5. apply
    apply_res = call(client, "task.apply", {
        "task_id": TASK_ID,
        "reviewer": "reviewer-adr-s3",
        "request_id": f"req-apply-{uuid.uuid4().hex}",
        "identity": reviewer_identity,
        "lease_token": rtoken,
        "fencing_counter": rfencing,
    })
    print("task.apply:", json.dumps(apply_res, ensure_ascii=False, default=str)[:600])
    if apply_res.get("error"):
        return 1

    # 6. close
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

    # 7. release reviewer lease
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
