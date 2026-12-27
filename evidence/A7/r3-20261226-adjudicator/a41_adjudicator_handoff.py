"""A7 Adjudicator handoff (r3) — single controlled process, scope = adjudicator.

recheck -> lease.acquire(role=adjudicator, identity.role=adjudicator)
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

TASK_ID = "T-1798280087759-9ebb7489"
STEP_ID = "S-1798280240379-d6738288"
WS_INST = "4baea3ff12c2ea5c"
CANONICAL = r"C:/git_work/callwarden"
EV = Path(r"C:/git_work/callwarden/evidence/A7/r3-20261226-adjudicator")

IDENTITY = {
    "agent_id": "wb-adj-a7-r1",
    "agent_instance_id": "inst-wb-adj-a7-r1-20261226",
    "session_id": "sess-wb-adj-a7-r1-20261226-r1",
    "model_id": "custom-local:Xing4.1-Preview",
    "role": "adjudicator",
    "client_id": "workbuddy-local",
    "provider": "workbuddy",
    "model_mode": "adjudicator-final-adjudication",
    "runtime_hash": "cw-adjudicator-a7-r3-20261226-v1",
}

DISPATCH_ID = "DISP-A7-20261226-R1-ADJ1"
REQUEST_ID = "rq-T-1798280087759-9ebb7489-adj-handoff-1"
REPORT_REQUEST_ID = "unavailable"
EVIDENCE_REL = "evidence/A7/r3-20261226-adjudicator/adjudication_matrix.md"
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
raw_token = ""
try:
    p0 = read_action()
    receipt["projection_before"] = pick(p0)
    assert p0["decision"] == "READY" and p0["action"] == "ADJUDICATE", f"recheck failed: {p0['decision']}/{p0['action']}"
    assert p0["next_action"] == "adjudicate_current_verdict", p0["next_action"]
    assert p0["review"]["state"] == "passed" and p0["review"]["verdict_id"] == "V-de36b5a1569bf7e129f7b0f8" and p0["review"]["findings_count"] == 4, p0["review"]
    assert p0["authorization"]["lease_role"] == "reviewer" and p0["authorization"]["acting_role"] == "adjudicator", p0["authorization"]
    print("RECHECK:", p0["lifecycle_status"], p0["workflow_status"], p0["decision"], p0["action"], "step_id=", p0["step_id"], flush=True)

    lease = client.call("lease.acquire", {
        "task_id": TASK_ID,
        "role": SCOPE_ROLE,
        "ttl_seconds": 1800,
        "identity": IDENTITY,
        "request_id": "rq-T-1798280087759-9ebb7489-adj-lease-acquire-1",
    })
    raw_token = lease.get("token", "")
    assert raw_token, f"lease.acquire returned no token: {sorted(lease.keys())}"
    fencing = lease["fencing_counter"]
    receipt["lease_acquire"] = {k: lease.get(k) for k in ("lease_id", "role", "fencing_counter", "expires_at", "acquired_at", "status")}
    print("LEASE_ACQUIRE:", json.dumps(receipt["lease_acquire"], ensure_ascii=False), flush=True)

    reason = (
        "A7 独立 Adjudicator 终审接受（dispatch DISP-A7-20261226-R1-ADJ1，全新独立会话 r3）。"
        "同版复核结论：1) 候选树 C:/git_work/cw-a7-iso/callwarden detached HEAD e7ec7bc6cf00311d7d3535dd1c2174ab4e546f84，"
        "基线 020d8a49，git status --porcelain 为空；git diff 020d8a49..HEAD 仅 tests/test_architecture_doc.py +196 与 "
        "cw_task_commit_ledger.json 纯追加（治理台账非产品代码），与派工 scope 一致。2) 本棒自写 a10_recheck.py 独立解析 "
        "docs/architecture.md 主分类表 21 行，与 cli/categories.py COMMAND_CATEGORIES（按路径独立加载，唯一期望源）逐名逐行比对："
        "titles_match_in_order=true、cli_counts_match=true、cli_sum=87==声明==代码实测、workspace_database=7、identity=2、mcp_sum=258，"
        "positive_anchor_passed=true；八类负例内存突变（同总数错行/缺行/重复/未知分类/声明突变/非数字单元格/非数字 CLI/历史 85 表）"
        "全部 rejected 且拦截来源为逐名绑定，M1 同总数错行下 cli_sum 仍 87——证明按分类名逐名绑定、禁止总数或自身解析结果自证（合同第 3 条）。"
        "3) 本棒自跑同版同参 pytest tests/test_architecture_doc.py tests/test_category_source.py --import-mode=importlib "
        "-p no:cacheprovider -q：rc=0、46 dots 全过；运行前后候选树 porcelain 均空（零写入）。"
        "4) 哈希抽核：Tester r2 manifest 11 件 artifacts_sha256 全部复算匹配（junit c8cda712…、nodeid_table 1f679b86…、"
        "neg_json 4a633304… 等）；Executor r1 manifest 4 件匹配；AC-A7.md 与 manifest 在档。"
        "5) 门禁：Progress 1/1、唯一步骤 #0 done、无 pending/blocked/failed、无子任务、blocking_reasons=[]、"
        "verdict V-de36b5a1569bf7e129f7b0f8 同版 PASS findings=4、入站 handoff he-7cde5158b69a7863b885c341 "
        "(rq-handoff-T-1798280087759-9ebb7489-rev2-20261226-02, matches_current_routing=true)、"
        "合同 TC-T-1798280087759-9ebb7489 rev1 sha256:2803355d…0bdad 与 role contract rcr-…-adjudicator-r1 "
        "sha256:8cc2fe72…a435 现场一致。AC-A7 六条件逐条成立。裁决证据：evidence/A7/r3-20261226-adjudicator/adjudication_matrix.md。"
        "相邻非阻断（Reviewer 4 条建议，均不阻断交付）：junit 首败覆盖卫生已披露（r1 manifest 分版保留首败原件）；"
        "tests/test_architecture_doc.py:545 注释 85 漂移属 A6 遗留（owner_route=executor，backlog 后续卡）；锚点重复与冗余检查 nit 归 backlog。"
        "结论：ACCEPTED，转入受保护 apply/close。"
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
                "request_id": "rq-T-1798280087759-9ebb7489-adj-lease-release-1",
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
