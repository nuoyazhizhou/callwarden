"""A7 Adjudicator r3 evidence manifest — hashes of this round's artifacts."""

import hashlib
import json
from pathlib import Path

EV = Path(r"C:/git_work/callwarden/evidence/A7/r3-20261226-adjudicator")
TASK_ID = "T-1798280087759-9ebb7489"

files = [
    "a10_recheck.py",
    "a10_recheck.json",
    "a11_pytest_run.log",
    "a30_register.py",
    "a30_register_receipt.json",
    "a41_adjudicator_handoff.py",
    "a41_handoff_receipt.json",
    "a50_apply_close.py",
    "a50_apply_close_receipt.json",
    "adjudication_matrix.md",
]

manifest = {
    "schema": "cw.evidence.manifest.v1",
    "task": {
        "task_id": TASK_ID,
        "step_id": "S-1798280240379-d6738288",
        "req": "REQ-01",
        "node": "A7",
        "ac": "AC-A7",
        "title": "A7 终审裁决（Adjudicator r3，apply/close 关单）",
        "action": "adjudicate",
        "dispatch_id": "DISP-A7-20261226-R1-ADJ1",
    },
    "identity": {
        "agent_id": "wb-adj-a7-r1",
        "agent_instance_id": "inst-wb-adj-a7-r1-20261226",
        "session_id": "sess-wb-adj-a7-r1-20261226-r1",
        "model_id": "custom-local:Xing4.1-Preview",
        "role": "adjudicator",
        "note": "独立于 Executor wb-exec-a7-r1 与 Reviewer wb-rev-a7-r2；lease token 不入盘",
    },
    "workspace": {
        "workspace_id": 1,
        "canonical_root": "C:/git_work/callwarden",
        "candidate_tree": "C:/git_work/cw-a7-iso/callwarden",
        "candidate_tree_kind": "只读复用（零写入，运行前后 porcelain 空）",
    },
    "versions": {
        "code_baseline": "020d8a49",
        "code_revision": "e7ec7bc6cf00311d7d3535dd1c2174ab4e546f84",
        "run_revision": "e7ec7bc6cf00311d7d3535dd1c2174ab4e546f84",
        "verdict_id": "V-de36b5a1569bf7e129f7b0f8",
    },
    "verification": {
        "independent_recheck": "a10_recheck.py：21 行逐名逐行 vs COMMAND_CATEGORIES 一致；cli_sum=87==声明==代码实测；workspace_database=7、identity=2、mcp_sum=258；八类负例全部 rejected（逐名绑定拦截，M1 同总数 cli_sum 仍 87）",
        "own_pytest_run": "a11_pytest_run.log：rc=0、46 dots 全过（同版同参）",
        "hash_recheck": "Tester r2 manifest 11 件 + Executor r1 manifest 4 件 artifacts_sha256 全部复算匹配",
        "candidate_tree": "HEAD=e7ec7bc6、porcelain 空、diff 仅 tests/test_architecture_doc.py +196 与治理台账追加",
    },
    "governance_events": {
        "handoff": {"event_id": 25699, "request_id": "rq-T-1798280087759-9ebb7489-adj-handoff-1", "outcome": "adjudicator_accepted", "handoff_event_id": "he-352af45745b2e96304e6507e"},
        "apply": {"status": "applied", "applied_at": 1798331945.7679524},
        "close": {"status": "closed", "closed_at": 1798331946.7181761},
        "final_projection": {"lifecycle_status": "closed", "workflow_status": "completed", "decision": "COMPLETE"},
        "leases": {
            "adjudicator_scope": {"lease_id": "L-4a06ed5865c22304", "fencing_counter": 1, "released": True},
            "reviewer_scope": {"lease_id": "L-c8037a821691380f", "fencing_counter": 2, "released": True},
        },
    },
    "artifacts_sha256": {},
}

for f in files:
    p = EV / f
    if p.exists():
        manifest["artifacts_sha256"][f] = hashlib.sha256(p.read_bytes()).hexdigest()

(EV / "manifest.json").write_text(json.dumps(manifest, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
print(json.dumps(manifest["artifacts_sha256"], ensure_ascii=False, indent=1))
