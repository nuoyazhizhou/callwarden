# -*- coding: utf-8 -*-
"""任务 19.1 reviewer：领租约 → get_role_view → verdict.submit → reviewer_pass handoff。"""
import json
import os
import sys
import uuid

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.dirname(
    os.path.dirname(os.path.dirname(os.path.abspath(__file__)))))))

from callwarden.server.daemon_client import get_daemon_client  # noqa: E402

TASK_ID = "T-1796110677931-37641a54"
STEP_ID = "S-1796110677972-39d0c0a8"
SNAPSHOT_ID = "7a4d80c648cc3600"
CONTRACT_ID = "TC-T-1796110677931-37641a54"
CONTRACT_HASH = "sha256:62e6ecafe390e4c17161ff1e00f3f992126684f8aaa1678bcfc74b6dda8dda20"
ROLE_CONTRACT_ID = "rcl-T-1796110677931-37641a54-reviewer"
ROLE_CONTRACT_HASH = "sha256:3e8debc9adca99d95e5e7cb25b53ff50e41fdf18a89a3f943dd353bcfef34f0b"
REPORT_REQUEST_ID = "req-report-326ad6dac9be49389086003d34998baf"
EVIDENCE_PATH = ".design/architecture-adr-convergence/evidence/t19-reviewer-review.md"

IDENTITY = {
    "agent_id": "trae-reviewer",
    "agent_instance_id": "inst-1793414579172-rev",
    "session_id": "sess-1793414579172-rev",
    "model_id": "DeepSeek-V4.1-Flash",
    "role": "reviewer",
}


def call(client, method, params):
    if getattr(client, "is_http_client", False) and hasattr(client, "call_with_autostart"):
        return client.call_with_autostart(method, params)
    call_fn = getattr(client, "call", None) or getattr(client, "_rpc").call
    return call_fn(method, params)


def main() -> int:
    client = get_daemon_client()

    acquire = call(client, "lease.acquire", {
        "task_id": TASK_ID,
        "role": "reviewer",
        "ttl_seconds": 3600,
        "identity": IDENTITY,
        "request_id": f"req-acq-{uuid.uuid4().hex}",
    })
    token = acquire.get("token") or acquire.get("lease_token")
    fencing = acquire.get("fencing_counter")
    print("lease:", acquire.get("lease_id"), "fencing:", fencing)
    if not token:
        print("FATAL: no lease token")
        return 1

    view = call(client, "get_role_view", {"task_id": TASK_ID, "role": "reviewer"})
    view_hash = view.get("view_manifest_hash")
    print("view_manifest_hash:", view_hash)

    attestation = (
        "Reviewer attests this blind_first_pass verdict is based on independent read-only "
        "verification: git show b5385c9 --stat 确认交付范围（10 重命名+9 修改+1 新增）与 step 描述一致；"
        "grep rust_ext/src/daemon 无 crate::cli::{10 模块} 残留；目录核查 services/ 10+mod.rs、"
        "cli/ 剩 13 模块无残留；Reviewer 独立重跑 cargo test --lib 2818 passed/4 failed/1 ignored，"
        "4 失败与 CG-D1N/G6A/G6B/G6D 基线逐项同名，非本次引入。无 finding，盲审 PASS。"
        f"Evidence: {EVIDENCE_PATH}"
    )
    clause_results = [
        {"clause": "迁移 10 个 CLI 库模块到 daemon/services，行为不变", "result": "pass",
         "evidence": "git show：10 文件 100%/99% 相似重命名；无逻辑改动"},
        {"clause": "引用路径与模块声明同步更新（daemon 侧 24 处 + cli 内部 + bin）", "result": "pass",
         "evidence": "grep 0 残留；cw_daemon pki 4 处已改指；runtime.rs 2 处 pub(crate) 提升有注释"},
        {"clause": "cargo test 无新增失败（2818 passed / 4 既有基线失败）", "result": "pass",
         "evidence": "Reviewer 独立重跑 2818/4/1，4 失败与历史基线逐项同名"},
    ]

    verdict = call(client, "verdict.submit", {
        "task_id": TASK_ID,
        "step_id": STEP_ID,
        "contract_id": CONTRACT_ID,
        "contract_hash": CONTRACT_HASH,
        "role_contract_id": ROLE_CONTRACT_ID,
        "role_contract_hash": ROLE_CONTRACT_HASH,
        "snapshot_id": SNAPSHOT_ID,
        "view_manifest_hash": view_hash,
        "request_id": f"req-verdict-{uuid.uuid4().hex}",
        "contract_revision": 1,
        "role_contract_revision": 1,
        "phase": "blind_first_pass",
        "overall": "pass",
        "attestation": attestation,
        "clause_results": clause_results,
        "findings": [],
        "identity": IDENTITY,
        "lease_token": token,
        "fencing_counter": fencing,
    })
    print("verdict:", json.dumps(verdict, ensure_ascii=False, default=str)[:600])

    handoff = call(client, "task.handoff", {
        "task_id": TASK_ID,
        "from_role": "reviewer",
        "outcome": "reviewer_pass",
        "next_role": "adjudicator",
        "next_action": "adjudicate 19.1（门禁核验：step done、无越界、基线一致）后 apply/close",
        "reason": "Reviewer 独立复核 4 项全部通过：提交范围一致、daemon 侧 0 残留、目录无残留、"
                  "独立重跑 2818/4/1 与既有基线逐项同名。无 finding。",
        "independence_requirement": "required",
        "request_id": f"req-handoff-{uuid.uuid4().hex}",
        "report_request_id": REPORT_REQUEST_ID,
        "step_id": STEP_ID,
        "evidence_path": EVIDENCE_PATH,
        "identity": IDENTITY,
        "lease_token": token,
        "fencing_counter": fencing,
    })
    print("handoff:", json.dumps(handoff, ensure_ascii=False, default=str)[:600])
    return 0


if __name__ == "__main__":
    sys.exit(main())
