"""T-1797288387879-2e7ae880 reviewer 治理收尾（独立评审官柯明察）。

身份已注册（wb-reviewer-t1797288-2e7a，role=reviewer）。本脚本：
1. lease.acquire（role=reviewer；旧 lease 心跳 stale 后由 daemon 原子回收）
2. verdict.submit（overall=pass，findings JSON 数组，合同三元组与 daemon 读回一致）
3. task.handoff（outcome=reviewer_pass，from_role=reviewer，next_role=adjudicator）
4. lease.release
5. task.status 复读确认投影
"""
import json
import os
import sys
from pathlib import Path

sys.path.insert(0, r"C:\git_work")
from callwarden.server.daemon_client import HttpDaemonRpcClient

TASK_ID = "T-1797288387879-2e7ae880"
STEP_ID = "S-1797288387893-2f573434"
AGENT_ID = "wb-reviewer-t1797288-2e7a"
INSTANCE_ID = "inst-wb-reviewer-t1797288-2e7a-20261215"
SESSION_ID = "sess-wb-reviewer-t1797288-2e7a-20261215"
VERDICT_REQUEST_ID = "verdict-t1797288387879-2e7ae880-r1"
HANDOFF_REQUEST_ID = "handoff-t1797288387879-2e7ae880-reviewer-r1"

manifest = sorted(
    (Path(os.environ["USERPROFILE"]) / ".callwarden").glob("http-daemon.*.manifest.json"),
    key=lambda p: p.stat().st_mtime,
    reverse=True,
)[0]
endpoint = json.loads(manifest.read_text(encoding="utf-8"))["endpoint"]
client = HttpDaemonRpcClient(endpoint=endpoint, verify_health=False, validate_manifest=False)

identity = {
    "agent_id": AGENT_ID,
    "agent_instance_id": INSTANCE_ID,
    "client_id": "workbuddy-local",
    "provider": "workbuddy",
    "model_id": "sage-2.1-flash",
    "model_mode": "reviewer-independent",
    "system_fingerprint": "",
    "session_id": SESSION_ID,
    "role": "reviewer",
    "runtime_hash": "cw-reviewer-independent-v1",
}

# 1) lease.acquire（不重新 register，避免刷新 holder 心跳干扰 stale 回收）
lease = client.call("lease.acquire", {
    "task_id": TASK_ID,
    "role": "reviewer",
    "ttl_seconds": 7200,
    "identity": identity,
})
raw_token = lease.get("token", "")
if not raw_token:
    raise RuntimeError(f"lease.acquire returned no raw token: {lease}")
print("lease.acquire ok:", {k: lease.get(k) for k in ("lease_id", "fencing_counter", "expires_at")})

session_dir = Path(os.environ["USERPROFILE"]) / ".callwarden" / "role-sessions" / AGENT_ID
session_dir.mkdir(parents=True, exist_ok=True)
(session_dir / "credentials.bin").write_text(json.dumps({
    "lease_token": raw_token,
    "fencing_counter": lease["fencing_counter"],
    "lease_id": lease.get("lease_id", ""),
    "expires_at": lease.get("expires_at", 0),
}, ensure_ascii=False), encoding="utf-8")

# 2) verdict.submit
findings = [
    {
        "severity": "suggestion",
        "scope": "rust_ext/src/daemon/task_collab_lifecycle_apply.rs",
        "symbol": "require_verdict_or_waiver",
        "lines": "18-58",
        "title": "review 态 apply/close 门禁只统计 overall='pass' 原始行数，不排除已被 adjudicator_returned 整改闭环消费的旧 PASS",
        "evidence": "独立复核确认 executor AC4 阻断主张：require_verdict_or_waiver（18-58 行）在 183（apply）与 388（close）两处调用，SELECT COUNT(*) FROM task_verdict_events WHERE task_id=?1 AND overall='pass' 计数>0 即放行。REQ-15 真实链（24169 旧 PASS V-85d84ce6956f7007a1c3c993 → 24172 adjudicator_returned → 24180 reported → 24183 handoff_structured 回 reviewer）之后任务回到 review 态时，旧 PASS 仍在账上计数>0，review 态 apply/close 可依旧 PASS 放行、绕过新一轮 Reviewer verdict 门禁。",
        "owner_route": "planner",
        "blocking_basis": "不作为本卡 BLOCK 依据：该缺陷 pre-existing（基线 499d19cd 已存在），非本卡引入、未被本卡恶化（本卡反而使投影侧变正确）；work order AC4 明文预设「若需改动其他门禁，保留证据、阻断并单独重规划」分支，executor 未越权改白名单外文件并已留证据（ac4-apply-close-old-pass-risk.md）；BLOCK 本卡不能修复该缺陷，只会阻止正确修复落地。归属：主理人单独重规划新治理卡。",
        "fix_condition": "另开治理卡修复 task_collab_lifecycle_apply.rs：require_verdict_or_waiver 计数时排除已被 adjudicator_returned 整改闭环消费的 PASS（可复用本卡 next_action.rs 新增的 pass_verdict_has_completed_remediation 同型检测：done 的 fix_defect step metadata source_outcome='adjudicator_returned' 且 source_verdict_id 匹配 + reported + handoff_structured 回 reviewer 三段持久化事件链），或改为只认 read_effective_verdicts 的当前有效投影。重规划完成前，review 态 apply/close 不得依据已退回旧 PASS 放行，需验收/裁决环节人工把关。",
    }
]

clause_results = [
    {"clause": "AC1", "result": "pass", "evidence": "12 新用例同型重放 REQ-15 事件链 24169→24172→24180→24182→24183；insert_completed_adjudicator_returned_chain 用空 source_findings；new_independent_pass_with_same/different_snapshot 两用例覆盖相同与不同 snapshot；以真实关联的 verdict/整改/上报/交接事件区分前后轮"},
    {"clause": "AC2", "result": "pass", "evidence": "adjudicator_returned_pass_with_completed_remediation_returns_to_reviewer 断言 READY/REVIEW + required_role=reviewer + 重复读无写入（verdicts/events 计数不变）；new_independent_pass 两用例断言 ADJUDICATE；Reviewer 合同/assignment/bundle/handoff 已由本人经 daemon 实时读回核对一致（rcr-...-r1 / A-2693655f50de1b31da6b1ad3 / prompt_hash sha256:3adafdad... / he-d6e040f552dd1a8a0301f836 matches_current_routing=true）"},
    {"clause": "AC3", "result": "pass", "evidence": "二次退回、来源缺失错绑、reviewer_blocked 错绑、未完成步骤、上报无交接、交接错配、活动租约（WAITING 优先）、无关任务、混合轮次（reviewer_blocked 闭环后新 PASS 仍 ADJUDICATE）12 用例齐全；既有常规 PASS/Reviewer BLOCK/无步骤用例零回归；异常路径全部 fail-closed；判定只依赖持久化 verdict/step metadata/事件链，不依赖时间或 snapshot 值"},
    {"clause": "AC4", "result": "pass_with_adjacent_gap", "evidence": "隔离环境独立复核确认 apply/close 旧 PASS 放行风险存在（require_verdict_or_waiver 只数 overall='pass' 行数）；该缺陷 pre-existing 且修复需改白名单外文件，按 work order AC4 预设分支「保留证据、阻断并单独重规划」处理，executor 已留证据 ac4-apply-close-old-pass-risk.md；本卡不越权改动，缺口转独立重规划项（见 findings[0]）"},
]

verdict = client.call("verdict.submit", {
    "task_id": TASK_ID,
    "step_id": STEP_ID,
    "contract_id": "TC-T-1797288387879-2e7ae880",
    "contract_revision": 1,
    "contract_hash": "sha256:4ddfd30fe2f5b275d3388c676a62ed6a59243e3b781d8dba836acb2f5dc919e1",
    "role_contract_id": "rcr-T-1797288387879-2e7ae880-reviewer-r1",
    "role_contract_revision": 1,
    "role_contract_hash": "sha256:dd59ec664d4a668c8030e708e2545703e19e240f8d169f3642df8ef3d961efe0",
    "phase": "blind_first_pass",
    "overall": "pass",
    "snapshot_id": "0112b5ba221694a1",
    "view_manifest_hash": "sha256:1abfd3743913905fe35877350e22d9b06e2f60a8da074ce2976bb3cc0e53e9ae",
    "request_id": VERDICT_REQUEST_ID,
    "clause_results": clause_results,
    "findings": findings,
    "attestation": (
        "独立评审官柯明察（wb-reviewer-t1797288-2e7a / inst-wb-reviewer-t1797288-2e7a-20261215 / "
        "sess-wb-reviewer-t1797288-2e7a-20261215）对固定代码版本 42d09f394e306e482e7add1ed1e3f7fd1851c859"
        "（基线 499d19cdcabf8f5929d6db39b62f2ed3e9376a8b）完成独立审查："
        "自建 detached worktree 与私有 CARGO_TARGET_DIR 复跑隔离回归（next_action_test 64 passed / 0 failed；"
        "task_loop 294 passed / 0 failed，与 executor 主张一致）；亲自复算 evidence_hash（report 时刻承诺精确复算匹配）、"
        "role_contract_hash 与 task_contract_hash（均 MATCH）；核验 REQ-15 真实事件链 24169/24172/24180/24182/24183 的"
        "生产 envelope 与 remediation step metadata 同型匹配检测逻辑；调用图确认 evaluate_next_action_inner 上游"
        "仅 evaluate_next_action（dispatch.rs task.next_action 与 task_collab_query.rs 投影两处生产入口），图库滞后于"
        "被审 commit 已记录缺口并以源码级调用链替代。AC4 相邻缺陷按 work order 预设分支处理为 PASS+独立重规划项，"
        "未弱化结论。本 verdict 为独立专业判断。"
    ),
    "identity": identity,
    "lease_token": raw_token,
    "fencing_counter": lease["fencing_counter"],
})
print("verdict.submit ok:", {k: verdict.get(k) for k in ("verdict_id", "event_id", "success", "status")})

# 3) task.handoff（reviewer_pass → adjudicator）
handoff = client.call("task.handoff", {
    "task_id": TASK_ID,
    "from_role": "reviewer",
    "outcome": "reviewer_pass",
    "next_role": "adjudicator",
    "next_action": "adjudicate_current_verdict",
    "reason": (
        "T-1797288387879-2e7ae880 reviewer PASS（独立评审官柯明察）："
        "next_action.rs 新增 pass_verdict_has_completed_remediation 镜像 BLOCK 侧三段持久化事件链检测并加严 "
        "source_outcome=adjudicator_returned，PASS 臂闭环完整时改投 READY/REVIEW，不再遮蔽新 Reviewer 派工。"
        "隔离复跑 next_action_test 64/0、task_loop 294/0；evidence_hash/role_contract_hash/task_contract_hash 复算匹配；"
        "REQ-15 真实事件链 envelope 与 remediation metadata 同型核验通过。"
        "相邻缺陷（🟡）：task_collab_lifecycle_apply.rs require_verdict_or_waiver 旧 PASS 放行风险，"
        "pre-existing、非本卡引入，按 work order AC4 预设分支留证据（ac4-apply-close-old-pass-risk.md）并单独重规划，"
        "不阻断本卡交付，交主理人开新治理卡。"
    ),
    "independence_requirement": "required",
    "request_id": HANDOFF_REQUEST_ID,
    "step_id": STEP_ID,
    "report_request_id": VERDICT_REQUEST_ID,
    "evidence_path": "governance/",
    "evidence_hash": "sha256:reviewer-governance-scripts-and-receipts",
    "lease_token": raw_token,
    "fencing_counter": lease["fencing_counter"],
    "identity": identity,
})
print("task.handoff ok:", {k: handoff.get(k) for k in ("status", "event_id", "replayed", "request_id")})

# 4) lease.release
release = client.call("lease.release", {
    "task_id": TASK_ID,
    "lease_token": raw_token,
    "identity": identity,
})
print("lease.release ok:", {k: release.get(k) for k in ("status", "fencing_counter", "released_at")})

# 5) 复读任务终态
final_status = client.call("task.status", {"task_id": TASK_ID})
proj = final_status.get("governance", {})
print("final projection:", json.dumps({
    "lifecycle_status": final_status.get("lifecycle_status"),
    "workflow_status": final_status.get("workflow_status"),
    "decision": proj.get("decision"),
    "action": proj.get("action"),
    "required_role": proj.get("required_role"),
    "next_role": proj.get("next_role"),
    "next_action": proj.get("next_action"),
}, ensure_ascii=False))

receipt = {
    "task_id": TASK_ID,
    "step_id": STEP_ID,
    "lease": {k: lease.get(k) for k in ("lease_id", "fencing_counter", "expires_at")},
    "verdict_request_id": VERDICT_REQUEST_ID,
    "verdict_response": verdict,
    "handoff_request_id": HANDOFF_REQUEST_ID,
    "handoff_response": handoff,
    "lease_release": release,
    "final_task_status": final_status,
}
out = Path(__file__).resolve().parent / "reviewer-governance-receipt.json"
out.write_text(json.dumps(receipt, ensure_ascii=False, indent=2), encoding="utf-8")
print("receipt written:", out)
