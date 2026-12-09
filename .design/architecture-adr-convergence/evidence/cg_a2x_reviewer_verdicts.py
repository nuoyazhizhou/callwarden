#!/usr/bin/env python3
"""T-1796779122173-85041184（CG-A2 剔除）Reviewer 盲审 verdict 提交脚本。"""
from __future__ import annotations

import hashlib
import json
import sys

sys.path.insert(0, "C:/git_work")

from callwarden.server.daemon_client import HttpDaemonRpcClient  # noqa: E402

TASK_ID = "T-1796779122173-85041184"
CONTRACT_ID = "TC-T-1796779122173-85041184"
CONTRACT_REVISION = 1
CONTRACT_HASH = "sha256:b82b1dc1288854bfbea5968f83bb3bc6cb9bdbbfcf90b201b0e72d59f09cda68"
ROLE_CONTRACT_ID = "rcr-T-1796779122173-85041184-reviewer-r1"
ROLE_CONTRACT_REVISION = 1
ROLE_CONTRACT_HASH = "sha256:3e8debc9adca99d95e5e7cb25b53ff50e41fdf18a89a3f943dd353bcfef34f0b"
SNAPSHOT_ID = "977a52386c58c7e3"
LEASE_TOKEN = "97441547e9b9a51608d5f9aa2650b3f65fc41723f273dc5b0b0c9b21e8b89da0"
FENCING = 1

AGENT_ID = "reviewer-adr-s3"
AGENT_INSTANCE_ID = "reviewer-adr-s3-inst1"
MODEL_ID = "DeepSeek-V4.1-Flash"
SESSION_ID = "reviewer-adr-s3-inst1"

EVIDENCE = [
    (".design/architecture-adr-convergence/codegraph-cutover-plan.md", None),
    (".design/architecture-adr-convergence/evidence/cgd1-precheck.md", None),
    (
        ".design/architecture-adr-convergence/evidence/cg-a2-exclusion.md",
        "86fcb07dbbb4947542d96ce00406f5ad120bff62f89a4aa3c335df88ed803402",
    ),
]


def sha(path: str) -> str:
    with open(path, "rb") as f:
        return hashlib.sha256(f.read()).hexdigest()


def canonical_json(obj) -> str:
    return json.dumps(obj, sort_keys=True, separators=(",", ":"), ensure_ascii=False)


def view_manifest_hash(step_id: str, checks: list[str]) -> str:
    manifest = {
        "task_id": TASK_ID,
        "step_id": step_id,
        "code_commits": [],
        "evidence": [
            {"path": p, "sha256": h or sha(p)} for p, h in EVIDENCE
        ],
        "checks": checks,
    }
    return hashlib.sha256(canonical_json(manifest).encode("utf-8")).hexdigest()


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
        "role": "reviewer",
        "runtime_hash": "trae-cga2x-reviewer",
    }


COMMON_CHECKS = [
    "独立核对 git diff --name-only：仅 codegraph-cutover-plan.md / evidence/cgd1-precheck.md 修改 + "
    "evidence/cg-a2-exclusion.md 新增；rust_ext/server/cli/docs 零改动",
    "独立重算 cg-a2-exclusion.md sha256 = 86fcb07d…，与 executor report 一致",
    "独立复核事实陈述：view_api::raw_calls 与 5 个单测存在于 40cae55；"
    "query.raw_calls 在 dispatch.rs 路由表 / snapshot_state.rs / server / cli 均无命中",
    "决策一致性：计划 §5 A2 行与 cgd1-precheck G-D1-6 行口径一致，均指向 2026-12-09 用户决策 2 与复开条件",
    "红线：本卡零源码、零生产库写入；EPIC T-1796108999469-6b442af4 与 D1/D3 未触碰；"
    "3 个无关 deliverable untracked 未吸收",
]

STEPS = [
    {
        "step_id": "S-1796779122187-85d3a624",
        "name": "implement",
        "attestation": (
            "盲审实现：独立核对两处文档改动——计划 §5 CG-A2 行已标注「已剔除（2026-12-09 用户决策）」，"
            "并写明保留内容（view_api::raw_calls(path) 与 5 单测，随 40cae55 落地）、五处路由不存在的"
            "事实、后续归属（E 组接线时开 CG-A2-RPC 卡）与移出 D1 矩阵的指令；cgd1-precheck.md 的 "
            "G-D1-6 行已改为「已剔除」，包含理由与三条复开条件。新增证据文件完整记录事实清单（含 "
            "file:line 可复核证据）、两选项成本对比、决策、复开条件、验证与回滚，且 sha256 与 report 一致。"
            "文本口径无歧义：既没有把剔除写成「能力删除」（读路径保留），也没有把复开条件写死到本卡之外。"
        ),
        "clauses": [
            {"clause": "A2 行确实移出对拍矩阵", "result": "pass",
             "evidence": "计划 §5 A2 行改为「已剔除」并注明后续归属"},
            {"clause": "G-D1-6 状态与复开条件自洽", "result": "pass",
             "evidence": "cgd1-precheck.md 行口径与 cg-a2-exclusion.md §4 一致"},
            {"clause": "事实陈述可复核", "result": "pass",
             "evidence": "独立 grep + 提交追溯确认 view_api 存在、RPC 不存在"},
            {"clause": "零源码改动", "result": "pass",
             "evidence": "git diff --name-only 仅 3 个文档/证据文件"},
        ],
        "checks": COMMON_CHECKS,
    },
    {
        "step_id": "S-1796779122187-85d68678",
        "name": "audit",
        "attestation": (
            "盲审 audit：白名单核对通过（2 改 1 增，无源码越界）；证据 provenance 独立重算一致；"
            "红线核验通过（零生产写入、EPIC/D1/D3 未触碰、3 个无关 untracked 未吸收）；"
            "回滚路径明确（git checkout 两文件 + 删除证据文件），且本次变更为纯文本，无 schema/数据/配置"
            "耦合，回滚不影响 K 层读路径（view_api::raw_calls 与单测不在本卡改动范围内）。"
        ),
        "clauses": [
            {"clause": "证据 provenance", "result": "pass",
             "evidence": "独立重算 cg-a2-exclusion.md sha256 与 report 一致"},
            {"clause": "红线与回滚", "result": "pass",
             "evidence": "无源码/数据改动；纯文本可 checkout 回退"},
            {"clause": "范围外事项无遗漏", "result": "pass",
             "evidence": "复开条件三条已写入证据，E 组接线归属明确"},
        ],
        "checks": COMMON_CHECKS,
    },
]


def main() -> int:
    client = HttpDaemonRpcClient()
    for idx, step in enumerate(STEPS):
        checks = step.get("checks", COMMON_CHECKS)
        params = {
            "task_id": TASK_ID,
            "step_id": step["step_id"],
            "contract_id": CONTRACT_ID,
            "contract_revision": CONTRACT_REVISION,
            "contract_hash": CONTRACT_HASH,
            "role_contract_id": ROLE_CONTRACT_ID,
            "role_contract_revision": ROLE_CONTRACT_REVISION,
            "role_contract_hash": ROLE_CONTRACT_HASH,
            "phase": "blind_first_pass",
            "overall": "pass",
            "attestation": step["attestation"],
            "clause_results": step["clauses"],
            "findings": [],
            "view_manifest_hash": view_manifest_hash(step["step_id"], checks),
            "snapshot_id": SNAPSHOT_ID,
            "request_id": f"req-cga2x-reviewer-pass-20261209-{idx:02d}",
            "lease_token": LEASE_TOKEN,
            "fencing_counter": FENCING,
            "identity": identity(),
        }
        res = client.call("verdict.submit", params)
        body = res.get("result") or {}
        print(json.dumps({
            "step": step["name"],
            "verdict_id": body.get("verdict_id"),
            "ok": res.get("ok"),
            "error": res.get("error"),
        }, ensure_ascii=False))
    return 0


if __name__ == "__main__":
    sys.exit(main())
