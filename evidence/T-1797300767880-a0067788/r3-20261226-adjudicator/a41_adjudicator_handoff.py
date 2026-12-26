"""T-1797300767880-a0067788 adjudicator handoff (r3) — single controlled process,
scope = adjudicator.

mutation recheck -> lease.acquire(role=adjudicator, identity.role=adjudicator)
-> task.handoff(adjudicator_accepted / complete / not_applicable) -> projection readback
-> lease.release -> projection readback.

The raw lease token lives only in this process (never printed, never persisted).
"""

import hashlib
import json
import subprocess
import sys
from pathlib import Path

sys.path.insert(0, r"C:\git_work")
from callwarden.server.daemon_client import HttpDaemonRpcClient  # noqa: E402

TASK_ID = "T-1797300767880-a0067788"
STEP_ID = "S-1797300767903-a165c96c"
WS_INST = "4baea3ff12c2ea5c"
CANONICAL = r"C:/git_work/callwarden"
EV = Path(r"C:/git_work/callwarden/evidence/T-1797300767880-a0067788/r3-20261226-adjudicator")

IDENTITY = {
    "agent_id": "wb-adj-t1797300767880-ho-r1",
    "agent_instance_id": "inst-wb-adj-t1797300767880-ho-r1-20261226",
    "session_id": "sess-wb-adj-t1797300767880-ho-r1-20261226-25da",
    "model_id": "sage-2.1-flash",
    "role": "adjudicator",
    "client_id": "workbuddy-local",
    "provider": "workbuddy",
    "model_mode": "adjudicator-final-adjudication",
    "runtime_hash": "cw-adjudicator-t1797300767880-ho-r1-20261226-v1",
}

DISPATCH_ID = "DIS-T1797300767880-R3-20261226-ADJ"
REQUEST_ID = "rq-t1797300767880-ho-adj-handoff-1"
REPORT_REQUEST_ID = "req-t1797300767880-ho-report-683268d29915"
EVIDENCE_REL = "evidence/T-1797300767880-a0067788/r3-20261226-adjudicator/adjudication_matrix.md"
EVIDENCE_ABS = EV / "adjudication_matrix.md"
SCOPE_ROLE = "adjudicator"

PROJ_KEYS = (
    "lifecycle_status", "workflow_status", "current_role", "next_role", "next_action",
    "decision", "action", "required_role", "step_id", "review", "blocking_reasons",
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
    ih = p.get("inbound_handoff") or {}
    out["inbound_handoff"] = {k: ih.get(k) for k in ("handoff_event_id", "from_role", "target_role", "outcome", "request_id", "matches_current_routing")}
    return out


def sanitize(obj):
    """Drop any raw token fields defensively before persisting anything."""
    if isinstance(obj, dict):
        return {k: sanitize(v) for k, v in obj.items() if k not in ("token", "lease_token", "raw_token")}
    if isinstance(obj, list):
        return [sanitize(x) for x in obj]
    return obj


receipt = {
    "dispatch_id": DISPATCH_ID,
    "task_id": TASK_ID,
    "step_id": STEP_ID,
    "scope_role": SCOPE_ROLE,
    "request_id": REQUEST_ID,
    "report_request_id": REPORT_REQUEST_ID,
    "identity": {k: IDENTITY[k] for k in ("agent_id", "agent_instance_id", "session_id", "model_id", "role")},
    "evidence_path": EVIDENCE_REL,
    "evidence_sha256": "sha256:" + hashlib.sha256(EVIDENCE_ABS.read_bytes()).hexdigest(),
}
client = HttpDaemonRpcClient()
lease = None
raw_token = ""
try:
    p0 = read_action()
    receipt["projection_before"] = pick(p0)
    assert p0["decision"] == "READY" and p0["action"] == "ADJUDICATE", f"mutation recheck failed: {p0['decision']}/{p0['action']}"
    assert p0["next_action"] == "adjudicate_current_verdict", p0["next_action"]
    assert p0["review"]["state"] == "passed" and p0["review"]["verdict_id"] == "V-eee76526db5427abe8ddc639" and p0["review"]["findings_count"] == 3
    assert p0["authorization"]["lease_role"] == "reviewer" and p0["authorization"]["acting_role"] == "adjudicator"
    print("RECHECK:", p0["lifecycle_status"], p0["workflow_status"], p0["decision"], p0["action"], "step_id=", p0["step_id"], flush=True)

    lease = client.call("lease.acquire", {
        "task_id": TASK_ID,
        "role": SCOPE_ROLE,
        "ttl_seconds": 1800,
        "identity": IDENTITY,
        "request_id": "req-t1797300767880-adj-scope-acquire-1",
    })
    raw_token = lease.get("token", "")
    assert raw_token, f"lease.acquire returned no token: {sorted(lease.keys())}"
    fencing = lease["fencing_counter"]
    receipt["lease_acquire"] = {k: lease.get(k) for k in ("lease_id", "role", "fencing_counter", "expires_at", "acquired_at", "status")}
    print("LEASE_ACQUIRE:", json.dumps(receipt["lease_acquire"], ensure_ascii=False), flush=True)

    reason = (
        "CG-D3-HO 独立 Adjudicator 终审接受（dispatch DIS-T1797300767880-R3-20261226-ADJ，全新独立会话 r3，"
        "sess-wb-adj-t1797300767880-ho-r1-20261226-25da）。同版复核结论："
        "1) 投影复读：READY/ADJUDICATE、lifecycle=review / workflow=adjudication_pending、review.state=passed、"
        "verdict_id=V-eee76526db5427abe8ddc639、findings_count=3、authorization acting_role=adjudicator / lease_role=reviewer、"
        "task_contract TC-T-1797300767880-a0067788 rev1 sha256:06857044…17193、role contract rcr-…-adjudicator-r1 "
        "sha256:3a0004bb…b21b25（skill_id=none、prompt_template_id=cw.aprime.adjudicator.startup.v1）均与派工一致；"
        "inbound handoff he-fef5c71eb9c9a4934d212925（reviewer_pass、rq-t1797300767880-ho-rev-handoff-2、"
        "matches_current_routing=true）。"
        "2) 步骤门禁：唯一 step S-1797300767903-a165c96c done（Progress 1/1）、无 pending/blocked/failed 步骤、"
        "无子任务、blocking_conditions=[] / blocking_reasons=[]。"
        "3) 独立性：Executor/Reviewer/Adjudicator 三棒 instance+session 互不相同"
        "（exec inst-wb-exec-t1797300767880-ho-r1-20261226 / sess-…-h0a1；"
        "rev inst-wb-rev-t1797300767880-ho-r1-20261226 / sess-…-c7d2；"
        "adj inst-wb-adj-t1797300767880-ho-r1-20261226 / sess-…-25da），"
        "daemon task.events 15 条与证据文件交叉一致，本 adjudicator session 不出现在任何先前事件中。"
        "4) Reviewer 证据抽查（独立复算）：r40 回执与投影同版（verdict task_event_id=25542、handoff event 25544、"
        "request_id rq-t1797300767880-ho-rev-handoff-2、persisted=true）；r90_evidence_manifest.json 文件 sha256 复算="
        "87a1aff1204484fb5d7ce361b63abad011b16c4ae3240279d2313fe5887cfe01（= view_manifest_hash = handoff evidence_hash）"
        "且其 11 文件逐一匹配；canonical 提交 373aff41（12 文件）+ 30af7ca3（4 文件）git show 全部位于本卡 "
        "evidence/ 白名单内、0 越界；reviewer lease L-bbd471329d4c475b fencing=4 已 released（daemon lease.status 实时复读同值）。"
        "5) Executor 证据抽查（独立复算）：v1/manifest.json 文件 sha256 复算="
        "7265a388bb95a7e66bac6565f7789f451f4a49031a68cd2f8f4f3177b6d1862d（= daemon event 25541 evidence_hash）"
        "且其 7 文件逐一匹配；交付实质核对：7/7 交接任务状态与交接单一致、runtime SHA-256 实测 "
        "1BF94690…BFD3B3（交接单 6389EC4E… 为 stale fact，已标注）、DA capture-diff scan 7 quality pass 0 findings、"
        "R4v4 E_TASK_WORKSPACE_UNBOUND 精确复现无写入。"
        "6) 无在办租约：executor L-61eb8dcd39b87b60（fencing=1）与 reviewer L-bbd471329d4c475b（fencing=4）均 released，"
        "投影 blocking_conditions=[] 交叉印证。"
        "7) 3 条 findings 均判非阻断：① warn owner_route=executor 台账 e144eb8f 条目 evidence_sha256 误填 "
        "handoff-receipt.md 哈希——daemon 权威绑定（task_events 25541 evidence_path=manifest.json、evidence_hash=7265a388…"
        "与 manifest 实际复算一致）正确，仅台账 side-record 元数据瑕疵，证据链权威绑定不受影响；"
        "② info owner_route=executor raw/05 lease 请求 role=implementer 与响应 role=executor 不一致——已如实记录，"
        "daemon 权威事件（25533-25541）与 addendum lease_release 显示租约完整走完 acquire→claim→report→handoff→release "
        "且 role=executor，无治理影响；③ info owner_route=planner 交接单三处 stale fact（runtime hash/master HEAD/skill_id）"
        "——Executor 已逐条标注并以 daemon 实测为准（handoff-receipt.md §2 对照表 #8、补充 stale facts 节、"
        "raw/05 E_CONTRACT_SKILL_MISMATCH resolution），未造成后果，属交接模板改进建议。"
        "结论：ACCEPTED，转入受保护 apply/close。裁决证据："
        "evidence/T-1797300767880-a0067788/r3-20261226-adjudicator/adjudication_matrix.md"
        "（32 项机器断言全 PASS，见 raw/a08_independent_checks.json）。"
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
        "evidence_hash": receipt["evidence_sha256"],
        "identity": IDENTITY,
        "lease_token": raw_token,
        "fencing_counter": fencing,
    })
    receipt["handoff_response"] = sanitize(ho)
    print("HANDOFF:", json.dumps(receipt["handoff_response"], ensure_ascii=False)[:1200], flush=True)

    p1 = read_action()
    receipt["projection_after_handoff"] = pick(p1)
    print("PROJECTION_AFTER:", json.dumps(receipt["projection_after_handoff"], ensure_ascii=False), flush=True)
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
                "request_id": "req-t1797300767880-adj-scope-release-1",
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
