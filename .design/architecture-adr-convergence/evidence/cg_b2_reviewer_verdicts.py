#!/usr/bin/env python3
"""CG-B2（T-1796733220237-246c41cc）Reviewer 盲审 verdict 提交脚本。

独立复核对象：
- 工作树 diff：view_api.rs(+904/-1) / snapshot_state.rs(+171)
- 证据：10 个文件 sha256 逐一独立重算，与 evidence manifest 与 audit report 事件一致
- 独立重跑：cargo test --lib -- view_api snapshot_state → 99 passed / 0 failed
- 只读事件/步骤核验：4/4 steps done；4 次 report 携带 snapshot_id=fb4e594cfa220cf1
- 红线：零生产写入（探针均 mode=ro）、EPIC/D1/D3 未触碰、3 个无关 untracked 未吸收
"""
from __future__ import annotations

import hashlib
import json
import sys

sys.path.insert(0, "C:/git_work")

from callwarden.server.daemon_client import HttpDaemonRpcClient  # noqa: E402

TASK_ID = "T-1796733220237-246c41cc"
CONTRACT_ID = "TC-T-1796733220237-246c41cc"
CONTRACT_REVISION = 1
CONTRACT_HASH = "sha256:9f6946317ab4e637ea78b7b4fa503ea9094422b94c7d10307333e04334a4461b"
ROLE_CONTRACT_ID = "rcr-T-1796733220237-246c41cc-reviewer-r1"
ROLE_CONTRACT_REVISION = 1
ROLE_CONTRACT_HASH = "sha256:3e8debc9adca99d95e5e7cb25b53ff50e41fdf18a89a3f943dd353bcfef34f0b"
SNAPSHOT_ID = "fb4e594cfa220cf1"
LEASE_TOKEN = "8087c9f00f7d5564719558614c55f24b2c25d6f264f1d0a4863c658592cb353f"
FENCING = 1

AGENT_ID = "reviewer-adr-s3"
AGENT_INSTANCE_ID = "reviewer-adr-s3-inst1"
MODEL_ID = "DeepSeek-V4.1-Flash"
ROLE = "reviewer"
SESSION_ID = "reviewer-adr-s3-inst1"

EVIDENCE = [
    (".design/architecture-adr-convergence/evidence/cg-b2-precheck.md",
     "49c6571df62610e2189df88c36a22459a748ae7d44e1ba307afa4e9846c1d2bf"),
    (".design/architecture-adr-convergence/evidence/cg-b2-test.md",
     "c5125226b2a7900a04950449d3907289bce9d1ccb323a07eb7771b58b5b674ad"),
    (".design/architecture-adr-convergence/evidence/cg-b2-audit.md",
     "a703b9a690afe2e7362918805f44d928795e4b2e516ebad0a3d19e17b3df4749"),
    (".design/architecture-adr-convergence/evidence/cg-b2-evidence-manifest.md",
     "bac7799a16b6b1418ff8f47e921f87e0cc6f6ab4b8fe5beb8e177a65a5522ed9"),
    (".design/architecture-adr-convergence/evidence/cg_b2_test_probe.py",
     "dcde3d5de63c9bd459fbc07f9dd130199a49e397a10339facd9c685bc4dad909"),
    (".design/architecture-adr-convergence/evidence/cg_b2_probe.py",
     "588c199f1c22716308d4aec3b7a924a1ed751f283851ceaa9a01159292381e7e"),
    (".design/architecture-adr-convergence/evidence/cg_b2_probe2.py",
     "a7890752448c115a2ab57e6c7f07fda304e6ff6314bbe94c7bae850ec1a7d5fa"),
    (".design/architecture-adr-convergence/evidence/cg_b2_probe3.py",
     "9f1638b08c6118e77f83c300dd716e129c7e7a5579fa7721083d5cbe577517e3"),
    (".design/architecture-adr-convergence/evidence/cg_b2_probe_lease.py",
     "e55d25223e115551eb650cc7101321262410b0baf3d2d707ae234b21f91d1ba7"),
    (".design/architecture-adr-convergence/evidence/cg_b2_b1_events.py",
     "674f8b8b359183f1091c0a2acdd783ebb9cee4e51d30f8264f8721bb427f6527"),
]

COMMON_CHECKS = [
    "git status/diff 核对：仅 view_api.rs(+904/-1)/snapshot_state.rs(+171) 改动 + evidence 新增，"
    "均在卡内白名单；3 个无关 deliverable untracked 未吸收",
    "独立重算 10 份证据 SHA-256 全部与 evidence manifest / audit report 事件一致"
    "（audit 证据 bac7799a…）",
    "独立重跑 cargo test --lib -- view_api snapshot_state：99 passed / 0 failed"
    "（2665 filtered，view_api 30 + snapshot_state 69）",
    "只读事件核验：4/4 steps done；4 次 report（21700/21706/21711/21716）"
    "均携带 snapshot_id=fb4e594cfa220cf1；handoff 21719 为 executor→reviewer",
    "红线：graph.db/callwarden.db 零写入（探针全部 file:...?mode=ro）；"
    "EPIC T-1796108999469-6b442af4 与 D1/D3 未触碰",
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
        "runtime_hash": "trae-cgb2-reviewer",
    }


STEPS = [
    {
        "step_id": "S-1796733220366-2c145644",
        "name": "precheck",
        "attestation": (
            "盲审 precheck：独立核对 cutover-plan §5 B2 行验收"
            "「对拍差异 0；blast radius 集合级完全一致」与任务合同预先声明的数据面"
            "实测结论（K resolved_edges=0 / resolution_scopes=0 / file_versions=0 / "
            "file_symbol_versions=0 / test_runs=0；test_case_relations 表不存在；"
            "legacy tests/evolution 族仅 file_versions 有数据）；独立复算 precheck "
            "证据 sha256 一致；确认范围决策（impact 复用 blast_radius + K↔legacy "
            "身份两跳映射、tests 空等价、evolution 版本行计数 + Ok(None) 回落）与"
            "「查询路径零写、边物化归 G-D1-3」的冻结约束自洽，未越过 EPIC/D1/D3。"
        ),
        "clauses": [
            {"clause": "设计基线引用准确（B2 验收口径一致）", "result": "pass",
             "evidence": "cutover-plan L174 与合同 objective 逐字比对一致"},
            {"clause": "生产数据面实测结论可复核（只读 URI）", "result": "pass",
             "evidence": "cg_b2_probe*.py 全部 file:...?mode=ro，四切面缺口数值与 precheck 一致"},
            {"clause": "范围决策与冻结约束自洽", "result": "pass",
             "evidence": "precheck 明确边物化不入查询路径，归属 G-D1-3 全量重索引卡"},
            {"clause": "只读（零生产写入）", "result": "pass",
             "evidence": "precheck 报告前后 git status 仅证据新增，无库文件变更"},
        ],
        "checks": COMMON_CHECKS + ["只读核查：precheck 阶段无任何写操作"],
    },
    {
        "step_id": "S-1796733220367-2c206ec0",
        "name": "implement",
        "attestation": (
            "盲审实现：逐段复核 view_api.rs 新增区间（L991-1584）——LegacySymbolRow 与 "
            "load_legacy_symbol_index（symbols ⋈ file_instances、archived 排除、"
            "ORDER BY s.id ASC 保最小 id）、scan_view_maps（按 (rel_path,local_id) 升序"
            " 保确定性）、map_k_hash_to_legacy 两跳 fail-closed、impact_report（口径与 "
            "services/impact.rs 逐键对齐：max(0,min(MAX_DEPTH)) 钳制、layers 含第 0 层源、"
            "total_impacted=Σlayers、code_layer 仅直接调用者、by_layer=cross.*.len()、"
            "source_hash 透传请求 hash）、view_test_* 三模式空形状、"
            "evolution_defect_correlation（COUNT 口径与 legacy 初始 SQL 同构，且 "
            "file_instance_map.file_instance_id 为 PRIMARY KEY ⇒ 1:1 join 不放大计数）、"
            "parse_window_cutoff（复刻 ^\\s*(\\d+)\\s*([dwmy])\\s*$ 全匹配语义）、"
            "evolution_churn（相邻 total_lines 差值、len<2 前累加 changed_files、"
            "趋势桶取较新版本 parsed_at、churn_rate 四位小数）。snapshot_state.rs 新增 "
            "4 个 *_via_graph 切面，均以 open_graph_view_for_query 门控、Err 一律 "
            "Ok(None) 回落；四处 handler 接线（2429/2456/3143/3254）在 legacy 连接打开后"
            "按 level_allows 命中才尝试 K 层，未命中直接落回既有实现，生产默认行为不变。"
        ),
        "clauses": [
            {"clause": "impact 输出与 legacy 装配同形", "result": "pass",
             "evidence": "services/impact.rs L68-140 与 view_api.rs L1299-1311 键集/计数口径逐项比对"},
            {"clause": "回落契约覆盖四类不可产出", "result": "pass",
             "evidence": "impact 无源 hash/无同 QN/无 base snapshot/无 edges → Ok(None)（单测覆盖）"},
            {"clause": "handler 接线最小侵入且默认不变", "result": "pass",
             "evidence": "四处 level_allows 门控在既有 legacy 分支之前，Ok(None) 后走原实现"},
            {"clause": "白名单合规", "result": "pass",
             "evidence": "git diff --stat 仅两源文件 +1074/-1，无越界文件"},
        ],
        "checks": COMMON_CHECKS + ["实现独立核验：diff 逐段复核 + 接线路径 + 白名单"],
    },
    {
        "step_id": "S-1796733220367-2c2150ec",
        "name": "test",
        "attestation": (
            "盲审测试：独立重跑 cargo test --lib -- view_api snapshot_state → "
            "99 passed / 0 failed / 2665 filtered（view_api 30 + snapshot_state 69），"
            "与 test report 一致；复核 7 个新单测断言实质有效"
            "（impact 两层身份映射与 id 升序、depth=0 单层 total=1、四类 Ok(None)、"
            "tests 三模式空形状、defect_correlation 0 行回落 + 1 行计数、churn 10→25 "
            "行差值与 module_filter 不匹配回落、parse_window_cutoff 7 类非法输入）；"
            "生产只读探针 4/4 PASS 独立复算一致（两库 mode=ro，无写操作），"
            "证明当前生产数据面四切面必然回落 ⇒ 生产态差异 0。"
        ),
        "clauses": [
            {"clause": "焦点单测独立复现", "result": "pass",
             "evidence": "独立重跑 99 passed / 0 failed（2665 filtered）"},
            {"clause": "合成夹具覆盖三族装配口径", "result": "pass",
             "evidence": "7 个新单测断言逐条核对（层结构/身份/计数/回落/正则）"},
            {"clause": "生产只读回落验证成立", "result": "pass",
             "evidence": "cg_b2_test_probe.py 两库 mode=ro，四切面回落判定 4/4 PASS"},
            {"clause": "未覆盖项如实披露且归属明确", "result": "pass",
             "evidence": "temp copy 物化对拍归 G-D1-3、tests 关系表归 schema 卡、churn 首分支披露"},
        ],
        "checks": COMMON_CHECKS + ["独立重跑焦点单测一次，结果与 test 证据一致"],
    },
    {
        "step_id": "S-1796733220367-2c219868",
        "name": "audit",
        "attestation": (
            "盲审 audit：4/4 steps done（事件历史 21700/21706/21711/21716 四次 report "
            "只读核验，均带 snapshot fb4e594cfa220cf1）；audit 报告的 evidence_path/hash "
            "（cg-b2-evidence-manifest.md / sha256:bac7799a…）与任务事件逐字一致；"
            "10 份证据 sha256 独立重算全部一致；白名单核对通过（3 个无关 deliverable "
            "untracked 未吸收）；新增行无 TODO/FIXME/println!/dbg!；rustfmt 复核确认 "
            "B2 新增区间无格式偏差（仓库存量偏差位于 B1 及更早已提交区域，不属本卡）；"
            "红线核验：零生产写入、EPIC/D1/D3 未触碰；范围外事项（summary 族归 B3、"
            "关系表归 schema 卡、边物化归 G-D1-3）处置准确，无越权声明。回滚=git checkout "
            "纯增量成立。附加观察（不构成阻断）：impact_report 在确认 base snapshot/"
            "scope/edges 之前即加载 legacy 全量符号索引，K 层启用后单次查询有一定"
            "额外开销，可在后续性能卡优化；当前默认 legacy 源下不触发。"
        ),
        "clauses": [
            {"clause": "步骤完整性", "result": "pass",
             "evidence": "task_steps 4/4 done，无 failed/pending；report 事件 4 条快照一致"},
            {"clause": "证据 provenance 完整", "result": "pass",
             "evidence": "10/10 证据 hash 独立重算一致；audit report 的 path/hash 与事件逐字一致"},
            {"clause": "红线与回滚", "result": "pass",
             "evidence": "未动库文件、探针 mode=ro、纯增量可 git checkout 回退"},
            {"clause": "范围外事项处置", "result": "pass",
             "evidence": "summary 族/关系表/边物化分别归属 B3、schema 卡、G-D1-3，如实披露"},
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
            "request_id": f"req-cgb2-reviewer-pass-20261209-b-{idx:02d}",
            "lease_token": LEASE_TOKEN,
            "fencing_counter": FENCING,
            "identity": identity(),
        }
        res = client.call("verdict.submit", params)
        verdict_id = (res.get("result") or {}).get("verdict_id") or res.get("verdict_id")
        print(json.dumps({"step": step["name"], "verdict_id": verdict_id,
                          "view_manifest_hash": params["view_manifest_hash"],
                          "ok": res.get("ok")}, ensure_ascii=False))
        results.append({"step": step["name"], "res": res})
    return 0


if __name__ == "__main__":
    sys.exit(main())
