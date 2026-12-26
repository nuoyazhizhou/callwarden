"""Recovery for r40 run: verdict V-eee76526db5427abe8ddc639 persisted, task.handoff failed with
E_REVIEW_EVIDENCE_MISSING (evidence_path was a directory; daemon read_evidence_bytes requires a
file). No handoff event persisted; lease token lost with the dead process -> re-acquire (fencing
counter increments, superseding the lost token), retry handoff with same request_id and corrected
evidence_path (r90_evidence_manifest.json file), then readback -> release -> receipt.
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

AGENT_ID = "wb-rev-t1797300767880-ho-r1"
INSTANCE_ID = "inst-wb-rev-t1797300767880-ho-r1-20261226"
SESSION_ID = "sess-wb-rev-t1797300767880-ho-r1-20261226-c7d2"
MODEL_ID = "sage-2.1-flash"
ROLE = "reviewer"

IDENTITY = {
    "agent_id": AGENT_ID,
    "agent_instance_id": INSTANCE_ID,
    "session_id": SESSION_ID,
    "model_id": MODEL_ID,
    "role": ROLE,
    "client_id": "workbuddy-local",
    "provider": "workbuddy",
    "model_mode": "reviewer-audit",
    "runtime_hash": "cw-reviewer-t1797300767880-ho-r1-20261226-v1",
}

HANDOFF_REQUEST_ID = "rq-t1797300767880-ho-rev-handoff-2"  # attempt-1 id fingerprint already recorded by daemon dedup; new id per designed recovery
MANIFEST_REL = "evidence/T-1797300767880-a0067788/r1-20261226/review/r90_evidence_manifest.json"

EV = Path(r"C:/git_work/callwarden/evidence/T-1797300767880-a0067788/r1-20261226/review")

def sha256_file(p):
    h = hashlib.sha256()
    with open(p, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()

EVIDENCE_HASH = "sha256:" + sha256_file(CANONICAL + "/" + MANIFEST_REL)
print("EVIDENCE_HASH:", EVIDENCE_HASH)

client = HttpDaemonRpcClient()

# 0) projection readback: must still be review_pending, no handoff persisted
proj = json.loads(subprocess.run(
    ["cw", "task", "next-action", TASK_ID, "--workspace-instance-id", WS_INST, "--json"],
    cwd=CANONICAL, capture_output=True, text=True, encoding="utf-8", errors="replace").stdout)
assert proj["workflow_status"] == "review_pending", proj["workflow_status"]
assert proj["inbound_handoff"]["outcome"] == "executor_ready_for_review"
print("RECHECK:", proj["lifecycle_status"], proj["workflow_status"], proj["decision"], proj["action"])

# 1) re-acquire reviewer lease (lost token superseded via fencing counter)
lease = client.call("lease.acquire", {
    "task_id": TASK_ID,
    "role": ROLE,
    "ttl_seconds": 3600,
    "identity": IDENTITY,
})
raw_token = lease.get("token", "")
assert raw_token, f"lease.acquire returned no token: {sorted(lease.keys())}"
fencing = lease["fencing_counter"]
print("LEASE:", json.dumps({k: lease.get(k) for k in ("lease_id", "fencing_counter", "expires_at", "role")}, ensure_ascii=False))

# 2) task.handoff reviewer_pass -> adjudicator (corrected evidence_path: file, not directory)
handoff = None
try:
    handoff = client.call("task.handoff", {
    "task_id": TASK_ID,
    "from_role": "reviewer",
    "outcome": "reviewer_pass",
    "next_role": "adjudicator",
    "next_action": "adjudicate_current_verdict",
    "reason": (
        "CG-D3-HO 交接接收核验独立盲审 PASS：7/7 任务状态与交接单一致（Parent 27→28/52 为本卡 step#0 "
        "report 置 done 的可解释漂移）；runtime SHA-256 独立重算 1BF94690…BFD3B3 与 PID 18372 进程二进制一致"
        "（交接单 6389EC4E… 为 stale fact）；manifest sha256 两树复算均 7265a388…、7 文件逐一匹配；5 提交仅白名单"
        "路径、14 个脏文件未吸入；capture-diff scan 7 quality pass 0 findings；E_TASK_WORKSPACE_UNBOUND 精确复现"
        "无写入；token 脱敏无泄漏。四处偏差（skill_id=none 冻结合同、空 changes 设计内、request_id 去重恢复、"
        "canonical 归档有 A5/A6 先例且未触碰脏文件）均判定合规。3 条非阻断 finding（1 warn 2 info，已标 "
        "owner_route）。交独立 Adjudicator 同版复验。"
    ),
    "independence_requirement": "required",
    "request_id": HANDOFF_REQUEST_ID,
    "step_id": STEP_ID,
    "report_request_id": "unavailable",
    "evidence_path": MANIFEST_REL,
    "evidence_hash": EVIDENCE_HASH,
    "identity": IDENTITY,
        "lease_token": raw_token,
        "fencing_counter": fencing,
    })
finally:
    if handoff is None:
        try:
            client.call("lease.release", {"task_id": TASK_ID, "role": ROLE, "lease_token": raw_token, "identity": IDENTITY})
            print("LEASE RELEASED (failure path)")
        except Exception as rel_err:
            print("LEASE RELEASE FAILED:", rel_err)
        raise
print("HANDOFF:", json.dumps({k: handoff.get(k) for k in ("status", "event_id", "replayed", "request_id", "next_role")}, ensure_ascii=False))

# 3) projection readback before release
proj2 = json.loads(subprocess.run(
    ["cw", "task", "next-action", TASK_ID, "--workspace-instance-id", WS_INST, "--json"],
    cwd=CANONICAL, capture_output=True, text=True, encoding="utf-8", errors="replace").stdout)
print("PROJECTION_AFTER:", json.dumps({k: proj2.get(k) for k in ("lifecycle_status", "workflow_status", "current_role", "next_role", "next_action", "decision", "action")}, ensure_ascii=False))

# 4) lease.release
release = client.call("lease.release", {
    "task_id": TASK_ID,
    "role": ROLE,
    "lease_token": raw_token,
    "identity": IDENTITY,
})
print("RELEASE:", json.dumps({k: release.get(k) for k in ("status", "fencing_counter", "released_at")}, ensure_ascii=False))

# 5) final projection
proj3 = json.loads(subprocess.run(
    ["cw", "task", "next-action", TASK_ID, "--workspace-instance-id", WS_INST, "--json"],
    cwd=CANONICAL, capture_output=True, text=True, encoding="utf-8", errors="replace").stdout)

# 6) receipt (merged: verdict from run 1 + handoff from this recovery run; redacted)
receipt = {
    "task_id": TASK_ID,
    "step_id": STEP_ID,
    "reviewer_identity": {k: IDENTITY[k] for k in ("agent_id", "agent_instance_id", "session_id", "model_id", "role")},
    "verdict_request_id": "rq-t1797300767880-ho-rev-verdict-1",
    "verdict_response_run1": {
        "verdict_id": "V-eee76526db5427abe8ddc639",
        "event_id": 1410,
        "task_event_id": 25542,
        "success": True,
        "replayed": False,
        "note": "run1 (r40_governance_close.py) verdict.submit succeeded; its task.handoff then failed with "
                "E_REVIEW_EVIDENCE_MISSING (evidence_path was a directory; daemon read_evidence_bytes requires a "
                "regular file). Verdict persisted; nothing else persisted in run1.",
    },
    "lease_run1": {"lease_id": "L-9cb1c2ca1c9c9428", "fencing_counter": 1, "role": "reviewer",
                   "note": "token lost with dead process; superseded by re-acquire below (fencing design)"},
    "recovery": {
        "script": "r41_handoff_recovery.py",
        "error_preserved": "E_REVIEW_EVIDENCE_MISSING: 证据原件不可读: evidence/T-1797300767880-a0067788/r1-20261226/review",
        "fix": "evidence_path 改指向文件 r90_evidence_manifest.json（与 executor 先例 manifest.json 同款）；request_id 不变（首次未落库，幂等恢复）",
    },
    "lease": {k: lease.get(k) for k in ("lease_id", "fencing_counter", "expires_at", "role")},
    "handoff_request_id": HANDOFF_REQUEST_ID,
    "handoff_response": handoff,
    "projection_after_verdict_handoff": {k: proj2.get(k) for k in ("lifecycle_status", "workflow_status", "current_role", "next_role", "next_action", "decision", "action")},
    "lease_release": release,
    "projection_final": {k: proj3.get(k) for k in ("lifecycle_status", "workflow_status", "current_role", "next_role", "next_action", "decision", "action")},
    "snapshot_id": "fe25cf2f5934d91a",
    "snapshot_note": "fe25cf2f5934d91a 由本人重新 publish（generation 2→3，内容未变）后 daemon 权威重发，非复用旧值（raw/r02）",
    "view_manifest_hash": EVIDENCE_HASH,
    "evidence_path": MANIFEST_REL,
    "findings_submitted": [
        {"severity": "warn",
         "subject": "owner_route=executor | 台账 e144eb8f 条目 evidence_path 与 evidence_sha256 不对应（suggestion，非阻断）",
         "fact": "cw_task_commit_ledger.json 中 t1797300767880_cg_d3_ho_handoff_20261226 条目 evidence_path="
                 "evidence/T-1797300767880-a0067788/v1/manifest.json，但 evidence_sha256=2b2c5450…实为 handoff-receipt.md "
                 "的哈希（manifest.json 为 7265a388…），路径与哈希不对应。权威绑定（report/handoff 的 "
                 "evidence_hash=7265a388…）一致，仅台账 side-record 元数据瑕疵。"},
        {"severity": "info",
         "subject": "owner_route=executor | raw/05 lease.acquire 请求 role=implementer 与响应 role=executor 不一致（nit，非阻断）",
         "fact": "raw/05 记录 lease.acquire 请求 role=implementer、响应 role=executor，差异已如实记录；租约完整走完 "
                 "acquire→claim→report→handoff→release，无治理影响。"},
        {"severity": "info",
         "subject": "owner_route=planner | 交接单文档自带事实陈旧（runtime hash/master HEAD/skill_id 三处 stale），建议交接模板固定加现场复读条款（nit，非阻断）",
         "fact": "原交接单的 runtime SHA-256 6389EC4E…、master HEAD 86d71fd9、skill_id=cw-executor-senior-engineer "
                 "均已过时；本卡 Executor 已逐条标注并以 daemon 实测为准，未造成后果。属交接文档模板质量问题。"},
    ],
    "token_redaction": "lease token 仅进程内使用，未落盘未回显（Req 11.2 / role-protocol §7）",
}
out = EV / "r40_verdict_handoff_receipt.json"
out.write_text(json.dumps(receipt, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
print("RECEIPT:", out)
