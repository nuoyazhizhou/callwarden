# -*- coding: utf-8 -*-
"""E03-T Executor handoff 补全驱动（D-E03T-EXEC-001；report 已落账，补正式交接）。

前情：60 号驱动 task.report 已成功落账（stdout 人类可读格式 report_request_id:
req-d25a6bb27b20，54_cli_report_raw.txt 存证），但 JSON 形解析未匹配导致 handoff
以 report_request_id=unavailable 提交，被 daemon 结构化拒绝（E_HANDOFF_REPORT_NOT_FOUND，
90_driver_error-run3.json 原件保全）。本驱动以真实 report_request_id 补合法缺失动作，
不重复 report、不重复 claim（R23 范式：先复读，仅补 handoff）。

raw lease token 仅驻本进程内存（纯 RPC，无 CLI argv 面）；回执脱敏。
"""
from __future__ import annotations

import hashlib
import json
import sys
import uuid
from datetime import datetime, timezone
from pathlib import Path

sys.path.insert(0, r"C:\git_work")
from callwarden.server.daemon_client import HttpDaemonRpcClient  # noqa: E402

TASK_ID = "T-1798498670419-0b603cdc"
STEP_ID = "S-1798498670430-0c09b924"
DISPATCH_ID = "D-E03T-EXEC-001"
ASSIGNMENT_ID = "A-fa0c2d34c776c4ea0cddc1b6"
AGENT_ID = "wb-exec-e03t-0b603cdc"
INSTANCE_ID = "inst-wb-exec-e03t-0b603cdc-20261229"
SESSION_ID = "sess-wb-exec-e03t-0b603cdc-20261229-54f3b64eab744f7a"
MODEL_ID = "aiwork-router:automodel"
ROLE = "executor"
LEASE_ROLE = "implementer"
WORKSPACE_INSTANCE_ID = "4baea3ff12c2ea5c"
CANONICAL = Path(r"C:/git_work/callwarden")
EV = CANONICAL / "evidence" / "E03" / "test-r1-e03t"
CAND = Path(r"C:/Users/wanpi/cw-build/e03t-T-1798498670419-0b603cdc/callwarden")
DELIVERY_COMMIT = "0fb0901f30541d0efd7c2e64cf2aed10a6351d08"
TARGET_FILE = "tests/test_task_entry_query.py"
REL_EVIDENCE = "evidence/E03/test-r1-e03t/manifest.json"
MANIFEST_SHA = "d146a095fab6399491929d42f5d162e82968c19ed974a5ee5574f9c406b759f5"
SNAPSHOT_ID = "c36514bcf72515e7"
REPORT_REQUEST_ID = "req-d25a6bb27b20"

IDENTITY = {
    "agent_id": AGENT_ID,
    "agent_instance_id": INSTANCE_ID,
    "session_id": SESSION_ID,
    "model_id": MODEL_ID,
    "role": ROLE,
    "client_id": "agentix-local",
    "provider": "agentix",
    "model_mode": "executor-e03t-query-tests",
    "runtime_hash": "cw-executor-e03t-0b603cdc-v1",
}
FIVE = ("agent_id", "agent_instance_id", "session_id", "model_id", "role")


def now_utc() -> str:
    return datetime.now(timezone.utc).isoformat()


def sha256_file(p: Path) -> str:
    return hashlib.sha256(p.read_bytes()).hexdigest()


def token_hash(tok: str) -> str:
    return "sha256:" + hashlib.sha256(tok.encode("utf-8")).hexdigest()


def sanitize(obj, tok: str):
    if isinstance(obj, dict):
        return {k: (token_hash(v) if k in ("token", "lease_token") and isinstance(v, str)
                    else sanitize(v, tok)) for k, v in obj.items()}
    if isinstance(obj, list):
        return [sanitize(v, tok) for v in obj]
    if isinstance(obj, str) and tok and tok in obj:
        return obj.replace(tok, "<redacted>")
    return obj


def wj(name, payload):
    for i in range(0, 9):
        candidate = EV / (name if i == 0 else name.replace(".json", f"-run{i}.json"))
        if not candidate.exists():
            candidate.write_text(json.dumps(payload, ensure_ascii=False, indent=1) + "\n",
                                 encoding="utf-8")
            return candidate.name
    raise RuntimeError("evidence slots exhausted for " + name)


def main() -> int:
    import subprocess

    client = HttpDaemonRpcClient()
    receipt = {
        "task_id": TASK_ID, "step_id": STEP_ID, "dispatch_id": DISPATCH_ID,
        "assignment_id": ASSIGNMENT_ID,
        "generated_at_utc": now_utc(),
        "identity": {k: IDENTITY[k] for k in FIVE},
        "raw_lease_token_in_evidence": False,
        "purpose": "handoff-only（report 已落账 req-d25a6bb27b20；不重复 report/claim）",
    }
    tok = ""
    lease_id = ""
    rc = 0
    try:
        # ── 0. recheck：候选树 HEAD==交付 commit；report 落账投影 ─────────────
        r = subprocess.run(["git", "rev-parse", "HEAD"], cwd=str(CAND),
                           capture_output=True, text=True, timeout=60)
        head = (r.stdout or "").strip()
        if head != DELIVERY_COMMIT:
            raise RuntimeError("candidate HEAD != delivery commit: %s" % head)
        r2 = subprocess.run(["git", "status", "--porcelain"], cwd=str(CAND),
                            capture_output=True, text=True, timeout=60)
        if (r2.stdout or "").strip():
            raise RuntimeError("candidate tree dirty after commit: %s"
                               % r2.stdout[:300])
        receipt["recheck"] = {"cand_head": head, "cand_clean": True}
        proj = client.call("task.next_action", {
            "task_id": TASK_ID, "workspace_instance_id": WORKSPACE_INSTANCE_ID})
        wj("62_projection_before_handoff_retry.json", proj)
        receipt["projection_before"] = {k: proj.get(k) for k in (
            "lifecycle_status", "workflow_status", "current_role", "decision",
            "action", "next_action", "step_id")}
        print("PROJECTION_BEFORE:", json.dumps(receipt["projection_before"],
                                               ensure_ascii=False), flush=True)
        if proj.get("lifecycle_status") not in ("in_progress", "review"):
            raise RuntimeError("unexpected lifecycle: %s"
                               % proj.get("lifecycle_status"))

        # ── 1. register（幂等）+ lease.acquire ───────────────────────────────
        reg = client.call("agent.register", {
            "agent_id": AGENT_ID,
            "agent_name": "E03-T cw-task-query behavior-test executor (handoff only)",
            "capabilities": ["cw-executor-e03t-query-tests"],
            "identity": IDENTITY,
        })
        receipt["register"] = {k: reg.get(k) for k in FIVE + ("status",)}
        print("REGISTER:", json.dumps(receipt["register"], ensure_ascii=False), flush=True)
        try:
            lease = client.call("lease.acquire", {
                "task_id": TASK_ID, "role": LEASE_ROLE, "ttl_seconds": 3600,
                "identity": IDENTITY})
        except Exception as exc:  # noqa: BLE001
            receipt["lease_implementer_error"] = {
                "type": type(exc).__name__, "message": sanitize(str(exc), "")[:400]}
            lease = client.call("lease.acquire", {
                "task_id": TASK_ID, "role": "executor", "ttl_seconds": 3600,
                "identity": IDENTITY})
        tok = lease.get("token") or lease.get("lease_token") or ""
        if not tok:
            raise RuntimeError("lease.acquire no token keys=%s" % sorted(lease.keys()))
        fencing = lease.get("fencing_counter")
        lease_id = lease.get("lease_id") or ""
        receipt["lease_acquire"] = {"lease_id": lease_id, "role": lease.get("role"),
                                    "fencing_counter": fencing,
                                    "status": "acquired", "token_hash": token_hash(tok)}
        wj("63_lease_acquire_handoff.json", receipt["lease_acquire"])
        print("LEASE_ACQUIRED:", lease_id, "fencing", fencing, flush=True)

        # ── 2. RPC task.handoff（真实 report_request_id）──────────────────────
        handoff_req = "req-e03t-0b603cdc-executor-ready-for-review-" + uuid.uuid4().hex[:12]
        handoff = client.call("task.handoff", {
            "task_id": TASK_ID, "from_role": ROLE,
            "outcome": "executor_ready_for_review", "next_role": "reviewer",
            "next_action": "review_executor_evidence",
            "reason": "E03-T 交付：候选树 0fb0901f 新增 tests/test_task_entry_query.py"
                      "（11 用例，Q01-Q05 全锚定 + 零治理写 AST/清单双断言 + Q03b/Q02b 负例），"
                      "完整复验 46 passed 1 skipped 与 E01 先例基线一致；collect 11==实跑==树外"
                      "双跑 junit，classname=tests.test_task_entry_query 合规；report 已落账"
                      "（snapshot c36514bcf72515e7、manifest d146a095…95f5）。54 号回执曾在 "
                      "argv 落盘 raw lease token，已脱敏并留痕（58_redaction_event.json），"
                      "对应租约已 released 失效。",
            "independence_requirement": "required",
            "request_id": handoff_req,
            "step_id": STEP_ID,
            "report_request_id": REPORT_REQUEST_ID,
            "evidence_path": REL_EVIDENCE,
            "evidence_hash": MANIFEST_SHA,
            "identity": IDENTITY,
            "lease_token": tok, "fencing_counter": fencing,
        })
        receipt["handoff"] = sanitize(handoff, tok)
        wj("64_handoff_receipt_retry.json", {
            "task_id": TASK_ID, "step_id": STEP_ID,
            "request_id": handoff_req,
            "outcome": "executor_ready_for_review",
            "independence_requirement": "required",
            "report_request_id": REPORT_REQUEST_ID,
            "snapshot_id": SNAPSHOT_ID,
            "evidence_path": REL_EVIDENCE, "evidence_hash": MANIFEST_SHA,
            "response": {k: handoff.get(k) for k in (
                "task_id", "status", "event_id", "request_id", "replayed",
                "remediation_step_id", "completed_assignment_ids", "assignment_id")},
        })
        print("HANDOFF_OK:", handoff.get("event_id"), handoff.get("status"),
              flush=True)

        # ── 3. 投影复读（应转 review_pending）────────────────────────────────
        proj2 = client.call("task.next_action", {
            "task_id": TASK_ID, "workspace_instance_id": WORKSPACE_INSTANCE_ID})
        wj("65_projection_after_handoff.json", proj2)
        print("PROJECTION_AFTER:", json.dumps({k: proj2.get(k) for k in (
            "lifecycle_status", "workflow_status", "current_role", "next_role",
            "decision", "action", "review")}, ensure_ascii=False), flush=True)
        return 0
    except Exception as exc:  # noqa: BLE001
        receipt["error"] = {"type": type(exc).__name__,
                            "message": sanitize(str(exc), tok)[:1500]}
        wj("90_driver_error.json", receipt)
        print("DRIVER_ERROR:", json.dumps(receipt["error"], ensure_ascii=False),
              flush=True)
        rc = 1
    finally:
        if tok:
            try:
                rel = client.call("lease.release", {
                    "task_id": TASK_ID, "role": LEASE_ROLE,
                    "token": tok, "identity": IDENTITY})
                wj("66_lease_release_receipt_handoff.json", {
                    "task_id": TASK_ID, "lease_id": rel.get("lease_id") or lease_id,
                    "role": rel.get("role"), "fencing_counter": rel.get("fencing_counter"),
                    "status": rel.get("status"), "released_at": rel.get("released_at"),
                    "token_hash": token_hash(tok)})
                print("LEASE_RELEASED:", lease_id, flush=True)
            except Exception as exc:  # noqa: BLE001
                wj("66_lease_release_error.json", {
                    "error": {"type": type(exc).__name__,
                              "message": sanitize(str(exc), tok)[:600]},
                    "lease_id": lease_id})
                print("LEASE_RELEASE_ERROR:", type(exc).__name__, flush=True)
                rc = 1
        receipt["released"] = bool(tok)
        wj("79_final_driver_receipt.json", receipt)
    return rc


if __name__ == "__main__":
    raise SystemExit(main())
