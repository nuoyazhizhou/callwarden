"""T-1797300767880-a0067788 reviewer final governance closure (wb-rev-t1797300767880-ho-r1):
mutation recheck -> lease.acquire -> verdict.submit(pass) -> task.handoff(reviewer_pass)
-> projection readback -> lease.release. Token never leaves process memory.
view_manifest_hash is computed at runtime from r90_evidence_manifest.json on disk.

dispatch: team-lead 2026-12-26, step S-1797300767903-a165c96c blind first pass.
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

VERDICT_REQUEST_ID = "rq-t1797300767880-ho-rev-verdict-1"
HANDOFF_REQUEST_ID = "rq-t1797300767880-ho-rev-handoff-1"

SNAPSHOT_ID = "fe25cf2f5934d91a"  # daemon re-issued at generation 3 (content-addressed, see r02)
TASK_CONTRACT_HASH = "sha256:06857044dabf6e00919ea17e8b172b95045db304cd805b9fb9ce5e8f7cc17193"
ROLE_CONTRACT_HASH = "sha256:3e8debc9adca99d95e5e7cb25b53ff50e41fdf18a89a3f943dd353bcfef34f0b"

EV = Path(r"C:/git_work/callwarden/evidence/T-1797300767880-a0067788/r1-20261226/review")
MANIFEST = EV / "r90_evidence_manifest.json"

def sha256_file(p):
    h = hashlib.sha256()
    with open(p, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()

VIEW_MANIFEST_HASH = "sha256:" + sha256_file(MANIFEST)
print("VIEW_MANIFEST_HASH:", VIEW_MANIFEST_HASH)

client = HttpDaemonRpcClient()

# 0) mutation recheck
proj = json.loads(subprocess.run(
    ["cw", "task", "next-action", TASK_ID, "--workspace-instance-id", WS_INST, "--json"],
    cwd=CANONICAL, capture_output=True, text=True, encoding="utf-8", errors="replace").stdout)
assert proj["decision"] == "READY" and proj["action"] == "REVIEW", f"mutation recheck failed: {proj['decision']}/{proj['action']}"
assert proj["task_contract"]["hash"] == TASK_CONTRACT_HASH, proj["task_contract"]
assert proj["role_contract"]["hash"] == ROLE_CONTRACT_HASH, proj["role_contract"]
assert proj["inbound_handoff"]["outcome"] == "executor_ready_for_review", proj["inbound_handoff"]
print("RECHECK:", proj["lifecycle_status"], proj["workflow_status"], proj["decision"], proj["action"])

# 1) lease.acquire (reviewer scope)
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

# 2) verdict.submit (pass, 3 non-blocking findings with owner_route in subject)
attestation = (
    "独立评审官柯明察 wb-rev-t1797300767880-ho-r1（inst-wb-rev-t1797300767880-ho-r1-20261226 / "
    "sess-wb-rev-t1797300767880-ho-r1-20261226-c7d2 / sage-2.1-flash）对 step S-1797300767903-a165c96c"
    "（handoff 接收核验）完成独立盲审，与 Executor（wb-exec-…-ho-r1）instance/session 完全不同。"
    "独立复算并全部吻合：①7 个交接任务状态逐行复读（DA 4/7 #4/#5 failed #6 pending；R4 0/5 #0 failed；"
    "SN-RD open 0/4；SN/FI closed completed；Parent in_progress；legacy 卡 E_TASK_BINDING_MISSING），"
    "Parent 27/52→28/52 漂移已定位为本卡 step#0 于 report 时置 done，非不一致；②runtime SHA-256 独立重算"
    "=1BF94690…BFD3B3（size 56653312，mtime 2026-12-25 03:09:46），PID 18372 进程即该二进制并监听 6374，"
    "交接单 6389EC4E… 确为 stale fact；③manifest sha256 两树各自复算均=7265a388…，7 个文件 sha256 逐一匹配；"
    "④5 个提交（92ff279e/f3de50b3/51c5341e/e144eb8f/8890f85c）仅白名单路径（任务证据目录+台账），"
    "14 个 A1/A5/A6 等 untracked 脏文件原样未吸入，commit message 均内嵌 task_id；⑤raw 证据内部一致："
    "capture-diff scan 7 quality pass 0 findings、E_TASK_WORKSPACE_UNBOUND 原文复现且 GOVERNANCE_WRITE "
    "fail-closed 无写入、token 已脱敏无明文；⑥daemon 投影 review/review_pending READY/REVIEW，合同 hash "
    "与派工一致，inbound handoff he-a25ae7d1… executor_ready_for_review。四处偏差独立判定均合规："
    "skill_id 以 daemon 冻结合同 none 为准（06_contract_get）；空 changes 为 task_collab_lifecycle.rs "
    "设计内路径（!changes.is_empty() 才校验白名单，证据归属走 evidence_path/hash）；request_id 复用被 "
    "daemon 去重保护拒绝后换新 ID 属设计内恢复；canonical 归档未做实现、未吸脏文件，符合 AGENTS.md 规则 1 "
    "与 A5/A6 先例。3 条非阻断 finding（1 warn 2 info，均已标 owner_route）。本 verdict 为独立专业判断。"
)
findings = [
    {
        "severity": "warn",
        "subject": "owner_route=executor | 台账 e144eb8f 条目 evidence_path 与 evidence_sha256 不对应（suggestion，非阻断）",
        "fact": "cw_task_commit_ledger.json 中 t1797300767880_cg_d3_ho_handoff_20261226 条目 evidence_path="
                "evidence/T-1797300767880-a0067788/v1/manifest.json，但 evidence_sha256=2b2c5450…实为 handoff-receipt.md "
                "的哈希（manifest.json 为 7265a388…），路径与哈希不对应。权威绑定（report/handoff 的 "
                "evidence_hash=7265a388…）一致，仅台账 side-record 元数据瑕疵；不影响证据完整性，建议后续台账条目"
                "校验 path↔hash 对应。",
    },
    {
        "severity": "info",
        "subject": "owner_route=executor | raw/05 lease.acquire 请求 role=implementer 与响应 role=executor 不一致（nit，非阻断）",
        "fact": "raw/05_register_lease_claim_receipts.json 记录 lease.acquire 请求 role=implementer、响应 role=executor，"
                "差异已如实记录；租约完整走完 acquire→claim→report→handoff→release（addendum lease_release role=executor "
                "fencing_counter=1），无治理影响。",
    },
    {
        "severity": "info",
        "subject": "owner_route=planner | 交接单文档自带事实陈旧（runtime hash/master HEAD/skill_id 三处 stale），建议交接模板固定加现场复读条款（nit，非阻断）",
        "fact": "原交接单（nuoyazhizhou-cg-d3-handoff-correction:…/cgd3-handoff-for-other-agent.md）的 runtime "
                "SHA-256 6389EC4E…、master HEAD 86d71fd9、任务说明 skill_id=cw-executor-senior-engineer 均已过时；"
                "本卡 Executor 已逐条标注并以 daemon 实测为准（1BF94690…、79d31a40、none），未造成后果。属交接文档"
                "模板质量问题，建议后续交接单固定附带『事实以 daemon 现场复读为准』条款。",
    },
]
verdict = client.call("verdict.submit", {
    "task_id": TASK_ID,
    "step_id": STEP_ID,
    "contract_id": "TC-T-1797300767880-a0067788",
    "contract_revision": 1,
    "contract_hash": TASK_CONTRACT_HASH,
    "role_contract_id": "rcl-T-1797300767880-a0067788-reviewer",
    "role_contract_revision": 1,
    "role_contract_hash": ROLE_CONTRACT_HASH,
    "phase": "blind_first_pass",
    "overall": "pass",
    "snapshot_id": SNAPSHOT_ID,
    "view_manifest_hash": VIEW_MANIFEST_HASH,
    "request_id": VERDICT_REQUEST_ID,
    "findings": findings,
    "attestation": attestation,
    "identity": IDENTITY,
    "lease_token": raw_token,
    "fencing_counter": fencing,
})
print("VERDICT:", json.dumps({k: verdict.get(k) for k in ("verdict_id", "event_id", "task_event_id", "success", "replayed")}, ensure_ascii=False))

# 3) task.handoff reviewer_pass -> adjudicator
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
    "evidence_path": "evidence/T-1797300767880-a0067788/r1-20261226/review",
    "evidence_hash": VIEW_MANIFEST_HASH,
    "identity": IDENTITY,
    "lease_token": raw_token,
    "fencing_counter": fencing,
})
print("HANDOFF:", json.dumps({k: handoff.get(k) for k in ("status", "event_id", "replayed", "request_id", "next_role")}, ensure_ascii=False))

# 4) projection readback before release
proj2 = json.loads(subprocess.run(
    ["cw", "task", "next-action", TASK_ID, "--workspace-instance-id", WS_INST, "--json"],
    cwd=CANONICAL, capture_output=True, text=True, encoding="utf-8", errors="replace").stdout)
print("PROJECTION_AFTER:", json.dumps({k: proj2.get(k) for k in ("lifecycle_status", "workflow_status", "current_role", "next_role", "next_action", "decision", "action")}, ensure_ascii=False))

# 5) lease.release
release = client.call("lease.release", {
    "task_id": TASK_ID,
    "role": ROLE,
    "lease_token": raw_token,
    "identity": IDENTITY,
})
print("RELEASE:", json.dumps({k: release.get(k) for k in ("status", "fencing_counter", "released_at")}, ensure_ascii=False))

proj3 = json.loads(subprocess.run(
    ["cw", "task", "next-action", TASK_ID, "--workspace-instance-id", WS_INST, "--json"],
    cwd=CANONICAL, capture_output=True, text=True, encoding="utf-8", errors="replace").stdout)

receipt = {
    "task_id": TASK_ID,
    "step_id": STEP_ID,
    "reviewer_identity": {k: IDENTITY[k] for k in ("agent_id", "agent_instance_id", "session_id", "model_id", "role")},
    "lease": {k: lease.get(k) for k in ("lease_id", "fencing_counter", "expires_at", "role")},
    "verdict_request_id": VERDICT_REQUEST_ID,
    "verdict_response": verdict,
    "handoff_request_id": HANDOFF_REQUEST_ID,
    "handoff_response": handoff,
    "projection_after_verdict_handoff": {k: proj2.get(k) for k in ("lifecycle_status", "workflow_status", "current_role", "next_role", "next_action", "decision", "action")},
    "lease_release": release,
    "projection_final": {k: proj3.get(k) for k in ("lifecycle_status", "workflow_status", "current_role", "next_role", "next_action", "decision", "action")},
    "snapshot_id": SNAPSHOT_ID,
    "snapshot_note": "fe25cf2f5934d91a 由本人重新 publish（generation 2→3，内容未变）后 daemon 权威重发，非复用旧值（raw/r02）",
    "view_manifest_hash": VIEW_MANIFEST_HASH,
    "findings_submitted": findings,
    "token_redaction": "lease token 仅进程内使用，未落盘未回显（Req 11.2 / role-protocol §7）",
}
out = EV / "r40_verdict_handoff_receipt.json"
out.write_text(json.dumps(receipt, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
print("RECEIPT:", out)
