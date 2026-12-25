"""Reviewer blind_first_pass verdict submission for T-1797982714322-159889d8.

All lease credentials stay in process memory only; nothing token-bearing is
written to disk or stdout. Acquire -> submit -> re-query -> release, one process.
"""
from __future__ import annotations

import hashlib
import json
import sys

sys.path.insert(0, "C:/git_work")

from callwarden.server.daemon_client import HttpDaemonRpcClient  # noqa: E402

TASK_ID = "T-1797982714322-159889d8"
STEP_ID = "S-1797982754556-05a5f8dc"
CONTRACT_ID = "TC-T-1797982714322-159889d8"
CONTRACT_REVISION = 1
CONTRACT_HASH = "sha256:2f4a521688909209dee5c2714253fc0c10bc756e0b3b44e53e34186ffbb2e44d"
ROLE_CONTRACT_ID = "rcl-T-1797982714322-159889d8-reviewer"
ROLE_CONTRACT_REVISION = 1
ROLE_CONTRACT_HASH = "sha256:ef5587be157cb60b8597f7bf52d5b1072a6aaff98aa9579572c56d237be7bc18"
SNAPSHOT_ID = "907e2a2288309637"
REQUEST_ID = "req-wb-review-blobstore-159889d8-blind1-20261222"
WORKSPACE_INSTANCE_ID = "4baea3ff12c2ea5c"

IDENTITY = {
    "agent_id": "wb-review-blobstore-159889d8",
    "agent_instance_id": "inst-wb-review-blobstore-159889d8-r1",
    "session_id": "sess-wb-review-blobstore-159889d8-r1",
    "model_id": "Sage-S2.1-Flash",
    "role": "reviewer",
}

EV = "C:/Users/wanpi/.codex/visualizations/2026/12/09/01a25a3e-2bb8-7f72-8c0d-c1d197dc56c8/req15-parallel-20261222/evidence/T-1797982714322-159889d8"

ATTestation = (
    "Reviewer blind review PASS. Candidate HEAD=073f888f546c8b6ce83d6a1c266556de18839dea "
    "single file rust_ext/src/daemon/graph_store/blob_store.rs 159 insertions 0 deletions, "
    "target SHA256=532a06b48897de216270f01858157cbdd3e9b9f8556ccbc6a0830d4173bafb77. "
    "Fix verified: conflict branch drops tx then conn guard before find_parse readback, "
    "transaction semantics (BEGIN IMMEDIATE/rollback), error mapping "
    "(ConstraintViolation->Existing/E_BLOB_STORE_FAILED/sql passthrough) and global lock "
    "strategy unchanged; cfg(test) probe fully gated out of production builds. B1 repro "
    "independently validated (baseline+equivalent probe: conflict branch hit, 15s bounded "
    "timeout, 1/2 finished). All 14 executor evidence hashes match manifests. Reviewer "
    "independent same-version rerun (own CARGO_TARGET_DIR/TEMP, --locked, "
    "CARGO_INCREMENTAL=0, -j 4, toolchain 1.96.0): blob_store 14 passed/0 failed/0 ignored "
    "rc=0; concurrent_conflict_readback_ten_rounds single 1 passed rc=0; "
    "daemon::graph_store full 132 passed/0 failed/0 ignored rc=0. Reference lists: "
    "blob13 13-of-13 kept, graph-store 131-of-131 kept, delta exactly the new regression. "
    "No blocking findings. Next: Tester same-version independent acceptance."
)

CLAUSE_RESULTS = [
    {"clause": "B1", "status": "pass", "note": "baseline+probe repro: conflict branch hit, bounded 15s timeout, 1/2 finished"},
    {"clause": "B2", "status": "pass", "note": "safe readback, bounded threads, single row, status=ok, no dup symbols/calls, failure semantics kept"},
    {"clause": "B3", "status": "pass", "note": "13 original + original concurrency case kept, new deterministic regression 10 rounds pass, graph_store 132/132"},
    {"clause": "G2", "status": "pass", "note": "single card single tree, single file 159 lines pure additions, worktree clean"},
]


def canonical_json(obj) -> str:
    return json.dumps(obj, sort_keys=True, separators=(",", ":"), ensure_ascii=False)


VIEW_MANIFEST = {
    "task_id": TASK_ID,
    "step_id": STEP_ID,
    "code_commits": [
        "073f888f546c8b6ce83d6a1c266556de18839dea",
    ],
    "baseline_commit": "e0e3d9f834d773bec296520f28530a54acc4f642",
    "evidence": [
        {"path": f"{EV}/executor/r1/B1.md", "sha256": "5ac0863b99b41007743711461bb2599a69b57891bd362eea0ff3c7be940af0d9"},
        {"path": f"{EV}/executor/r1/B2.md", "sha256": "ba7676977354b4aaa0edd0b5d4a4e4307bc93af9cab213491b4ff75cd81aa3ad"},
        {"path": f"{EV}/executor/r1/B3.md", "sha256": "34951dcef605bb8f143daa76be4d0cac7180279c7be6e180d704a855cd2b030e"},
        {"path": f"{EV}/executor/r1/b1_evidence/b1_probe_diff.patch", "sha256": "880ce85809aeb49c61a87782ebffba28b7529ec4c41cc01748a320347f3c514e"},
        {"path": f"{EV}/executor/r1/b1_evidence/b1_repro_run.log", "sha256": "5b511fdf8687fa310a158dcf444dec0bcf4063f77760bb19b820425f3faab65f"},
        {"path": f"{EV}/executor/r1/b2b3_evidence/blobstore_all.log", "sha256": "05c4f1f294302785a68830a1c36f99650347595048297807b948322340e28dc0"},
        {"path": f"{EV}/executor/r1/b2b3_evidence/regression_single.log", "sha256": "05029caeb21ecdf767f3656ddf580aaf6424f96be76b55ce2410e02966dd09b1"},
        {"path": f"{EV}/executor/r1/b2b3_evidence/graphstore_all.log", "sha256": "2b2d0d90c3683e9b44e37faf1bbf6af5b31b70b241b476f7eb71dfe885c4f653"},
        {"path": f"{EV}/reviewer/r1/R1.md", "sha256": "03d96f9521ec7af8a5a624da6f1aac76e0a1f353f7260b8c54eae63daf7b5af0"},
        {"path": f"{EV}/reviewer/r1/rv_blobstore_all.log", "sha256": "063c14aaf4381697c621b650bf3c806f2f4a45c890c667b4cc33d84905b5f536"},
        {"path": f"{EV}/reviewer/r1/rv_regression_single.log", "sha256": "a0aaea8c2a7ff4f24075799d6766259a38f1000cec26d1b1e14d9a36ca3ce0c0"},
        {"path": f"{EV}/reviewer/r1/rv_graphstore_all.log", "sha256": "20a01bccd679981568edc59e57be74ee21b08ff36e177eb87cecc73b46e402a5"},
    ],
    "checks": [
        "git show --stat HEAD: single file blob_store.rs 159 insertions 0 deletions, worktree clean",
        "target file sha256 532a06b4...bafb77 matches dispatch",
        "fix correctness: drop(tx) then drop(conn) before find_parse; BEGIN IMMEDIATE/rollback, error mapping, global conn-Mutex strategy unchanged",
        "cfg(test) triple gating: probe module L613, call site L293, tests module L656",
        "B1 repro independently validated: conflict branch hit, 15s bounded timeout, 1/2 finished",
        "executor evidence 14/14 sha256 match manifests",
        "blob13 (13) and graph-store (131) fully covered, delta exactly new regression",
        "reviewer independent rerun: blob_store 14/0/0 rc=0; single regression 1/0/0 rc=0; graph_store 132/0/0 rc=0",
    ],
}
VIEW_MANIFEST_HASH = hashlib.sha256(canonical_json(VIEW_MANIFEST).encode("utf-8")).hexdigest()


def main() -> int:
    client = HttpDaemonRpcClient()

    # 1) acquire reviewer lease (fresh, in-process)
    lease = client.call("lease.acquire", {
        "task_id": TASK_ID,
        "role": "reviewer",
        "identity": IDENTITY,
        "workspace_instance_id": WORKSPACE_INSTANCE_ID,
    })
    token = lease["token"]
    fencing = lease["fencing_counter"]
    print(f"[lease] acquired lease_id={lease['lease_id']} fencing={fencing} expires_at={lease['expires_at']}")

    # 2) submit verdict
    params = {
        "task_id": TASK_ID,
        "step_id": STEP_ID,
        "contract_id": CONTRACT_ID,
        "contract_revision": CONTRACT_REVISION,
        "contract_hash": CONTRACT_HASH,
        "role_contract_id": ROLE_CONTRACT_ID,
        "role_contract_revision": ROLE_CONTRACT_REVISION,
        "role_contract_hash": ROLE_CONTRACT_HASH,
        "phase": "blind_first_pass",
        "overall": "pass",
        "attestation": ATTestation,
        "clause_results": CLAUSE_RESULTS,
        "findings": [],
        "reviewer_identity": IDENTITY,
        "view_manifest_hash": VIEW_MANIFEST_HASH,
        "snapshot_id": SNAPSHOT_ID,
        "request_id": REQUEST_ID,
        "identity": IDENTITY,
        "lease_token": token,
        "fencing_counter": fencing,
    }
    res = client.call("verdict.submit", params)
    print("[verdict.submit] response:")
    print(json.dumps(res, ensure_ascii=False, indent=1))

    # 3) re-query task state
    na = client.call("task.next_action", {"task_id": TASK_ID, "workspace_instance_id": WORKSPACE_INSTANCE_ID})
    print("[next_action] lifecycle_status=%s workflow_status=%s current_role=%s next_role=%s next_action=%s" % (
        na.get("lifecycle_status"), na.get("workflow_status"),
        na.get("current_role"), na.get("next_role"), na.get("next_action")))

    # 4) release lease
    rel = client.call("lease.release", {
        "task_id": TASK_ID,
        "role": "reviewer",
        "token": token,
        "identity": IDENTITY,
    })
    print("[lease.release]", json.dumps({k: v for k, v in rel.items() if k != "token"}, ensure_ascii=False))

    # 5) final re-query after release
    na2 = client.call("task.next_action", {"task_id": TASK_ID, "workspace_instance_id": WORKSPACE_INSTANCE_ID})
    print("[final] lifecycle_status=%s workflow_status=%s next_role=%s next_action=%s" % (
        na2.get("lifecycle_status"), na2.get("workflow_status"), na2.get("next_role"), na2.get("next_action")))
    print(f"view_manifest_hash={VIEW_MANIFEST_HASH}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
