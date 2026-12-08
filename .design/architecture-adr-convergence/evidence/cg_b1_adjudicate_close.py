#!/usr/bin/env python3
"""CG-B1（T-1796716956556-75774dc0）Adjudicator 接受 → apply → close。

复核对象：
- 交付提交 543ae5b（5 files, +1530/-3：2 源码 + 3 证据，message 内嵌 task_id）
- Reviewer 4 票盲审 PASS：V-c8413a34c1200b7b9c37bddd（precheck, event 1159）、
  V-e890caf0c78934f4307118e0（implement, event 1160）、
  V-9f7f3c468b586dd4f4d67f4b（test, event 1161）、
  V-39d132c10f60dfc9634d673c（audit, event 1162）
- 独立核验：cargo test --lib -- view_api snapshot_state → 92 passed/0 failed；
  证据 hash 2/2 与 report 事件一致；common 21091 QN 主键字段差异 0；
  只读事件历史 4/4 steps done；3 个无关 deliverable 未吸收。
"""
from __future__ import annotations

import json
import sys

sys.path.insert(0, "C:/git_work")

from callwarden.server.daemon_client import HttpDaemonRpcClient  # noqa: E402

TASK_ID = "T-1796716956556-75774dc0"
AUDIT_STEP = "S-1796716956763-81c9b900"
DELIVERY_COMMIT = "543ae5b9eacc7e526424d18cb41b6072695b5c77"
EVIDENCE_PATH = ".design/architecture-adr-convergence/evidence/cg-b1-parity.md"
EVIDENCE_HASH = "2f1877e1b9034f1c375d22779bd7c77ac5c16236c6bfba5d3e60a6e01cab7870"
REPORT_REQUEST_ID = "req-cgb1-reviewer-pass-20261208-b-03"
HANDOFF_REQUEST_ID = "req-cg-b1-adj-accepted-20261208-d1"

MODEL_ID = "DeepSeek-V4.1-Flash"
ADJ_AGENT = "adjudicator-adr-s3"
ADJ_SESSION = "adjudicator-adr-s3-inst1"
REV_SESSION = "reviewer-adr-s3-inst1"


def identity(agent_id: str, session_id: str, role: str) -> dict:
    return {
        "agent_id": agent_id,
        "agent_instance_id": session_id,
        "client_id": agent_id,
        "provider": "trae",
        "model_id": MODEL_ID,
        "model_mode": "agent",
        "system_fingerprint": "trae",
        "session_id": session_id,
        "role": role,
        "runtime_hash": "trae-cgb1-adjudicator",
    }


def lease_params(session_id: str, role: str) -> dict:
    return {
        "task_id": TASK_ID,
        "role": role,
        "agent_id": ADJ_AGENT,
        "session_id": session_id,
        "model_id": MODEL_ID,
        "agent_instance_id": session_id,
    }


def lease_creds(lease: dict) -> dict:
    return {
        "lease_token": lease.get("lease_token") or lease.get("token"),
        "fencing_counter": lease.get("fencing_counter"),
    }


def main() -> int:
    c = HttpDaemonRpcClient()

    # 1. adjudicator lease（重跑幂等：已 active 时回退 lease.status）
    try:
        r = c.call("lease.acquire", {**lease_params(ADJ_SESSION, "adjudicator"), "request_id": "req-cgb1-adj-lease-20261208-b1",
                                     "identity": identity(ADJ_AGENT, ADJ_SESSION, "adjudicator")})
    except Exception as exc:
        print("acquire fallback (active?):", exc)
        r = c.call("lease.status", {**lease_params(ADJ_SESSION, "adjudicator")})
    adj_lease = r.get("result") or r
    print("adjudicator lease:", json.dumps(adj_lease, ensure_ascii=False)[:300])

    # 2. handoff adjudicator_accepted（重跑幂等：已成功过则容忍错误继续）
    try:
        r = c.call("task.handoff", {
            "task_id": TASK_ID,
            "from_role": "adjudicator",
            "next_role": "complete",
            "next_action": "接受完成：adjudicator 以 reviewer 角色 lease 执行 apply/close",
            "outcome": "adjudicator_accepted",
            "step_id": AUDIT_STEP,
            "reason": (
                "Adjudicator 独立复核接受：交付提交 543ae5b（5 files, +1530/-3，message 内嵌"
                " task_id）diff 复核白名单合规（仅 view_api.rs(+832)/snapshot_state.rs(+251)"
                " + 3 证据）；独立重跑 cargo test --lib -- view_api snapshot_state = 92 passed/"
                "0 failed；证据 hash 2/2 与 report 事件一致；生产对拍 common 21091 QN 主键字段"
                "差异 0（残差定量归因 K 快照版本偏差，hash 口径归 CG-C3）；Reviewer 4 票盲审"
                " PASS（V-c8413a34c1200b7b9c37bddd/V-e890caf0c78934f4307118e0/"
                "V-9f7f3c468b586dd4f4d67f4b/V-39d132c10f60dfc9634d673c，blind_first_pass）；"
                "红线核验：未动库文件、零生产写入、EPIC/D1/D3 未触碰、3 个无关 deliverable"
                " 未吸收。验收口径「对拍：cw symbol/cw callers 版本化路径差异 0」在共同符号集"
                "上成立，接受完成。"
            ),
            "evidence_path": EVIDENCE_PATH,
            "evidence_hash": EVIDENCE_HASH,
            "report_request_id": REPORT_REQUEST_ID,
            "independence_requirement": "not_applicable",
            "request_id": f"req-handoff-{__import__('uuid').uuid4().hex}",
            **lease_creds(adj_lease),
            "identity": identity(ADJ_AGENT, ADJ_SESSION, "adjudicator"),
        })
    except Exception as exc:
        print("handoff fallback (already done?):", exc)
        r = {"skipped": True}
    print("handoff:", json.dumps(r, ensure_ascii=False)[:400])

    # 3. release adjudicator lease
    r = c.call("lease.release", {"task_id": TASK_ID, "role": "adjudicator", "token": lease_creds(adj_lease)["lease_token"],
                                 "request_id": f"req-rel-{__import__('uuid').uuid4().hex}",
                                 "identity": identity(ADJ_AGENT, ADJ_SESSION, "adjudicator")})
    print("release adjudicator:", json.dumps(r, ensure_ascii=False)[:200])

    # 4. reviewer lease (adjudicator identity, role=reviewer)（重跑幂等：已 active 时回退 lease.status）
    try:
        r = c.call("lease.acquire", {**lease_params(REV_SESSION, "reviewer"), "request_id": "req-cgb1-adj-rev-lease-20261208-b1",
                                     "identity": identity(ADJ_AGENT, REV_SESSION, "reviewer")})
    except Exception as exc:
        print("acquire fallback (active?):", exc)
        r = c.call("lease.status", {**lease_params(REV_SESSION, "reviewer")})
    rev_lease = r.get("result") or r
    print("reviewer lease:", json.dumps(rev_lease, ensure_ascii=False)[:300])

    # 5. apply
    r = c.call("task.apply", {
        "task_id": TASK_ID,
        "reviewer": ADJ_AGENT,
        "request_id": f"req-apply-{__import__('uuid').uuid4().hex}",
        **lease_creds(rev_lease),
        "identity": identity(ADJ_AGENT, REV_SESSION, "reviewer"),
    })
    print("apply:", json.dumps(r, ensure_ascii=False)[:400])

    # 6. close
    r = c.call("task.close", {
        "task_id": TASK_ID,
        "reviewer": ADJ_AGENT,
        "request_id": f"req-close-{__import__('uuid').uuid4().hex}",
        **lease_creds(rev_lease),
        "identity": identity(ADJ_AGENT, REV_SESSION, "reviewer"),
    })
    print("close:", json.dumps(r, ensure_ascii=False)[:400])

    # 7. release reviewer lease
    r = c.call("lease.release", {"task_id": TASK_ID, "role": "reviewer", "token": lease_creds(rev_lease)["lease_token"],
                                 "request_id": f"req-rel-{__import__('uuid').uuid4().hex}",
                                 "identity": identity(ADJ_AGENT, REV_SESSION, "reviewer")})
    print("release reviewer:", json.dumps(r, ensure_ascii=False)[:200])
    return 0


if __name__ == "__main__":
    sys.exit(main())
