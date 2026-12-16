"""T-1797288387879-2e7ae880 executor 正式交接 + 租约释放。

task.handoff(executor_ready_for_review) 证据三元组必须与最近一条 'reported'
事件完全一致（从 report-receipt.json 回读），随后 lease.release 释放 executor
租约并回读任务终态。
"""
import json
import os
import sys
from pathlib import Path

sys.path.insert(0, r"C:\git_work")
from callwarden.server.daemon_client import HttpDaemonRpcClient

TASK_ID = "T-1797288387879-2e7ae880"
STEP_ID = "S-1797288387893-2f573434"
AGENT_ID = "wb-executor-t1797288-2e7a"
INSTANCE_ID = "inst-wb-executor-t1797288-2e7a-20261214"
SESSION_ID = "sess-wb-executor-t1797288-2e7a-20261214"
REQUEST_ID = "handoff-t1797288387879-2e7ae880-r1"

manifest = sorted(
    (Path(os.environ["USERPROFILE"]) / ".callwarden").glob("http-daemon.*.manifest.json"),
    key=lambda p: p.stat().st_mtime,
    reverse=True,
)[0]
endpoint = json.loads(manifest.read_text(encoding="utf-8"))["endpoint"]
client = HttpDaemonRpcClient(endpoint=endpoint, verify_health=False, validate_manifest=False)

session_dir = Path(os.environ["USERPROFILE"]) / ".callwarden" / "role-sessions" / AGENT_ID
credentials = json.loads((session_dir / "credentials.bin").read_text(encoding="utf-8"))
report_receipt = json.loads(
    (Path(__file__).resolve().parent / "report-receipt.json").read_text(encoding="utf-8")
)

identity = {
    "agent_id": AGENT_ID,
    "agent_instance_id": INSTANCE_ID,
    "client_id": "workbuddy-local",
    "provider": "workbuddy",
    "model_id": "sage-2.1-flash",
    "model_mode": "executor-isolated",
    "system_fingerprint": "",
    "session_id": SESSION_ID,
    "role": "executor",
    "runtime_hash": "cw-executor-senior-engineer-v1",
}

reason = (
    "T-1797288387879-2e7ae880 executor 完成：evaluate_next_action_inner 旧 PASS "
    "被 adjudicator_returned 整改闭环消费后改投 READY/REVIEW，不再遮蔽新 Reviewer 派工。"
    "next_action.rs 新增 pass_verdict_has_completed_remediation（三段持久化事件链 + "
    "source_outcome=adjudicator_returned 加严）；next_action_test.rs 新增 12 用例覆盖 AC1-AC3。"
    "隔离验证 next_action_test 64 passed 0 failed、task_loop 294 passed 0 failed，"
    "白名单提交 42d09f394e306e482e7add1ed1e3f7fd1851c859（基线 499d19cd）。"
    "AC4 阻断项：task_collab_lifecycle_apply.rs require_verdict_or_waiver（18-58 行，"
    "调用点 183/388）仍会依据已被裁决退回的旧 PASS 放行 review 态 apply/close；"
    "该文件不在白名单，证据见 ac4-apply-close-old-pass-risk.md，请 Reviewer/Adjudicator "
    "裁定并单独重规划。"
)

handoff = client.call("task.handoff", {
    "task_id": TASK_ID,
    "from_role": "executor",
    "outcome": "executor_ready_for_review",
    "next_role": "reviewer",
    "next_action": "review_current_step",
    "reason": reason,
    "independence_requirement": "required",
    "request_id": REQUEST_ID,
    "step_id": STEP_ID,
    "report_request_id": report_receipt["report_request_id"],
    "evidence_path": report_receipt["evidence_path"],
    "evidence_hash": report_receipt["evidence_hash"],
    "lease_token": credentials["lease_token"],
    "fencing_counter": credentials["fencing_counter"],
    "identity": identity,
})

release = client.call("lease.release", {
    "task_id": TASK_ID,
    "lease_token": credentials["lease_token"],
    "identity": identity,
})

final_status = client.call("task.status", {"task_id": TASK_ID})

receipt = {
    "task_id": TASK_ID,
    "handoff_request_id": REQUEST_ID,
    "handoff_response": handoff,
    "lease_release": release,
    "final_task_status": final_status,
}
out = Path(__file__).resolve().parent / "handoff-receipt.json"
out.write_text(json.dumps(receipt, ensure_ascii=False, indent=2), encoding="utf-8")
print(json.dumps(receipt, ensure_ascii=False, indent=2))
