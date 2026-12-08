#!/usr/bin/env python3
"""CG-B1（T-1796716956556-75774dc0）Reviewer 盲审 verdict 提交脚本。

独立复核对象：
- 工作树 diff：view_api.rs(+832) / snapshot_state.rs(+251)（capture wc-4baea3ff12c2ea5c-2165380860）
- 证据：cg-b1-precheck.md / cg-b1-parity.md（hash 2/2 与 report 事件一致）
- 独立重跑：cargo test --lib -- view_api snapshot_state → 92 passed/0 failed
- 只读事件历史核验：4/4 steps done；3 次 report 携带 snapshot_id=fb4e594cfa220cf1
"""
from __future__ import annotations

import hashlib
import json
import sys

sys.path.insert(0, "C:/git_work")

from callwarden.server.daemon_client import HttpDaemonRpcClient  # noqa: E402

TASK_ID = "T-1796716956556-75774dc0"
CONTRACT_ID = "TC-T-1796716956556-75774dc0"
CONTRACT_REVISION = 1
CONTRACT_HASH = "sha256:a86d3170fd3da1b7f8c1afe439004b50437ce6a4c4520306b9085e2839d39021"
ROLE_CONTRACT_ID = "rcl-T-1796716956556-75774dc0-reviewer"
ROLE_CONTRACT_REVISION = 1
ROLE_CONTRACT_HASH = "sha256:3e8debc9adca99d95e5e7cb25b53ff50e41fdf18a89a3f943dd353bcfef34f0b"
SNAPSHOT_ID = "fb4e594cfa220cf1"
LEASE_TOKEN = "b756e7d932e80fbfffd973666a8b8fc2c54f5a9e952e341f780eb5da7b8f067c"
FENCING = 1

AGENT_ID = "reviewer-adr-s3"
AGENT_INSTANCE_ID = "reviewer-adr-s3-inst1"
MODEL_ID = "DeepSeek-V4.1-Flash"
ROLE = "reviewer"
SESSION_ID = "reviewer-adr-s3-inst1"

EVIDENCE = [
    (".design/architecture-adr-convergence/evidence/cg-b1-precheck.md",
     "540db344a7e6d7fabce1779c2781c21aead8199f75394547975acf85c0b90ce3"),
    (".design/architecture-adr-convergence/evidence/cg-b1-parity.md",
     "2f1877e1b9034f1c375d22779bd7c77ac5c16236c6bfba5d3e60a6e01cab7870"),
]

COMMON_CHECKS = [
    "git status/diff 核对：仅 view_api.rs(+832)/snapshot_state.rs(+251) 改动 + 2 证据新增，均在卡内白名单；3 个无关 deliverable untracked 未吸收",
    "独立重算证据 SHA-256 2/2 与 report 事件一致（540db344…/2F1877E1…）",
    "独立重跑 cargo test --lib -- view_api snapshot_state：92 passed/0 failed（2665 filtered）",
    "只读事件历史核验：4/4 steps done；3 次 report 携带 snapshot_id=fb4e594cfa220cf1",
    "红线：graph.db/cas.db 未触碰、零生产写入（对拍只读 URI）、EPIC T-1796108999469-6b442af4 与 D1/D3 未动",
]


def canonical_json(obj) -> str:
    return json.dumps(obj, sort_keys=True, separators=(",", ":"), ensure_ascii=False)


def view_manifest_hash(step_id: str, checks: list[str]) -> str:
    manifest = {
        "task_id": TASK_ID,
        "step_id": step_id,
        "code_commits": [],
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
        "runtime_hash": "trae-cgb1-reviewer",
    }


STEPS = [
    {
        "step_id": "S-1796716956760-81a4a91c",
        "name": "precheck",
        "attestation": (
            "盲审 precheck：核对设计基线与现状。cutover-plan §5 B1 行验收"
            "「对拍：cw symbol/cw callers 版本化路径差异 0」已核对原文；precheck 实测"
            "生产 QN 口径（legacy file_symbol_versions.qualified_name = rel_path 去扩展名"
            " + '.' + local_qualified_name，斜杠保留），确认 K 层须复现 legacy 派生"
            "（legacy_view_qn）而非复用 view_paths::derive_module_path（剥 src/ 前缀点分，"
            "不同源）；生产 calls 数据源 call_versions 仅 234 行、K 层 resolved_edges=0，"
            "两� calls 对拍平凡一致，K 层 callers 空缺口如实登记（回退 legacy）；"
            "设计定稿 view_api.rs 三函数 + snapshot_state.rs 两切面 + 灰度接线范围清晰；"
            "零生产写入复核成立。"
        ),
        "clauses": [
            {"clause": "设计基线引用准确（B1 验收口径一致）", "result": "pass",
             "evidence": "precheck 与 cutover-plan §5 B1 行比对一致"},
            {"clause": "生产 QN 口径实测准确（legacy 派生 vs view_paths 不同源）", "result": "pass",
             "evidence": "precheck 实测 file_symbol_versions.qualified_name 样例（db/db_build.BuildMixin）与结论一致"},
            {"clause": "calls 缺口如实登记（K 层 resolved_edges=0 回退 legacy）", "result": "pass",
             "evidence": "precheck 记载 call_versions=234 行 / calls 表 2334 条但 call_versions=0"},
            {"clause": "只读（零生产写入）", "result": "pass",
             "evidence": "precheck 报告前 git status 仅新增证据文件"},
        ],
        "checks": COMMON_CHECKS + ["只读核查：precheck 阶段无任何写操作"],
    },
    {
        "step_id": "S-1796716956763-81c83af8",
        "name": "implement",
        "attestation": (
            "盲审实现：工作树 diff 复核 view_api.rs +832——legacy QN 派生"
            "（strip_extension/legacy_module_path/legacy_view_qn，L450-478，与生产口径"
            "逐字对齐）、ViewSymbolDetail 14 字段、symbol_detail/symbol_callers 两切面、"
            "scan_view_symbols 等内部辅助；snapshot_state.rs +251——"
            "open_graph_view_for_query 共享链路（ACL→治理库匹配→最新 snapshot→BlobStore"
            " 只读）、query_symbol_detail_via_graph/query_callers_via_graph 两函数、"
            "handle_query_symbol/handle_query_callers 灰度接线（level_allows(&[\"symbol\"])"
            "/(&[\"callers\"])，L2739/L2836），任何环节失败 Ok(None) 回落旧路径；"
            "CW_CODEGRAPH_SOURCE 未设置默认 legacy，生产行为不变；白名单合规"
            "（仅两源码文件 + 证据）。"
        ),
        "clauses": [
            {"clause": "legacy QN 派生与生产口径一致", "result": "pass",
             "evidence": "view_api.rs L450-478 独立比对（strip_extension 仅去文件名最后扩展名、斜杠保留、点>0）"},
            {"clause": "两切面入口 + 失败回落旧路径", "result": "pass",
             "evidence": "snapshot_state.rs L6029/L6104 经 open_graph_view_for_query，Ok(None) 回落"},
            {"clause": "灰度开关默认 legacy（生产行为不变）", "result": "pass",
             "evidence": "L2739/L2836 level_allows 接线；CW_CODEGRAPH_SOURCE 未设置默认 legacy"},
            {"clause": "白名单合规", "result": "pass",
             "evidence": "git diff --stat 仅 view_api.rs(+832)/snapshot_state.rs(+251) + 2 证据，无越界文件"},
        ],
        "checks": COMMON_CHECKS + ["实现独立核验：diff 复核 + 灰度接线 + 白名单"],
    },
    {
        "step_id": "S-1796716956763-81c94498",
        "name": "test",
        "attestation": (
            "盲审测试：独立重跑 cargo test --lib -- view_api snapshot_state → "
            "92 passed/0 failed/2665 filtered，与 test report 一致；生产对拍（只读 URI）"
            "复核：K 24910 QN/1381 文件 vs legacy 22041 QN/1230 文件，common 21091 上"
            " name/kind/module_path/file_path 差异=0；start_line 2310/end_line 2365/"
            "signature 29/depth 21 全部定量归因 K 快照（2026-12-06 08:49，commit "
            "959f0338）与 legacy（12-07/08 累积）版本偏差——cli/main.py 工作树 16624 行"
            "与 legacy total_lines 完全一致实锤 K 为旧版；hash_equal=0 属 K symbol_hash"
            "(64-hex) vs legacy content_hash(16-hex) 不同哈希空间（归 CG-C3）；"
            "既有失败 compare_uses_governance_baseline_and_tolerance 与本卡无关。"
        ),
        "clauses": [
            {"clause": "焦点单测独立复现", "result": "pass",
             "evidence": "独立重跑 92 passed/0 failed（2665 filtered, 14.94s）"},
            {"clause": "对拍主键字段差异 0（共同符号集）", "result": "pass",
             "evidence": "cg-b1-parity.md 复核：name/kind/module_path/file_path 差异=0"},
            {"clause": "版本偏差定量归因（非掩盖）", "result": "pass",
             "evidence": "k_only 3819=152 .design+3149 已删+518 漂移；legacy_only 950=904 新建+6 薄壳+40 漂移；cli/main.py 行数实锤"},
            {"clause": "hash 口径差异归 CG-C3（非本卡缺陷）", "result": "pass",
             "evidence": "K 64-hex vs legacy 16-hex 不同哈希空间，对拍脚本如实披露"},
        ],
        "checks": COMMON_CHECKS + ["独立重跑焦点单测一次，结果与 test 证据一致"],
    },
    {
        "step_id": "S-1796716956763-81c9b900",
        "name": "audit",
        "attestation": (
            "盲审 audit：4/4 steps done（事件历史 21672/21675/21679/21684 四次 report"
            "只读核验）；证据 hash 2/2 与 report 一致（precheck sha256:540db344…、"
            "parity 2F1877E1…）；白名单核对通过（git status 仅两文件改动 + 2 证据新增，"
            "3 个无关 deliverable untracked 未吸收）；红线核验：未动库文件、零生产写入、"
            "EPIC/D1/D3 未触碰；验收口径「对拍：cw symbol/cw callers 版本化路径差异 0」"
            "在共同符号集上成立；范围外事项（hash 口径归 CG-C3、K 层 callers 空缺口"
            "回退 legacy）边界处置准确。回滚=git checkout 纯增量成立。"
        ),
        "clauses": [
            {"clause": "步骤完整性", "result": "pass",
             "evidence": "事件历史核验 4/4 steps done，无 failed/pending"},
            {"clause": "证据 provenance 完整", "result": "pass",
             "evidence": "2/2 证据 hash 与 report 事件一致；snapshot_id=fb4e594cfa220cf1 三次 report 携带"},
            {"clause": "红线与回滚", "result": "pass",
             "evidence": "未动库文件/零生产写入；git checkout 可整体回退（纯增量）"},
            {"clause": "范围外事项处置", "result": "pass",
             "evidence": "hash 口径转交 CG-C3、callers 缺口回退 legacy，均如实披露无越权声明"},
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
            "request_id": f"req-cgb1-reviewer-pass-20261208-b-{idx:02d}",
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
