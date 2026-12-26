"""A5 executor_ready_for_review handoff + lease release for T-1798254669712-9c7367bc."""
import hashlib
import json
import os
import sys
from datetime import datetime, timezone
from pathlib import Path

sys.path.insert(0, r"C:\git_work")
from callwarden.server.daemon_client import HttpDaemonRpcClient  # noqa: E402

TASK_ID = "T-1798254669712-9c7367bc"
STEP_ID = "S-1798254737171-e8bebb68"
AGENT_ID = "wb-exec-t1798254-r1"
INSTANCE_ID = "inst-wb-exec-t1798254-r1-20261225"
SESSION_ID = "sess-wb-exec-t1798254-r1-20261225"
MODEL_ID = "sage-2.1-flash"
ROLE = "executor"
WORKSPACE_INSTANCE_ID = "4baea3ff12c2ea5c"
DECLARED_EVIDENCE = "evidence/A5/v1/manifest.json"
CANONICAL = Path(r"C:/git_work/callwarden")
ARCHIVE = CANONICAL / "evidence-archive" / TASK_ID / "v1"

IDENTITY = {
    "agent_id": AGENT_ID,
    "agent_instance_id": INSTANCE_ID,
    "session_id": SESSION_ID,
    "model_id": MODEL_ID,
    "role": ROLE,
    "client_id": "workbuddy-local",
    "provider": "workbuddy",
    "model_mode": "executor-implementer",
    "runtime_hash": "cw-executor-implementer-v1",
}


def sha256_file(p: Path) -> str:
    return hashlib.sha256(p.read_bytes()).hexdigest()


def main():
    client = HttpDaemonRpcClient()
    cred = json.loads(
        (Path(os.environ["USERPROFILE"]) / ".callwarden" / "role-sessions" / AGENT_ID / "credentials.bin")
        .read_text(encoding="utf-8")
    )
    token = cred["lease_token"]
    fencing = cred["fencing_counter"]

    report_receipt = json.loads((ARCHIVE / "30_report_receipt.json").read_text(encoding="utf-8"))
    report_request_id = report_receipt["request_id"]
    evidence_hash = sha256_file(CANONICAL / DECLARED_EVIDENCE)
    assert evidence_hash == report_receipt["evidence_hash"]

    handoff_req = "req-a5-t1798254-handoff-executor-ready-for-review"
    handoff = client.call("task.handoff", {
        "task_id": TASK_ID,
        "from_role": "executor",
        "outcome": "executor_ready_for_review",
        "next_role": "reviewer",
        "next_action": "review_a5_route_matrix_test_fix",
        "reason": (
            f"[{TASK_ID}] A5 修复完成，交独立 Reviewer：route_matrix 两条硬编码 248 测试替换为"
            "独立矩阵期望来源（test_coverage_matches_matrix / test_meta_tools_matches_matrix）。"
            "候选树 C:/git_work/cw-a5-t1798254669712（分支 candidate/a5-t1798254669712-9c7367bc，"
            "基线 05f1a7f6，commit 6e836db7926dcae383eaf9e871888b4a01fa55a6，仅 #[cfg(test)] 手写区 +181/−6，"
            "生成区+运行代码前 418 行逐字节同基线）。最终正向 5 passed/0 failed rc=0（专属 CARGO_TARGET_DIR "
            "冷构建）；基线红 3 passed/2 failed（258!=248）；负向注入漏项/重复/错误 RPC/同数异名四类全检出；"
            "gen --check 与 verify 七门禁全过。共享 target 陈旧产物事件已留痕（positive-run2 作废，"
            "incident-stale-artifact.json），候选树源未污染。证据 evidence/A5/v1/manifest.json"
            "（含代码 SHA/命令原始输出/正负例/diff.patch/回滚/脱敏回执）。"
            "仅交付隔离候选及证据：不合并/不推送/不部署/不作共享刷新。"
        ),
        "independence_requirement": "required",
        "request_id": handoff_req,
        "step_id": STEP_ID,
        "report_request_id": report_request_id,
        "evidence_path": DECLARED_EVIDENCE,
        "evidence_hash": evidence_hash,
        "lease_token": token,
        "fencing_counter": fencing,
        "identity": IDENTITY,
    })
    print("HANDOFF:", json.dumps({k: handoff.get(k) for k in (
        "status", "event_id", "request_id", "replayed", "outcome", "next_role")}, ensure_ascii=False), flush=True)

    proj_after_handoff = client.call("task.next_action", {
        "task_id": TASK_ID,
        "workspace_instance_id": WORKSPACE_INSTANCE_ID,
    })
    (ARCHIVE / "41_projection_after_handoff.json").write_text(
        json.dumps(proj_after_handoff, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    print("PROJ_AFTER_HANDOFF:", json.dumps({
        k: proj_after_handoff.get(k) for k in (
            "lifecycle_status", "workflow_status", "current_role", "next_role",
            "next_action", "decision", "action", "step_id", "blocking_reasons")
    }, ensure_ascii=False), flush=True)

    release = client.call("lease.release", {
        "task_id": TASK_ID,
        "role": "executor",
        "token": token,
        "identity": IDENTITY,
    })
    print("LEASE_RELEASE:", json.dumps(release, ensure_ascii=False, default=str)[:800], flush=True)

    proj_final = client.call("task.next_action", {
        "task_id": TASK_ID,
        "workspace_instance_id": WORKSPACE_INSTANCE_ID,
    })
    (ARCHIVE / "42_projection_after_release.json").write_text(
        json.dumps(proj_final, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    print("PROJ_FINAL:", json.dumps({
        k: proj_final.get(k) for k in (
            "lifecycle_status", "workflow_status", "current_role", "next_role",
            "next_action", "decision", "action", "step_id", "blocking_reasons", "review")
    }, ensure_ascii=False), flush=True)

    receipt = {
        "task_id": TASK_ID,
        "step_id": STEP_ID,
        "generated_at_utc": datetime.now(timezone.utc).isoformat(),
        "report_request_id": report_request_id,
        "handoff_request_id": handoff_req,
        "evidence_path": DECLARED_EVIDENCE,
        "evidence_hash": evidence_hash,
        "handoff_response": handoff,
        "lease_release_response": release,
    }
    (ARCHIVE / "40_handoff_release_receipt.json").write_text(
        json.dumps(receipt, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
