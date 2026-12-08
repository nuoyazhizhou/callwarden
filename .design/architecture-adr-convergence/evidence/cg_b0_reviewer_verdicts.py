#!/usr/bin/env python3
"""CG-B0（T-1796709865455-6eefecb0）Reviewer 盲审 verdict 提交脚本。

独立复核对象：
- 证据提交 7cd9fec（7 files, +748：3 源码 + 4 证据，message 内嵌 task_id）
- 台账提交 9f16f47（追加 t1796709865455_cgb0_delivery_20261208 entry）
- 独立核验：DDL 逐字比对 schema.rs:236-245 与 cutover-plan §9 决策 1 一致；
  独立重跑 cargo test --lib -- file_instance_map → 7 passed/0 failed；
  证据 SHA-256 4/4 与 report 事件（21640/21645/21650/21655）一致；
  只读查询 task_steps 4/4 done；inbound handoff matches_current_routing=true。
"""
from __future__ import annotations

import hashlib
import json
import sys

sys.path.insert(0, "C:/git_work")

from callwarden.server.daemon_client import HttpDaemonRpcClient  # noqa: E402

TASK_ID = "T-1796709865455-6eefecb0"
CONTRACT_ID = "TC-T-1796709865455-6eefecb0"
CONTRACT_REVISION = 1
CONTRACT_HASH = "sha256:30bb7350421cde0879f2e073000e1fb34fe76cf8d04480f08571e2a80b0e0f3e"
ROLE_CONTRACT_ID = "rcl-T-1796709865455-6eefecb0-reviewer"
ROLE_CONTRACT_REVISION = 1
ROLE_CONTRACT_HASH = "sha256:3e8debc9adca99d95e5e7cb25b53ff50e41fdf18a89a3f943dd353bcfef34f0b"
SNAPSHOT_ID = "6d5c6ee1b5566ac4"
LEASE_TOKEN = "2e0ee68af428189fd8d34a97db757224133abbb202e7b013556093c6282e4d3a"
FENCING = 2

AGENT_ID = "reviewer-adr-s3"
AGENT_INSTANCE_ID = "reviewer-adr-s3-inst1"
MODEL_ID = "DeepSeek-V4.1-Flash"
ROLE = "reviewer"
SESSION_ID = "reviewer-adr-s3-20261203"

EVIDENCE_COMMIT = "7cd9fec36bc00843af594e4ba7bac778849964e7"
LEDGER_COMMITS = ["9f16f47db64009fb12ab8314d2e65c8abb242c10"]
EVIDENCE = [
    (".design/architecture-adr-convergence/evidence/cg-b0-precheck.md",
     "0749a99722af61b640c43481f31eedf2dfdd10c6feaf4db4b33fed3c2e0745d3"),
    (".design/architecture-adr-convergence/evidence/cg-b0-build.md",
     "5a57c3bf020c6c78732b711a0cd29904b18077d9d192881d8e77fe9c6e852f4a"),
    (".design/architecture-adr-convergence/evidence/cg-b0-verify.md",
     "16fee5738d3cb6ff1cd3e3a10a5dd5ddf1bf8c625fe172f3f90ac4c90e8ab1c8"),
    (".design/architecture-adr-convergence/evidence/cg-b0-checkpoint.md",
     "37284018c84215712495613bd551e9282b60cbd5e51de1f70b7f9ddd10e48e0c"),
]

COMMON_CHECKS = [
    "git show --stat 7cd9fec：7 files, +748/-0（3 源码 + 4 证据），message 内嵌 task_id",
    "独立重算证据 SHA-256 4/4 与 report 事件一致（0749a997/5a57c3bf/16fee573/37284018）",
    "DDL 逐字比对 schema.rs:236-245 与 cutover-plan §9 决策 1 完全一致（UNIQUE(workspace_id,path_id)、archived DEFAULT 0、不扩 file_versions）",
    "独立重跑 cargo test --lib -- file_instance_map：7 passed/0 failed（2743 filtered, 0.07s）",
    "只读查询 task_steps：4/4 done；daemon workflow_status=review_pending，inbound handoff matches_current_routing=true",
    "红线：graph.db/cas.db 未触碰、零生产写入、EPIC T-1796108999469-6b442af4 与 D1/D3 未动",
]


def canonical_json(obj) -> str:
    return json.dumps(obj, sort_keys=True, separators=(",", ":"), ensure_ascii=False)


def view_manifest_hash(step_id: str, checks: list[str]) -> str:
    manifest = {
        "task_id": TASK_ID,
        "step_id": step_id,
        "code_commits": [EVIDENCE_COMMIT, *LEDGER_COMMITS],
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
        "runtime_hash": "trae-cgb0-reviewer",
    }


STEPS = [
    {
        "step_id": "S-1796709865485-70ad9368",
        "name": "precheck",
        "attestation": (
            "盲审 precheck：核对设计基线与现状。cutover-plan §9 决策 1 冻结 DDL"
            "（file_instance_map + idx_fim_ws_path，UNIQUE(workspace_id,path_id)，不扩 file_versions）"
            "已核对原文；现状 rust_ext 0 落地复核成立；旧库 file_instances 无 archived 列、"
            "口径=status='archived'（admin_handlers.rs:453 同口径）；ensure_graph_schema 在 "
            "graph.db 打开时执行（cas.rs:450/blob_store.rs:206）。范围切分正确：RPC 接线与"
            "生产回填明确范围外（分别交 A2 RPC 卡与全量重索引卡）。零生产写入复核成立。"
        ),
        "clauses": [
            {"clause": "设计基线引用准确（DDL 冻结原文一致）", "result": "pass",
             "evidence": "precheck §1/§2 与 cutover-plan §9 决策 1 逐字比对一致"},
            {"clause": "现状判定准确（rust_ext 0 落地）", "result": "pass",
             "evidence": "交付前 tree Grep file_instance_map/FILE_INSTANCE_MAP 0 命中"},
            {"clause": "范围边界正确（RPC/回填不在本卡）", "result": "pass",
             "evidence": "precheck 实现范围与范围外划分清晰，分别指向 A2 RPC 卡与全量重索引卡"},
            {"clause": "只读（零生产写入）", "result": "pass",
             "evidence": "precheck 报告前 git status 仅新增证据文件"},
        ],
        "checks": COMMON_CHECKS + ["只读核查：precheck 阶段无任何写操作"],
    },
    {
        "step_id": "S-1796709865489-70efd070",
        "name": "implement",
        "attestation": (
            "盲审实现：独立 git show --stat 7cd9fec = 7 files +748（3 源码 + 4 证据），"
            "message 内嵌 task_id；DDL 逐字比对（schema.rs:236-245）与决策 1 完全一致"
            "（UNIQUE(workspace_id,path_id)、archived DEFAULT 0、不扩 file_versions）；"
            "ensure_graph_schema 链序 K→FIM→H→FTS（schema.rs:471-473）；"
            "migration/file_instance_map.rs 回填幂等（INSERT OR IGNORE）+ 未解析不中断 + "
            "不变量 fail-closed；白名单合规（仅 schema.rs/mod.rs/file_instance_map.rs + 证据）。"
        ),
        "clauses": [
            {"clause": "DDL 与决策 1 逐字一致", "result": "pass",
             "evidence": "schema.rs:236-245 独立比对（CREATE TABLE/INDEX 原文一致）"},
            {"clause": "不扩 file_versions（列与旧库一致）", "result": "pass",
             "evidence": "交付 diff 未触碰 file_versions 定义（H 层冻结保持）"},
            {"clause": "回填幂等 + 未解析不中断", "result": "pass",
             "evidence": "backfill_is_idempotent / backfill_maps_all_resolvable_instances 独立重跑绿"},
            {"clause": "不变量校验 fail-closed", "result": "pass",
             "evidence": "invariant_fails_on_unmapped_file_versions / invariant_fails_on_dangling_path_id 独立重跑绿"},
            {"clause": "白名单合规", "result": "pass",
             "evidence": "git show --stat 仅 schema.rs/mod.rs/file_instance_map.rs + 4 证据，无越界文件"},
        ],
        "checks": COMMON_CHECKS + ["实现独立核验：DDL 逐字 + 链序 + 白名单"],
    },
    {
        "step_id": "S-1796709865489-70f170d8",
        "name": "test",
        "attestation": (
            "盲审测试：独立重跑 cargo test --lib -- file_instance_map → "
            "7 passed/0 failed/2743 filtered（schema 1 + migration 6），与 test 证据一致；"
            "覆盖 DDL 索引/UNIQUE、archived 默认、幂等回填、不变量 fail-closed、源不可读。"
            "既有失败 compare_uses_governance_baseline_and_tolerance 经 git stash 基线复现披露，"
            "与本卡无关（本卡未触碰 handlers/*）。"
        ),
        "clauses": [
            {"clause": "焦点单测独立复现", "result": "pass",
             "evidence": "独立重跑 7 passed/0 failed（2743 filtered, 0.07s）"},
            {"clause": "覆盖正负验收", "result": "pass",
             "evidence": "UNIQUE 拒绝、跨 workspace 同 path 允许、archived 默认、幂等、不变量两向、源不可读"},
            {"clause": "既有失败披露真实", "result": "pass",
             "evidence": "git stash 基线复现同一失败（left Bool(true)/right false），未触碰 handlers/*"},
        ],
        "checks": COMMON_CHECKS + ["独立重跑焦点单测一次，结果与 test 证据一致"],
    },
    {
        "step_id": "S-1796709865489-70f22eb0",
        "name": "audit",
        "attestation": (
            "盲审 audit：4/4 steps done（task_steps 只读核验）；6 项验收逐项对应"
            "（DDL 逐字/索引/UNIQUE/不扩 file_versions/幂等回填/不变量校验）；"
            "红线核验：未动库文件、零生产写入、未触碰 EPIC/D1/D3；生产建表随 daemon 重启"
            "自动生效（ensure_graph_schema），数据回填交全量重索引卡、RPC 接线范围外——"
            "边界处置准确。回滚=git revert 纯增量成立。"
        ),
        "clauses": [
            {"clause": "交付范围与验收逐项对应", "result": "pass",
             "evidence": "checkpoint §1/§2 与独立核验一致（6 项验收）"},
            {"clause": "步骤完整性", "result": "pass",
             "evidence": "只读查询 task_steps：4/4 done，无 failed/pending"},
            {"clause": "红线与回滚", "result": "pass",
             "evidence": "未动库文件/零生产写入；git revert 可整体回退（纯增量）"},
            {"clause": "范围外事项处置", "result": "pass",
             "evidence": "RPC 接线（A2 卡）、生产回填（重索引卡）均明确转交，无越权声明"},
        ],
        "checks": COMMON_CHECKS + ["审计核查：范围外事项转交边界准确，无越权关闭"],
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
            "overall": "pass",
            "attestation": step["attestation"],
            "clause_results": step["clauses"],
            "findings": step.get("findings", []),
            "view_manifest_hash": view_manifest_hash(step["step_id"], checks),
            "snapshot_id": SNAPSHOT_ID,
            "request_id": f"req-cgb0-reviewer-pass-20261208-{idx:02d}",
            "lease_token": LEASE_TOKEN,
            "fencing_counter": FENCING,
            "identity": identity(),
        }
        res = client.call("verdict.submit", params)
        verdict_id = (res.get("result") or {}).get("verdict_id") or res.get("verdict_id")
        print(json.dumps({"step": step["name"], "verdict_id": verdict_id,
                          "view_manifest_hash": params["view_manifest_hash"],
                          "ok": res.get("ok")}, ensure_ascii=False))
        results.append(res)
    print(json.dumps(results, ensure_ascii=False)[:800])
    return 0


if __name__ == "__main__":
    sys.exit(main())
