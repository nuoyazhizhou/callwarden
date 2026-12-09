#!/usr/bin/env python3
"""CG-D1 Reviewer round-1 → reviewer_blocked handoff 提交脚本。

流程：
1. reviewer 租约已过期（expires_at=1796802107 < now），重新 acquire（fencing 升为 2）
2. task.handoff outcome=reviewer_blocked：
   - 引用最新 block verdict（verify 步骤 V-2ec7c22b1f53b95b03501090）
   - step_id 必须与 verdict.step_id 一致（E_REMEDIATION_VERDICT_STEP_MISMATCH）
   - identity 三元组必须与 verdict reviewer_identity 一致
     （E_REMEDIATION_VERDICT_IDENTITY_MISMATCH）
   - daemon 同事务追加 fix_defect step（pending + 绑定 executor role contract）、
     tasks.status 回 in_progress、executor assignment 入队
"""
from __future__ import annotations

import hashlib
import json
import sys

sys.path.insert(0, "C:/git_work")

from callwarden.server.daemon_client import HttpDaemonRpcClient  # noqa: E402

TASK_ID = "T-1796655786003-145dc7b4"

AGENT_ID = "reviewer-adr-s3"
AGENT_INSTANCE_ID = "reviewer-adr-s3-inst1"
MODEL_ID = "DeepSeek-V4.1-Flash"
ROLE = "reviewer"
SESSION_ID = "reviewer-adr-s3-inst1"

# 被 block 的 verify 步骤（最新 block verdict V-2ec7c22b… 的 step_id）
STEP_ID = "S-1796655786010-14cc5abc"
SOURCE_VERDICT_ID = "V-2ec7c22b1f53b95b03501090"

# 原 executor report provenance（cgd1-checkpoint.md report）
REPORT_REQUEST_ID = "req-346c3d78a400"
EVIDENCE_PATH = ".design/architecture-adr-convergence/evidence/cgd1-full-matrix-diff.md"
EVIDENCE_HASH = "7f0da47b3ca55d15eb3f6fcbfe72c147cf0a8c291715423a9ade3f3dc48aaefa"

REQUEST_ID = "handoff-cgd1-reviewer-blocked-20261209-1"


def identity() -> dict:
    return {
        "agent_id": AGENT_ID,
        "agent_instance_id": AGENT_INSTANCE_ID,
        "client_id": "reviewer-adr-s3",
        "provider": "trae",
        "model_id": MODEL_ID,
        "model_mode": "agent",
        "system_fingerprint": "trae",
        "session_id": SESSION_ID,
        "role": ROLE,
        "runtime_hash": "trae-cgd1-reviewer",
    }


def main() -> int:
    # 前置：确认证据文件未被改动
    actual = hashlib.sha256(open("C:/git_work/callwarden/" + EVIDENCE_PATH, "rb").read()).hexdigest()
    if actual != EVIDENCE_HASH:
        print(f"EVIDENCE_HASH_MISMATCH: {actual}")
        return 1

    rpc = HttpDaemonRpcClient()

    # 1. 重新 acquire 过期的 reviewer 租约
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
    token = acq["token"]
    fencing = acq["fencing_counter"]
    print(f"fencing_counter={fencing}")

    # 2. 提交 reviewer_blocked handoff
    reason = (
        "Reviewer round-1 盲审结论：C3 证据数字不可复现（finding R-CGD1-01）。"
        "冻结库两次独立重算一致：legacy symbols 432,325 行中 16-hex=405,310（93.75%）、"
        "64-hex=87（0.02%）、其他长度（11-15 字符）=26,928（6.23%）；K 侧 blob_symbols "
        "22,661 行全 64-hex。矩阵 JSON C3_identity 与真值一致（87/405,310），"
        "但 cgd1-full-matrix-diff.md §4.3 与 cgd1-attribution.md §1/§C3 转写为 "
        "64-hex=121,394（28.1%）/16-hex=310,931（71.9%），无法复现。"
        "归因结论方向不受影响（K 统一 sha256、legacy 多代格式约定差异），"
        "且 16-hex 占比 93.75% 使约定差异更显著。"
        "整改范围（minimal_fix）：仅改 2 个 md 的 C3 数字——"
        "cgd1-full-matrix-diff.md §4.3 表（L128）与 cgd1-attribution.md §1 表（L20）"
        "+ §C3（L97-98）：121,394→87、310,931→405,310、占比 28.1%/71.9%→0.02%/93.75%，"
        "并补其他长度 26,928（6.23%）。不改矩阵 JSON、不改代码。owner_route=executor。"
    )
    params = {
        "task_id": TASK_ID,
        "from_role": "reviewer",
        "outcome": "reviewer_blocked",
        "next_role": "executor",
        "next_action": "按 finding R-CGD1-01 minimal_fix 修正 2 个证据 md 的 C3 数字并重新提交证据",
        "reason": reason,
        "independence_requirement": "not_required",
        "request_id": REQUEST_ID,
        "step_id": STEP_ID,
        "report_request_id": REPORT_REQUEST_ID,
        "evidence_path": EVIDENCE_PATH,
        "evidence_hash": EVIDENCE_HASH,
        "lease_token": token,
        "fencing_counter": fencing,
        "identity": identity(),
    }
    try:
        resp = rpc.call("task.handoff", params)
    except Exception as exc:  # noqa: BLE001
        print(f"task.handoff EXC: {type(exc).__name__}: {exc}")
        return 1
    print("task.handoff ->", json.dumps(resp, ensure_ascii=False, indent=2))
    return 0 if resp.get("ok", True) else 1


if __name__ == "__main__":
    sys.exit(main())
