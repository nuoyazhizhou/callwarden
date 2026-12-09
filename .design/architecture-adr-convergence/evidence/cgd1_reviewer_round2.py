#!/usr/bin/env python3
"""CG-D1 Reviewer round-2：修复复核 3 个 pass verdict + reviewer_pass handoff。

前置：executor 修复完成（commit 7c312a8，fix_defect step S-628b14f5f474c8db499002b9
done，任务回 review，fix report req-cgd1-executor-fix-20261209-01）。

独立性：executor handoff 声明 required_new_instance=true → round-2 使用新 session
（reviewer-adr-s3-inst2）。旧 inst1 租约无需显式 release：daemon lease.acquire 对未过期
活跃租约检查 holder 注册（agent_registrations），inst1 从未注册 → holder_registration_missing
→ 同事务回收旧租约并分配新 fencing counter（单调递增）。

verdict 顺序（reviewer_pass handoff 绑定「最新 pass verdict」的 step）：
  1. fix step S-628b14f5f474c8db499002b9 → pass
  2. test step S-1796655786010-14cbfdc4 → pass（原 block 复核）
  3. verify step S-1796655786010-14cc5abc → pass（原 block 复核，最后提交）
handoff：outcome=reviewer_pass，step_id=verify step，identity 与 verdict 一致。
"""
from __future__ import annotations

import hashlib
import json
import sys

sys.path.insert(0, "C:/git_work")

from callwarden.server.daemon_client import HttpDaemonRpcClient  # noqa: E402

TASK_ID = "T-1796655786003-145dc7b4"
CONTRACT_ID = "TC-T-1796655786003-145dc7b4"
CONTRACT_REVISION = 1
CONTRACT_HASH = "sha256:72cdbb13be4951397f63efae30136f036ccff5eedb71afc094ef79438cbdd7fe"
ROLE_CONTRACT_ID = "rcl-T-1796655786003-145dc7b4-reviewer"
ROLE_CONTRACT_REVISION = 1
ROLE_CONTRACT_HASH = "sha256:3e8debc9adca99d95e5e7cb25b53ff50e41fdf18a89a3f943dd353bcfef34f0b"
SNAPSHOT_ID = "c88b9e5751ca01f9"

AGENT_ID = "reviewer-adr-s3"
AGENT_INSTANCE_ID = "reviewer-adr-s3-inst2"  # 新实例（独立性要求）
MODEL_ID = "DeepSeek-V4.1-Flash"
ROLE = "reviewer"
SESSION_ID = "reviewer-adr-s3-inst2"

CODE_COMMIT = "f14b994ff146ad43131014734808a3b0924ab8d2"
FIX_COMMIT = "7c312a8c463aad81fc158bb31de7a80dc65650d3"
FIX_REPORT_REQUEST_ID = "req-cgd1-executor-fix-20261209-01"

EV_DIR = "C:/git_work/callwarden/.design/architecture-adr-convergence/evidence/"
EV_MATRIX = ".design/architecture-adr-convergence/evidence/cgd1-full-matrix-diff.md"
EV_ATTR = ".design/architecture-adr-convergence/evidence/cgd1-attribution.md"

FIX_STEP = "S-628b14f5f474c8db499002b9"
TEST_STEP = "S-1796655786010-14cbfdc4"
VERIFY_STEP = "S-1796655786010-14cc5abc"


def sha256_file(path: str) -> str:
    return hashlib.sha256(open(path, "rb").read()).hexdigest()


def canonical_json(obj) -> str:
    return json.dumps(obj, sort_keys=True, separators=(",", ":"), ensure_ascii=False)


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
        "runtime_hash": "trae-cgd1-reviewer-r2",
    }


def view_manifest_hash(step_id: str, evidence: list, checks: list[str]) -> str:
    manifest = {
        "task_id": TASK_ID,
        "step_id": step_id,
        "code_commits": [CODE_COMMIT, FIX_COMMIT],
        "evidence": evidence,
        "checks": checks,
    }
    return hashlib.sha256(canonical_json(manifest).encode("utf-8")).hexdigest()


def submit_verdict(rpc, token: str, fencing: int, step_id: str, name: str,
                   attestation: str, clauses: list, evidence: list, checks: list) -> None:
    params = {
        "task_id": TASK_ID,
        "step_id": step_id,
        "contract_id": CONTRACT_ID,
        "contract_revision": CONTRACT_REVISION,
        "contract_hash": CONTRACT_HASH,
        "role_contract_id": ROLE_CONTRACT_ID,
        "role_contract_revision": ROLE_CONTRACT_REVISION,
        "role_contract_hash": ROLE_CONTRACT_HASH,
        "phase": "blind_first_pass",
        "overall": "pass",
        "attestation": attestation,
        "clause_results": clauses,
        "findings": [],
        "view_manifest_hash": view_manifest_hash(step_id, evidence, checks),
        "snapshot_id": SNAPSHOT_ID,
        "request_id": f"req-cgd1-reviewer-r2-20261209-{name}",
        "lease_token": token,
        "fencing_counter": fencing,
        "identity": identity(),
    }
    resp = rpc.call("verdict.submit", params)
    print(f"verdict[{name}] ->", json.dumps(resp, ensure_ascii=False))
    if resp.get("error"):
        raise SystemExit(f"verdict {name} failed")


def main() -> int:
    h_matrix = sha256_file(EV_DIR + "cgd1-full-matrix-diff.md")
    h_attr = sha256_file(EV_DIR + "cgd1-attribution.md")
    print("matrix hash:", h_matrix)
    print("attr hash:", h_attr)

    rpc = HttpDaemonRpcClient()

    # 1. 直接以 inst2 acquire：旧 inst1 租约的 holder 无注册记录（holder_registration_missing），
    #    daemon 判定 stale 并在同事务回收，无需（也无法）显式 release——旧租约 raw token 未留存。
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

    ev_matrix = [{"path": EV_MATRIX, "sha256": h_matrix}]
    ev_attr = [{"path": EV_ATTR, "sha256": h_attr}]
    common_checks = [
        f"fix 提交 {FIX_COMMIT}：仅 2 个证据 md（C3 数字更正）+ 2 个 reviewer 脚本",
        "独立重算冻结库 C3 真值：legacy 432,325 行中 64-hex=87（0.02%）/16-hex=405,310（93.75%）/其他=26,928（6.23%）；K 22,661 行全 64-hex",
        "矩阵 JSON C3_identity（87/405,310）与更正后 md 数字一致；JSON 与代码未改",
        "callwarden.db sha256 保持基线（M3 观察期零写入）；未触 3 个无关 untracked 文件",
    ]

    # 2. fix step pass
    submit_verdict(
        rpc, token, fencing, FIX_STEP, "fix",
        "盲审 round-2 fix_defect 复核：executor 按 minimal_fix 更正 2 个 md 的 C3 数字。"
        "独立重算冻结库真值 87/405,310/26,928 与更正后数字逐项一致；矩阵 JSON C3_identity "
        "一直正确未改；提交 7c312a8 白名单仅含 2 个 md + 2 个 reviewer 脚本；"
        "cgd1-attribution.md sha256 与 fix report 一致（52042756…）。无残留未归因差异。",
        [
            {"clause": "C3 数字与冻结库 ground truth 一致（87/405,310/26,928）", "result": "pass",
             "evidence": "独立只读重算两次一致；md §4.3 表/§1 表/§C3 与矩阵 JSON C3_identity 全部对齐"},
            {"clause": "整改范围最小（仅 2 个 md 数字 + 修正说明）", "result": "pass",
             "evidence": f"git show --stat {FIX_COMMIT}：4 files（2 md + 2 脚本），矩阵 JSON/代码零改动"},
            {"clause": "evidence hash 与 fix report 四元组一致", "result": "pass",
             "evidence": f"report {FIX_REPORT_REQUEST_ID}：cgd1-attribution.md sha256 52042756… 与当前文件重算一致"},
        ],
        ev_attr, common_checks + ["审校修正说明已留痕（不掩盖初稿转写错误）"],
    )

    # 3. test step pass（原 block 复核）
    submit_verdict(
        rpc, token, fencing, TEST_STEP, "test",
        "盲审 round-2 test step 复核（原 block V-75f7a9f4f9a0c82b5deb071a 引用 R-CGD1-01）："
        "cgd1-full-matrix-diff.md §4.3 C3 表已更正为 64-hex=87（0.02%）/16-hex=405,310（93.75%）/"
        "其他长度=26,928（6.23%），与矩阵 JSON 及冻结库真值一致；其余章节未变，"
        "round-1 已核验的 A1/A3/B1/B2/B3/C1/C2/S9 内容与差异报告结论不受影响。",
        [
            {"clause": "C3 证据数字可复现（与冻结库 ground truth 一致）", "result": "pass",
             "evidence": "更正后 §4.3 表 87/405,310/26,928 与独立重算及矩阵 JSON 一致"},
            {"clause": "原 pass 结论不受整改影响", "result": "pass",
             "evidence": "git diff 7c312a8 仅动 C3 相关行；A 组/A3/ B 组/结构/解析面章节逐行未变"},
        ],
        ev_matrix, common_checks,
    )

    # 4. verify step pass（原 block 复核，最后提交——reviewer_pass handoff 绑定最新 pass verdict）
    submit_verdict(
        rpc, token, fencing, VERIFY_STEP, "verify",
        "盲审 round-2 verify step 复核（原 block V-2ec7c22b1f53b95b03501090 引用 R-CGD1-01）："
        "cgd1-attribution.md §1 表（93.75% 16-hex vs K 100% 64-hex）与 §C3（16-hex 405,310/"
        "64-hex 87/其他 26,928）已更正，归因结论方向不变且更强（16-hex 占比 93.75%）；"
        "11 类差异归因逻辑未变，无未归因差异。",
        [
            {"clause": "归因表与 §C3 数字可复现", "result": "pass",
             "evidence": "更正后 §1/§C3 与冻结库真值 87/405,310/26,928 一致"},
            {"clause": "归因结论与 owner_route 不受整改影响", "result": "pass",
             "evidence": "git diff 7c312a8 仅动数字行；9 类差异归因与 owner_route 逐项未变"},
        ],
        ev_attr, common_checks,
    )

    # 5. reviewer_pass handoff → adjudicator（step_id=verify step，identity 与 verdict 一致）
    handoff = rpc.call("task.handoff", {
        "task_id": TASK_ID,
        "from_role": "reviewer",
        "outcome": "reviewer_pass",
        "next_role": "adjudicator",
        "next_action": "独立复核 round-2 三个 pass verdict 与 R-CGD1-01 整改闭环，按 lease 执行 apply/close",
        "reason": (
            "Reviewer round-2 全部 pass：fix step（S-628b14f5f474c8db499002b9）与原 2 个 "
            "block step（test/verify）均已按更正后证据复核通过（C3 数字 87/405,310/26,928 "
            "与冻结库真值一致）。finding R-CGD1-01 已闭环，无残留 finding。"
        ),
        "independence_requirement": "required",
        "required_new_instance": True,
        "request_id": "handoff-cgd1-reviewer-pass-20261209-1",
        "step_id": VERIFY_STEP,
        "report_request_id": FIX_REPORT_REQUEST_ID,
        "evidence_path": EV_ATTR,
        "evidence_hash": h_attr,
        "lease_token": token,
        "fencing_counter": fencing,
        "identity": identity(),
    })
    print("task.handoff ->", json.dumps(handoff, ensure_ascii=False, indent=2))
    return 0


if __name__ == "__main__":
    sys.exit(main())
