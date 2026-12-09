#!/usr/bin/env python3
"""CG-D1（T-1796655786003-145dc7b4）Reviewer 盲审 round-1 verdict 提交脚本。

独立核验结论（d1_reviewer_check.py，24/25 通过）：
- 证据 sha256 4/4 匹配；commit f14b994 仅含 4 个白名单证据文件
- 矩阵抽样（S0/A1/B1/A3）全部与证据一致；probe8 C2 clean only_legacy==0
- callwarden.db sha256 == 观察期基线（零写入）
- 唯一 FAIL：C3 证据数字不可复现——冻结库真值 legacy 432,325 行中
  16-hex=405,310（93.75%）/64-hex=87（0.02%）/其他长度 26,928（6.23%），
  而 cgd1-full-matrix-diff.md §4.3 与 cgd1-attribution.md §1/§C3 载为
  64-hex=121,394（28.1%）/16-hex=310,931（71.9%）。矩阵 JSON 正确，仅 md 转写错误。

verdict 计划：step0 precheck PASS / step1 test BLOCK / step2 verify BLOCK /
step3 audit PASS；两个 block 均携带 finding R-CGD1-01（owner_route=executor）。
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
LEASE_TOKEN = "e6d1d6cd5bb950c1975c91fe8ac1392ce35cf7a1f3da1aba9517e9160511587b"
FENCING = 1

AGENT_ID = "reviewer-adr-s3"
AGENT_INSTANCE_ID = "reviewer-adr-s3-inst1"
MODEL_ID = "DeepSeek-V4.1-Flash"
ROLE = "reviewer"
# 必须与租约三元组（agent_id/session_id/model_id）逐字一致，否则 E_LEASE_HOLDER_MISMATCH
SESSION_ID = "reviewer-adr-s3-inst1"

CODE_COMMIT = "f14b994ff146ad43131014734808a3b0924ab8d2"
EVIDENCE = [
    (".design/architecture-adr-convergence/evidence/cgd1-precheck.md",
     "5a2f1f68b7baa03aae7962aebcec12a8a53389a1800f97011319ba1a19ab169d"),
    (".design/architecture-adr-convergence/evidence/cgd1-full-matrix-diff.md",
     "7f0da47b3ca55d15eb3f6fcbfe72c147cf0a8c291715423a9ade3f3dc48aaefa"),
    (".design/architecture-adr-convergence/evidence/cgd1-attribution.md",
     "461b0d6a413ee98b86363aa0a00479ff353c5e45866edcfe0b9af66315dc85f2"),
    (".design/architecture-adr-convergence/evidence/cgd1-checkpoint.md",
     "9f2434c772434d19e352b452025c34c7d7aa11c27ffe3a87cdb2c1bf4960b150"),
]

COMMON_CHECKS = [
    f"git show --name-only {CODE_COMMIT}：仅 4 个证据白名单文件（whitelist-only）",
    "证据 SHA-256 4/4 独立重算与 report 一致",
    "矩阵数字抽样：S0 common=1294/clean_no_drift=860/drift=434/legacy_only_tracked_count=168；"
    "A1 clean only_legacy=14/only_graph=0/field_diff=0；B1 clean field_diff=1252 且 "
    "field_examples 全 depth；A3 exceeded_count=0 within_tolerance=true",
    "callwarden.db sha256 == 观察期基线 a03ba6c9…a9e56（零写入）",
    "任务 4/4 steps done；reviewer 租约 active（L-49ad55a9dbaeb8c6，fencing=1）",
]

FINDING_C3 = {
    "id": "R-CGD1-01",
    "severity": "high",
    "clause": "C3 证据数字可复现（与冻结库 ground truth 一致）",
    "detail": (
        "冻结库两次独立重算一致：legacy symbols 432,325 行中 16-hex=405,310（93.75%）、"
        "64-hex=87（0.02%）、其他长度（11-15 字符）=26,928（6.23%）；K 侧 blob_symbols "
        "22,661 行全 64-hex。矩阵 JSON C3_identity 与真值一致（87/405,310），"
        "但证据 md 转写为 64-hex=121,394（28.1%）/16-hex=310,931（71.9%），无法复现。"
        "归因结论方向不受影响（K 统一 sha256、legacy 多代格式约定差异），"
        "且 16-hex 占比 93.75% 使约定差异更显著。"
    ),
    "minimal_fix": (
        "仅改 2 个 md 的 C3 数字：cgd1-full-matrix-diff.md §4.3 表（L128）与 "
        "cgd1-attribution.md §1 表（L20）+ §C3（L97-98）："
        "121,394→87、310,931→405,310、占比 28.1%/71.9%→0.02%/93.75%，"
        "并补其他长度 26,928（6.23%）。不改矩阵 JSON、不改代码。"
    ),
    "owner_route": "executor",
}


def canonical_json(obj) -> str:
    return json.dumps(obj, sort_keys=True, separators=(",", ":"), ensure_ascii=False)


def view_manifest_hash(step_id: str, checks: list[str]) -> str:
    manifest = {
        "task_id": TASK_ID,
        "step_id": step_id,
        "code_commits": [CODE_COMMIT],
        "evidence": [{"path": p, "sha256": h} for p, h in EVIDENCE],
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
        "role": ROLE,
        "runtime_hash": "trae-cgd1-reviewer",
    }


STEPS = [
    {
        "step_id": "S-1796655786010-14cae8d0",
        "name": "precheck",
        "overall": "pass",
        "attestation": (
            "盲审 precheck：核验 D1 双读对拍基座冻结——snapshot commit 8a87e2a0…、"
            "tracked_supported=1464、k_paths=1465、legacy_live=1323、common=1294；"
            "legacy/graph 双路只读可连；证据 cgd1-precheck.md sha256 5a2f1f68… 与 report 一致；"
            "该文件不含 C3 身份矩阵数字，无缺陷。未改任何代码/数据。"
        ),
        "clauses": [
            {"clause": "基座冻结：snapshot commit 与规模口径", "result": "pass",
             "evidence": "S0_basis：tracked_supported=1464、k_paths=1465、legacy_live=1323、"
                         "common=1294、clean_no_drift=860、drift=434、legacy_only_tracked_count=168"},
            {"clause": "双路只读可连且零写入", "result": "pass",
             "evidence": "callwarden.db/graph.db/governance.db 均 mode=ro + query_only；"
                         "callwarden.db sha256 与观察期基线一致"},
            {"clause": "证据 hash 与 report 一致", "result": "pass",
             "evidence": "cgd1-precheck.md sha256 5a2f1f68…19ab169d 独立重算匹配"},
            {"clause": "precheck 交付物不含 C3 数字", "result": "pass",
             "evidence": "全文无 121,394/310,931/28.1%/71.9%"},
        ],
        "checks": COMMON_CHECKS + ["只读核查：未执行任何库写入"],
    },
    {
        "step_id": "S-1796655786010-14cbfdc4",
        "name": "test",
        "overall": "block",
        "attestation": (
            "盲审测试：矩阵执行主体可复现——S0/A1/A3/B1 抽样全部与证据一致"
            "（common=1294、clean=860、drift=434、A1 clean 14/0/0、B1 field_diff=1252 全 depth、"
            "A3 within_tolerance=true），矩阵 JSON C3_identity 与冻结库真值一致"
            "（64-hex=87/16-hex=405,310）。但 cgd1-full-matrix-diff.md §4.3 表所载 legacy 行 "
            "64-hex=121,394（28.1%）/16-hex=310,931（71.9%）与冻结库两次独立重算"
            "（87/405,310）不符，属证据转写错误 ⇒ 本 step BLOCK，"
            "finding R-CGD1-01（owner_route=executor，实现缺陷）。"
        ),
        "clauses": [
            {"clause": "矩阵执行主体可复现（S0/A1/A3/B1）", "result": "pass",
             "evidence": "抽样全部一致：S0 common=1294/clean=860/drift=434/legacy_only_tracked=168；"
                         "A1 clean only_legacy=14/only_graph=0/field_diff=0；"
                         "B1 field_diff=1252 全 depth；A3 exceeded_count=0 within_tolerance=true"},
            {"clause": "C3 矩阵 JSON 与冻结库一致", "result": "pass",
             "evidence": "C3_identity：legacy 64-hex=87、16-hex=405,310；K 22,661 全 64-hex——"
                         "与冻结库两次独立重算一致"},
            {"clause": "C3 证据 md 数字可复现", "result": "block",
             "evidence": "cgd1-full-matrix-diff.md §4.3 L128 载 64-hex=121,394（28.1%）/"
                         "16-hex=310,931（71.9%）；冻结库真值为 87（0.02%）/405,310（93.75%），"
                         "另有其他长度 26,928（6.23%）未列。矩阵 JSON 正确，仅 md 转写错误"},
        ],
        "checks": COMMON_CHECKS + [
            "C3 独立重算（d1_c3_recheck.py）：GLOB 校验 64/16-hex + 长度分布 GROUP BY length"],
        "findings": [FINDING_C3],
    },
    {
        "step_id": "S-1796655786010-14cc5abc",
        "name": "verify",
        "overall": "block",
        "attestation": (
            "盲审归因：11 类归因主体与矩阵证据一致，C3 归因结论方向正确且更强"
            "（legacy 16-hex 占 93.75%，多代格式约定差异更显著）。"
            "但 cgd1-attribution.md §1 汇总表 L20 与 §C3 L97-98 沿用了错误数字"
            "（16-hex 310,931/71.9%、64-hex 121,394/28.1%），与冻结库真值不符 ⇒ "
            "本 step BLOCK，finding R-CGD1-01（owner_route=executor）。"
        ),
        "clauses": [
            {"clause": "归因主体与矩阵一致", "result": "pass",
             "evidence": "11 类归因逐条与矩阵 JSON 对得上（C2 clean only_legacy==0、"
                         "only_graph=58 为 FTS 索引字段约定差异、A1 drift 7599/7435/6589 等）"},
            {"clause": "C3 归因结论方向", "result": "pass",
             "evidence": "K 统一 sha256 64-hex、legacy 多代格式约定差异——真值 16-hex 占 93.75%"
                         "使该结论更强，方向不受影响"},
            {"clause": "C3 证据数字可复现", "result": "block",
             "evidence": "cgd1-attribution.md L20（§1 表）与 L97-98（§C3）载 16-hex 310,931"
                         "（71.9%）/64-hex 121,394（28.1%）；冻结库真值为 405,310（93.75%）/"
                         "87（0.02%）"},
        ],
        "checks": COMMON_CHECKS + [
            "错误数字溯源（d1_c3_origin.py）：content-join 假设被推翻"
            "（symbols JOIN symbol_contents=432,325 全可联）"],
        "findings": [FINDING_C3],
    },
    {
        "step_id": "S-1796655786010-14cc916c",
        "name": "audit",
        "overall": "pass",
        "attestation": (
            "盲审审计：核对交付清单与卡内范围一一对应（4 证据文件），"
            "证据提交 f14b994 仅含白名单文件；checkpoint 未引用 C3 身份矩阵数字，"
            "无缺陷传导；3 个无关 untracked 未被吸收；结论与实测一致。"
        ),
        "clauses": [
            {"clause": "交付清单完整且与卡范围一致", "result": "pass",
             "evidence": "git show f14b994：仅 cgd1-precheck.md/cgd1-full-matrix-diff.md/"
                         "cgd1-attribution.md/cgd1-checkpoint.md"},
            {"clause": "checkpoint 不含 C3 数字（无缺陷传导）", "result": "pass",
             "evidence": "全文无 121,394/310,931/28.1%/71.9%"},
            {"clause": "提交可追溯", "result": "pass",
             "evidence": "commit f14b994 message 含 task_id；台账条目按 cgd3gap_close 模式"
                         "在 close 阶段追加"},
            {"clause": "仓库卫生", "result": "pass",
             "evidence": "无关 untracked deliverables/*_20261207.md 三件未纳入提交；"
                         "未触碰 EPIC 与其他卡"},
        ],
        "checks": COMMON_CHECKS + ["3 个无关 untracked 未被吸收"],
    },
]


def main() -> int:
    client = HttpDaemonRpcClient()
    results = []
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
            "overall": step["overall"],
            "attestation": step["attestation"],
            "clause_results": step["clauses"],
            "findings": step.get("findings", []),
            "view_manifest_hash": view_manifest_hash(step["step_id"], checks),
            "snapshot_id": SNAPSHOT_ID,
            "request_id": f"req-cgd1-reviewer-r1b-20261209-{idx:02d}",
            "lease_token": LEASE_TOKEN,
            "fencing_counter": FENCING,
            "identity": identity(),
        }
        res = client.call("verdict.submit", params)
        inner = res.get("result") or {}
        verdict_id = inner.get("verdict_id") or res.get("verdict_id")
        print(json.dumps({"step": step["name"], "overall": step["overall"],
                          "verdict_id": verdict_id,
                          "view_manifest_hash": params["view_manifest_hash"],
                          "ok": res.get("ok"), "error": res.get("error")},
                         ensure_ascii=False))
        results.append(res)
    return 0


if __name__ == "__main__":
    sys.exit(main())
