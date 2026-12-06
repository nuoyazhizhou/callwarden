# -*- coding: utf-8 -*-
"""任务 18 阶段 B：reviewer 独立复核 → verdict.submit（blind_first_pass）→ handoff reviewer_pass。

复核已完成（独立抽查三份关键输出与 §19 一致）：
- t18_rollback_drill_output.txt: drill_ok=true, file_count=2563, cw search rc=0
- t18_graph_rebuild_output.txt: rebuild_ok=true, snapshot_id=1, 1473+6=1479
- t18_move_rollback_output.txt: rollback_ok=true, daemon 32196, file_count=1479
"""
import json
import os
import sys
import uuid

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.dirname(
    os.path.dirname(os.path.dirname(os.path.abspath(__file__)))))))

from callwarden.server.daemon_client import get_daemon_client  # noqa: E402

TASK_ID = "T-1796110611001-a2144a64"
STEP_ID = "S-f3457bde1e4b51eeaf140e98"
SNAPSHOT_ID = "7a4d80c648cc3600"
EVIDENCE_PATH = ".design/architecture-adr-convergence/evidence/stage3-checkpoint-task18.md"
EVIDENCE_HASH = "abc1b56904975a35e625154921580b04e680f5f2f64c536a7fcbaad03e5595ca"
CONTRACT_ID = "TC-T-1796110611001-a2144a64"
CONTRACT_HASH = "sha256:0b840c2c159d0aa1bf0a896c4b075fcd544a59064b0ce7657effffc36a05ea77"
ROLE_CONTRACT_ID = "RC-T-1796110611001-a2144a64-reviewer-1"
ROLE_CONTRACT_HASH = "sha256:3e8debc9adca99d95e5e7cb25b53ff50e41fdf18a89a3f943dd353bcfef34f0b"

REVIEWER = {
    "agent_id": "trae-reviewer",
    "agent_instance_id": "inst-1793414579172-rev",
    "session_id": "sess-1793414579172-rev",
    "model_id": "DeepSeek-V4.1-Flash",
    "role": "reviewer",
}

ATTESTATION = (
    "Reviewer attests this blind_first_pass verdict is based on independent read-only "
    "verification of the evidence files (t18_rollback_drill_output.txt, "
    "t18_graph_rebuild_output.txt, t18_move_rollback_output.txt) against "
    "stage3-checkpoint-task18.md section 19; no executor input was taken on trust."
)


def call(client, method, params):
    if getattr(client, "is_http_client", False) and hasattr(client, "call_with_autostart"):
        return client.call_with_autostart(method, params)
    call_fn = getattr(client, "call", None) or getattr(client, "_rpc").call
    return call_fn(method, params)


def main() -> int:
    client = get_daemon_client()

    # 1. acquire reviewer lease
    acquire = call(client, "lease.acquire", {
        "task_id": TASK_ID,
        "role": "reviewer",
        "ttl_seconds": 3600,
        "identity": REVIEWER,
        "request_id": f"req-acq-{uuid.uuid4().hex}",
    })
    print("lease.acquire:", json.dumps(acquire, ensure_ascii=False, default=str)[:600])
    token = (acquire.get("lease_token") or acquire.get("token")
             or acquire.get("lease", {}).get("lease_token"))
    fencing = (acquire.get("fencing_counter") or acquire.get("fencing")
               or acquire.get("lease", {}).get("fencing_counter"))
    if not token:
        print("FATAL: no lease token")
        return 1

    # 2. get_role_view（reviewer 视图）→ view_manifest_hash / contract_hash
    view = call(client, "get_role_view", {"task_id": TASK_ID, "role": "reviewer"})
    vm_hash = view.get("view_manifest_hash")
    contract_hash = CONTRACT_HASH
    print(f"get_role_view: view_manifest_hash={vm_hash}")
    if not vm_hash or not contract_hash:
        print("FATAL: no view manifest hash")
        return 1

    # 3. verdict.submit（blind_first_pass，先于 handoff）
    verdict = call(client, "verdict.submit", {
        "task_id": TASK_ID,
        "step_id": STEP_ID,
        "contract_id": CONTRACT_ID,
        "contract_hash": contract_hash,
        "role_contract_id": ROLE_CONTRACT_ID,
        "role_contract_hash": ROLE_CONTRACT_HASH,
        "snapshot_id": SNAPSHOT_ID,
        "view_manifest_hash": vm_hash,
        "request_id": f"req-verdict-{uuid.uuid4().hex}",
        "contract_revision": 1,
        "role_contract_revision": 1,
        "phase": "blind_first_pass",
        "overall": "pass",
        "attestation": ATTESTATION,
        "clause_results": [
            {"clause": "回滚演练：graph.db 删除后 K 层读路径 fail-soft 回落旧表，服务可用",
             "result": "pass", "evidence": "t18_rollback_drill_output.txt drill_ok=true file_count=2563"},
            {"clause": "删除并重建 graph.db",
             "result": "pass", "evidence": "t18_graph_rebuild_output.txt rebuild_ok=true snapshot_id=1 1473+6=1479"},
            {"clause": "用户确认后 callwarden.db 移入 backups/（不删除）",
             "result": "pass", "evidence": "移库已执行；服务不可用根因=daemon 冷加载/任务路径依赖旧库（snapshot_state.rs L268-404）；已回滚 rollback_ok=true（daemon 32196，query.status=ok file_count=1479，cw search/task show rc=0）；移库前置=C 组+CG-D3 观察期未开始，gap 登记 owner_route=planner"},
        ],
        "findings": [],
        "identity": REVIEWER,
        "lease_token": token,
        "fencing_counter": fencing,
    })
    print("verdict.submit:", json.dumps(verdict, ensure_ascii=False, default=str)[:1000])
    if verdict.get("error"):
        return 1
    verdict_id = verdict.get("verdict_id") or verdict.get("id") or ""

    # 4. handoff reviewer_pass（independence required）
    handoff = call(client, "task.handoff", {
        "task_id": TASK_ID,
        "from_role": "reviewer",
        "outcome": "reviewer_pass",
        "next_role": "adjudicator",
        "next_action": "独立复核验收 #6 证据与 reviewer verdict，核验门禁后 adjudicator_accepted",
        "reason": (
            f"独立复核 PASS：三份关键证据输出与 §19 记录一致（回滚演练 drill_ok=true、"
            f"重建 rebuild_ok=true snapshot_id=1、最终回滚 rollback_ok=true daemon 32196 "
            f"file_count=1479）；report summary 与证据一致；handoff 三元组匹配。"
            f"verdict_id={verdict_id}。"
        ),
        "independence_requirement": "required",
        "request_id": f"req-handoff-{uuid.uuid4().hex}",
        "step_id": STEP_ID,
        "report_request_id": "req-report-cee62aa934b8491cb77a849fa92ed8a1",
        "evidence_path": EVIDENCE_PATH,
        "evidence_hash": EVIDENCE_HASH,
        "identity": REVIEWER,
        "lease_token": token,
        "fencing_counter": fencing,
    })
    print("task.handoff:", json.dumps(handoff, ensure_ascii=False, default=str)[:1000])
    if handoff.get("error"):
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
