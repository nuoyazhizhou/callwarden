#!/usr/bin/env python3
"""CG-D1 Executor 修复轮：report fix_defect step + executor_ready_for_review handoff。

前置：commit 7c312a8 已完成（2 个证据 md C3 数字更正 + 2 个 reviewer 脚本）。
流程：
1. acquire executor 租约（executor-adr-s3 / executor-adr-s3-inst1 / DeepSeek-V4.1-Flash）
2. task.report fix_defect step S-628b14f5f474c8db499002b9（evidence=cgd1-attribution.md 新 hash，
   snapshot=c88b9e5751ca01f9）→ step done、任务回 review
3. task.handoff outcome=executor_ready_for_review（四元组与 report 精确一致，
   independence_requirement=required、required_new_instance=true）
"""
from __future__ import annotations

import hashlib
import json
import sys

sys.path.insert(0, "C:/git_work")

from callwarden.server.daemon_client import HttpDaemonRpcClient  # noqa: E402

TASK_ID = "T-1796655786003-145dc7b4"
FIX_STEP_ID = "S-628b14f5f474c8db499002b9"
SNAPSHOT_ID = "c88b9e5751ca01f9"
CODE_COMMIT = "7c312a8c463aad81fc158bb31de7a80dc65650d3"

AGENT_ID = "executor-adr-s3"
AGENT_INSTANCE_ID = "executor-adr-s3-inst1"
MODEL_ID = "DeepSeek-V4.1-Flash"
ROLE = "executor"
SESSION_ID = "executor-adr-s3-inst1"

EVIDENCE_PATH = ".design/architecture-adr-convergence/evidence/cgd1-attribution.md"
REPORT_REQUEST_ID = "req-cgd1-executor-fix-20261209-01"


def sha256_file(path: str) -> str:
    return hashlib.sha256(open(path, "rb").read()).hexdigest()


def identity() -> dict:
    return {
        "agent_id": AGENT_ID,
        "agent_instance_id": AGENT_INSTANCE_ID,
        "client_id": "executor-adr-s3",
        "provider": "trae",
        "model_id": MODEL_ID,
        "model_mode": "agent",
        "system_fingerprint": "trae",
        "session_id": SESSION_ID,
        "role": ROLE,
        "runtime_hash": "trae-cgd1-executor",
    }


def main() -> int:
    root = "C:/git_work/callwarden/"
    ev_hash = sha256_file(root + EVIDENCE_PATH)
    print("evidence_hash:", ev_hash)

    rpc = HttpDaemonRpcClient()

    acq = rpc.call("lease.acquire", {
        "task_id": TASK_ID,
        "role": ROLE,
        "identity": identity(),
        "ttl_seconds": 3600.0,
    })
    print("lease.acquire ->", json.dumps(acq, ensure_ascii=False))
    if not acq.get("token"):
        print("LEASE_ACQUIRE_FAILED")
        return 1
    token, fencing = acq["token"], acq["fencing_counter"]

    summary = (
        "fix_defect R-CGD1-01 已修复：按 reviewer minimal_fix 更正 2 个证据 md 的 C3 数字。"
        "cgd1-full-matrix-diff.md §4.3 表改为 64-hex=87（0.02%）/16-hex=405,310（93.75%）/"
        "其他长度=26,928（6.23%），并加审校修正说明；cgd1-attribution.md §1 表 L20 与 §C3 "
        "L97-98 同步更正（93.75% 16-hex / 87 64-hex / 26,928 其他）。数字与冻结库两次独立"
        "重算真值及矩阵 JSON C3_identity（87/405,310）一致；矩阵 JSON 与代码未改。"
        f"白名单提交 {CODE_COMMIT}（仅 2 个 md + 2 个 reviewer 脚本），"
        "未触 callwarden.db（M3 观察期零写入）。"
    )

    report = rpc.call("task.report", {
        "task_id": TASK_ID,
        "step_id": FIX_STEP_ID,
        "summary": summary,
        "evidence_path": EVIDENCE_PATH,
        "evidence_hash": ev_hash,
        "snapshot_id": SNAPSHOT_ID,
        "request_id": REPORT_REQUEST_ID,
        "identity": identity(),
    })
    print("task.report ->", json.dumps(report, ensure_ascii=False, indent=2))
    if report.get("error"):
        return 1

    handoff = rpc.call("task.handoff", {
        "task_id": TASK_ID,
        "from_role": "executor",
        "outcome": "executor_ready_for_review",
        "next_role": "reviewer",
        "next_action": "复核 fix_defect R-CGD1-01（2 个 md 的 C3 数字更正）与提交 7c312a8，出 round-2 verdict",
        "reason": (
            f"fix_defect step {FIX_STEP_ID} 完成：C3 证据数字已按冻结库真值更正"
            "（64-hex=87 / 16-hex=405,310 / 其他=26,928），提交 7c312a8 白名单 "
            "（2 个 md + 2 个 reviewer 脚本）。evidence=cgd1-attribution.md 新 hash，"
            "与 report req-cgd1-executor-fix-20261209-01 四元组一致。"
        ),
        "independence_requirement": "required",
        "required_new_instance": True,
        "request_id": "handoff-cgd1-executor-ready-20261209-1",
        "step_id": FIX_STEP_ID,
        "report_request_id": REPORT_REQUEST_ID,
        "evidence_path": EVIDENCE_PATH,
        "evidence_hash": ev_hash,
        "lease_token": token,
        "fencing_counter": fencing,
        "identity": identity(),
    })
    print("task.handoff ->", json.dumps(handoff, ensure_ascii=False, indent=2))
    return 0


if __name__ == "__main__":
    sys.exit(main())
