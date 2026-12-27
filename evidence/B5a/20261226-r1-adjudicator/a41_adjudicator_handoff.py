"""B5a Adjudicator protected handoff (single controlled process, scope=adjudicator).

recheck -> lease.acquire(role=adjudicator, identity.role=adjudicator)
-> task.handoff(adjudicator_accepted / complete / not_applicable)
-> projection readback -> lease.release -> projection readback.

Raw lease token lives only in this process (never printed, never persisted).
"""

import hashlib
import json
import subprocess
import sys
from pathlib import Path

sys.path.insert(0, r"C:\git_work")
from callwarden.server.daemon_client import HttpDaemonRpcClient  # noqa: E402

TASK_ID = "T-1798334273140-ce92b12e"
STEP_ID = "S-1798334370817-0fefa4a8"
WS_INST = "4baea3ff12c2ea5c"
CANONICAL = r"C:/git_work/callwarden"
EV = Path(r"C:/git_work/callwarden/evidence/B5a/20261226-r1-adjudicator")

IDENTITY = {
    "agent_id": "wb-adj-b5a-ce92b12e-r1",
    "agent_instance_id": "inst-wb-adj-b5a-ce92b12e-r1-20261226",
    "session_id": "sess-wb-adj-b5a-ce92b12e-r1-20261226",
    "model_id": "hy4.1-flash",
    "role": "adjudicator",
    "client_id": "workbuddy-local",
    "provider": "workbuddy",
    "model_mode": "adjudicator-final-adjudication",
    "runtime_hash": "cw-adjudicator-b5a-ce92b12e-r1-20261226-v1",
}

DISPATCH_ID = "DSP-B5A-20261226-04"
REQUEST_ID = "rq-T-1798334273140-ce92b12e-adj-handoff-1"
REPORT_REQUEST_ID = "req-b5a-ce92b12e-report-1"
EVIDENCE_REL = "evidence/B5a/20261226-r1-adjudicator/adjudication_matrix.md"
EVIDENCE_ABS = EV / "adjudication_matrix.md"
SCOPE_ROLE = "adjudicator"
VERDICT_ID = "V-9a0672fbe912b7f70e918d40"
TC_HASH = "sha256:ab8a734b62c106519a8b62a93aaaae34e10643e6be943d11e8b7609f2b14e52f"

PROJ_KEYS = (
    "lifecycle_status", "workflow_status", "current_role", "next_role", "next_action",
    "decision", "action", "required_role", "step_id", "review", "blocking_reasons", "blocking_conditions",
)


def read_action():
    raw = subprocess.run(
        ["cw", "task", "next-action", TASK_ID, "--workspace-instance-id", WS_INST, "--json"],
        cwd=CANONICAL, capture_output=True, text=True, encoding="utf-8", errors="replace",
    )
    if raw.returncode != 0:
        raise RuntimeError(f"next-action rc={raw.returncode}: {raw.stderr[:500]} {raw.stdout[:500]}")
    return json.loads(raw.stdout)


def pick(p):
    out = {k: p.get(k) for k in PROJ_KEYS}
    out["authorization"] = p.get("authorization")
    out["task_contract"] = p.get("task_contract")
    ih = p.get("inbound_handoff") or {}
    out["inbound_handoff"] = {k: ih.get(k) for k in ("handoff_event_id", "from_role", "target_role", "outcome", "request_id", "matches_current_routing")}
    ph = p.get("prior_handoffs") or []
    out["prior_handoffs_tail"] = [{k: h.get(k) for k in ("handoff_event_id", "outcome", "request_id", "monotonic_seq")} for h in ph[-3:]]
    return out


def sanitize(obj):
    if isinstance(obj, dict):
        return {k: sanitize(v) for k, v in obj.items() if k not in ("token", "lease_token", "raw_token")}
    if isinstance(obj, list):
        return [sanitize(x) for x in obj]
    return obj


ev_sha = "sha256:" + hashlib.sha256(EVIDENCE_ABS.read_bytes()).hexdigest()
receipt = {
    "dispatch_id": DISPATCH_ID,
    "task_id": TASK_ID,
    "step_id": STEP_ID,
    "scope_role": SCOPE_ROLE,
    "request_id": REQUEST_ID,
    "report_request_id": REPORT_REQUEST_ID,
    "identity": {k: IDENTITY[k] for k in ("agent_id", "agent_instance_id", "session_id", "model_id", "role")},
    "evidence_path": EVIDENCE_REL,
    "evidence_hash": ev_sha,
}
client = HttpDaemonRpcClient()
raw_token = ""
try:
    p0 = read_action()
    receipt["projection_before"] = pick(p0)
    assert p0["decision"] == "READY" and p0["action"] == "ADJUDICATE", f"recheck failed: {p0['decision']}/{p0['action']}"
    assert p0["lifecycle_status"] == "review" and p0["workflow_status"] == "adjudication_pending", p0.get("lifecycle_status")
    assert p0["review"]["state"] == "passed" and p0["review"]["verdict_id"] == VERDICT_ID and p0["review"]["findings_count"] == 2, p0["review"]
    assert p0["task_contract"]["hash"] == TC_HASH, p0["task_contract"]
    assert p0["authorization"]["acting_role"] == "adjudicator" and p0["authorization"]["lease_role"] == "reviewer", p0["authorization"]
    assert p0["inbound_handoff"]["handoff_event_id"] == "he-d315b132cbdb3345042c8a57" and p0["inbound_handoff"]["outcome"] == "reviewer_pass", p0["inbound_handoff"]
    assert p0["blocking_reasons"] == [] and p0["blocking_conditions"] == [], p0.get("blocking_reasons")
    print("RECHECK:", p0["lifecycle_status"], p0["workflow_status"], p0["decision"], p0["action"], "verdict=", VERDICT_ID, flush=True)

    lease = client.call("lease.acquire", {
        "task_id": TASK_ID,
        "role": SCOPE_ROLE,
        "ttl_seconds": 1800,
        "identity": IDENTITY,
        "request_id": "rq-T-1798334273140-ce92b12e-adj-lease-acquire-1",
    })
    raw_token = lease.get("token", "")
    assert raw_token, f"lease.acquire returned no token: {sorted(lease.keys())}"
    fencing = lease["fencing_counter"]
    receipt["lease_acquire"] = {k: lease.get(k) for k in ("lease_id", "role", "fencing_counter", "expires_at", "acquired_at", "status")}
    print("LEASE_ACQUIRE:", json.dumps(receipt["lease_acquire"], ensure_ascii=False), flush=True)

    reason = (
        "B5a 独立 Adjudicator 终审接受（dispatch DSP-B5A-20261226-04，全新独立五字段身份 wb-adj-b5a-ce92b12e-r1 / "
        "inst-wb-adj-b5a-ce92b12e-r1-20261226 / sess-wb-adj-b5a-ce92b12e-r1-20261226 / hy4.1-flash / adjudicator，只接本棒）。"
        "同版核心：Reviewer PASS verdict V-9a0672fbe912b7f70e918d40（findings=2，入站 he-d315b132cbdb3345042c8a57，"
        "snapshot 46215ce184c213c4），Task Contract TC-T-1798334273140-ce92b12e r1 sha256:ab8a734b6...4e52f，"
        "候选 C:/Users/wanpi/cw-build/b5a-ce92b12e-20261226-r1/callwarden 分支 candidate/b5a-t1798334273140-ce92b12e "
        "HEAD aaaa673e33e80383813d67f85badda0cc9864914（基线 020d8a49，status 干净，仅白名单 +53/-15，2512→2550 行，"
        "diff sha256 260d99c61cd74fa9d07e9f91e25493af49f617aeb91f8786c4ad171129c44425）。"
        "三棒证据逐项复算哈希且均为普通文件：Executor manifest 6bb601e5405235b4a4e2783ae20a7cd57473b83a4359ba4fe5250ed9843d58ad（20/20 产物）；"
        "Reviewer manifest 00783f2cd7cbe918471906acea7fd3f5ba4978b3226f4d24ee90a8c55ed679f0（18/18 产物）与评审报告 9447fea06c1f8f35ba4bfa202e8cbb436130789fa6d2ac383e7b8a5a201caac0；"
        "Tester manifest c6200f1e3729e42af55ad4cced8b1849a7bc8311da8d569e27e1cffed010311e（33/33 产物）与 AC-B5a.md a45975b9fb1e652ad3813c8192be1967674758e57546ef09699ee7a8c40a3275。"
        "逐 AC 复核 AC-B5a-1..5 全 pass，Tester 六条件全 PASS（collected=2/required=2/executed_union=2，junit 零失败/零跳过/零漏跑，机生成逐名 completion_table.md，基线首败独立保留）。"
        "门禁：Progress 1/1 唯一步骤 #0 done、无 pending/blocked/未解决 failed、无子任务、blocking_reasons=[]、"
        "投影 READY/ADJUDICATE、lease_role=reviewer、证据无 raw lease token、五字段与 Executor/Reviewer 完全不同。"
        "保留 2 条非阻断后续事项（不阻止本卡交付）：F1 suggestion owner_route=planner，新增真实步骤存在性分支缺常驻单测，本卡禁改测试，建议另立补测卡；"
        "F2 info owner_route=executor，executor manifest post_manifest_receipts 写 *.json 而实际 *.result.json（INDEX 已列真实名，哈希无影响）。"
        "裁决证据：evidence/B5a/20261226-r1-adjudicator/adjudication_matrix.md。结论：ACCEPTED，转入受保护 apply/close。"
    )
    ho = client.call("task.handoff", {
        "task_id": TASK_ID,
        "from_role": "adjudicator",
        "outcome": "adjudicator_accepted",
        "next_role": "complete",
        "next_action": "adjudicate_current_verdict",
        "reason": reason,
        "independence_requirement": "not_applicable",
        "request_id": REQUEST_ID,
        "step_id": STEP_ID,
        "report_request_id": REPORT_REQUEST_ID,
        "evidence_path": EVIDENCE_REL,
        "evidence_hash": ev_sha,
        "identity": IDENTITY,
        "lease_token": raw_token,
        "fencing_counter": fencing,
    })
    receipt["handoff_response"] = sanitize(ho)
    print("HANDOFF:", json.dumps(receipt["handoff_response"], ensure_ascii=False)[:1200], flush=True)

    p1 = read_action()
    receipt["projection_after_handoff"] = pick(p1)
    print("PROJECTION_AFTER_HANDOFF:", json.dumps(receipt["projection_after_handoff"], ensure_ascii=False), flush=True)
except Exception as exc:  # noqa: BLE001
    receipt["error"] = {"type": type(exc).__name__, "message": str(exc)[:2000]}
    print("ERROR:", receipt["error"], flush=True)
finally:
    if raw_token:
        try:
            rel = client.call("lease.release", {
                "task_id": TASK_ID,
                "role": SCOPE_ROLE,
                "token": raw_token,
                "identity": IDENTITY,
                "request_id": "rq-T-1798334273140-ce92b12e-adj-lease-release-1",
            })
            receipt["lease_release"] = sanitize(rel)
            print("LEASE_RELEASE:", json.dumps(receipt["lease_release"], ensure_ascii=False), flush=True)
        except Exception as exc:  # noqa: BLE001
            receipt["lease_release_error"] = {"type": type(exc).__name__, "message": str(exc)[:1000]}
            print("RELEASE_ERROR:", receipt["lease_release_error"], flush=True)
        try:
            p2 = read_action()
            receipt["projection_final"] = pick(p2)
            print("PROJECTION_FINAL:", json.dumps(receipt["projection_final"], ensure_ascii=False), flush=True)
        except Exception as exc:  # noqa: BLE001
            receipt["projection_final_error"] = str(exc)[:500]

receipt["token_redaction"] = "raw lease token 仅本进程内存使用，未打印、未落盘、未写入 argv"
(EV / "a41_handoff_receipt.json").write_text(json.dumps(receipt, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
print("RECEIPT_WRITTEN:", str(EV / "a41_handoff_receipt.json"), flush=True)
sys.exit(0 if "error" not in receipt and "lease_release_error" not in receipt else 1)
