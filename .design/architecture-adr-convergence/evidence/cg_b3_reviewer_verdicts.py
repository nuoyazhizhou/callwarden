#!/usr/bin/env python3
"""CG-B3（T-1796749122061-92fe4e44）Reviewer 盲审 verdict 提交脚本。

独立复核对象：
- 工作树 diff：view_api.rs(+701/-15) / snapshot_state.rs(+171)
- 证据：7 份文件 sha256 逐一独立重算，与 evidence manifest 与 audit report 事件一致
- 独立重跑：cargo test --lib -- view_api snapshot_state → 105 passed / 0 failed
- 独立复算：cg_b3_test_probe.py → 五族全 fallback，verdict=PASS
- 只读事件核验（task_events）：4/4 steps done；report 事件 21749 携带 snapshot fb4e594cfa220cf1；
  handoff 事件 21752 为 executor→reviewer
- 红线：零生产写入（探针均 mode=ro + query_only）、EPIC/D1/D3 未触碰、3 个无关 untracked 未吸收
"""
from __future__ import annotations

import hashlib
import json
import sys

sys.path.insert(0, "C:/git_work")

from callwarden.server.daemon_client import HttpDaemonRpcClient  # noqa: E402

TASK_ID = "T-1796749122061-92fe4e44"
CONTRACT_ID = "TC-T-1796749122061-92fe4e44"
CONTRACT_REVISION = 1
CONTRACT_HASH = "sha256:73c17ec28e6e0072abf89bc71c2db0983a7036fbb778eca20c702b751d628514"
ROLE_CONTRACT_ID = "rcr-T-1796749122061-92fe4e44-reviewer-r1"
ROLE_CONTRACT_REVISION = 1
ROLE_CONTRACT_HASH = "sha256:3e8debc9adca99d95e5e7cb25b53ff50e41fdf18a89a3f943dd353bcfef34f0b"
SNAPSHOT_ID = "fb4e594cfa220cf1"
LEASE_TOKEN = "9511d32592f34da3315996adae91faa4480d707b9eb96fdfe4635d1316cb8a1c"
FENCING = 1

AGENT_ID = "reviewer-adr-s3"
AGENT_INSTANCE_ID = "reviewer-adr-s3-inst1"
MODEL_ID = "DeepSeek-V4.1-Flash"
ROLE = "reviewer"
SESSION_ID = "reviewer-adr-s3-inst1"

EVIDENCE = [
    (".design/architecture-adr-convergence/evidence/cg-b3-precheck.md",
     "cad0cf92d7673fe7b51c3962601471a268506e88bc69e703a7df2b2cc0fbad5d"),
    (".design/architecture-adr-convergence/evidence/cg-b3-test.md",
     "015ba63e28bf83a15ef7fc78d43042c228231034bcc376fd7fb4a4f4a0634d91"),
    (".design/architecture-adr-convergence/evidence/cg-b3-audit.md",
     "cfda1c5390a23121f2e205c9a1846dd40a5cd031002647c3388fed2f21a44927"),
    (".design/architecture-adr-convergence/evidence/cg-b3-evidence-manifest.md",
     "18cb3c0363be0ca2947548904253e8ce5f3af27fe873784539ff254a2b21877d"),
    (".design/architecture-adr-convergence/evidence/cg_b3_probe.py",
     "0c34fc063692e1eb565647b2ffcf67a77f25588f893ce749c5c7b8344921fb2e"),
    (".design/architecture-adr-convergence/evidence/cg_b3_test_probe.py",
     "4aa0e76c55c8f5451233edbf5acd2b791107fbee3e2937f7f8bde83c52335c64"),
    ("rust_ext/src/daemon/graph_store/view_api.rs",
     "cc85db11d00216b3c1980f56a6ac729ac4c2d6ca6e273d5ac49100c185926a6c"),
    ("rust_ext/src/daemon/snapshot_state.rs",
     "e3637d1be34fccb3ac85204541b1891fd9eeadd638373c4c341d6b46434a2629"),
]

COMMON_CHECKS = [
    "git status/diff 核对：仅 view_api.rs(+701/-15)/snapshot_state.rs(+171) 改动 + 4 个证据新增，"
    "均在卡内白名单；3 个无关 deliverable untracked 未吸收",
    "独立重算 8 份证据 SHA-256 全部与 evidence manifest 逐条一致"
    "（manifest sha256:18cb3c03…）",
    "独立重跑 cargo test --lib -- view_api snapshot_state：105 passed / 0 failed"
    "（2665 filtered；B2 基线 99 + 本卡 6）",
    "独立复算 cg_b3_test_probe.py：k_ready_scopes=[] / k_resolved_edges=0 / "
    "k_symbol_depth_ge0=0 / k_comments=0；五族全 fallback，verdict=PASS",
    "只读事件核验（task_events）：4/4 steps done；report 事件 21749 带 snapshot fb4e594cfa220cf1；"
    "handoff 21752 为 executor→reviewer",
    "红线：graph.db/callwarden.db 零写入（探针 mode=ro + query_only）；"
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
        "runtime_hash": "trae-cgb3-reviewer",
    }


STEPS = [
    {
        "step_id": "S-1796749122080-94201a28",
        "name": "precheck",
        "attestation": (
            "盲审 precheck：独立核对 cutover-plan §5 B3 行验收「对拍差异 0」与合同预先声明的"
            "数据面结论，并回读 query_compat_handlers.rs 五族 SQL 确认依赖真实存在——"
            "top_callers/heatmap 依赖 call_versions（对应 K resolved_edges+ready scope）、"
            "orphan 依赖「全量符号集−被调集合」、deepest 依赖 fsv.depth、"
            "comment_coverage 依赖 symbol_contents.has_comment；"
            "独立重算 precheck 证据 sha256 一致；确认「五族不可等价产出统一 Ok(None)」"
            "与「查询路径零写、边物化归 G-D1-3」的冻结约束自洽，未越过 EPIC/D1/D3。"
        ),
        "clauses": [
            {"clause": "设计基线引用准确（B3 验收口径一致）", "result": "pass",
             "evidence": "cutover-plan §5 B3 行与合同 objective 逐字比对一致"},
            {"clause": "legacy 五族 SQL 依赖判定可复核", "result": "pass",
             "evidence": "query_compat_handlers.rs L36-501 五 handler 的 FROM/JOIN/WHERE 逐条比对"},
            {"clause": "数据面实测结论可复核（只读 URI）", "result": "pass",
             "evidence": "cg_b3_probe.py 全 mode=ro；ready scope=0 / depth 恒 -1 / comments=0 与 precheck 一致"},
            {"clause": "只读（零生产写入）", "result": "pass",
             "evidence": "precheck 阶段 git status 仅证据新增，无库文件变更"},
        ],
        "checks": COMMON_CHECKS + ["只读核查：precheck 阶段无任何写操作"],
    },
    {
        "step_id": "S-1796749122081-9422c048",
        "name": "implement",
        "attestation": (
            "盲审实现：逐段复核 view_api.rs 新增区间——legacy_like_pattern 与 query_compat 的"
            "replace 链同构（仅转义 \\ 与 %，_ 保留通配）；legacy_like_match 用 DP 复刻 SQLite LIKE"
            "（%/_/\\ + 仅 ASCII 折叠）；ready_snapshot_scope_id 把 B1/B2 既有 scope 查询收敛为单一入口"
            "（行为不变，B1/B2 用例仍全绿）；load_view_edges 按 caller_path_id ∈ workspace 视图过滤"
            "（legacy call_versions 归属调用所在文件）；load_view_edge_identities 端点缺失即 Ok(None)"
            "不静默丢行；top_callers 计数口径 COUNT(DISTINCT caller)/COUNT(*) 与 legacy 同构并补确定性"
            "并列排序（非语义变更，已注释）；call_heatmap 保留 legacy 同文件 join 口径"
            "（caller_path_id == callee_path_id）并注释成因；orphan/deepest 用 BTreeSet 复刻 DISTINCT 与"
            " legacy ORDER BY；comment_coverage 恒 Ok(None) 并注明缺口 G-B3-3。snapshot_state.rs 五处"
            " level_allows 门控在既有 legacy 分支之前，Ok(None)/未命中直接落回原有实现，"
            "find_uncovered_functions 走 _ => None 不拦截 ⇒ 生产默认行为不变。"
        ),
        "clauses": [
            {"clause": "五视图齐备且口径与 legacy 同形", "result": "pass",
             "evidence": "view_api.rs CG-B3 节 5 函数 + LIKE 复刻逐段比对 query_compat_handlers"},
            {"clause": "回落契约覆盖五类不可产出", "result": "pass",
             "evidence": "无 ready scope/边集空/端点缺失/depth<0/注释无源 → Ok(None)（单测覆盖）"},
            {"clause": "handler 接线最小侵入且默认不变", "result": "pass",
             "evidence": "五处门控在 open_query_connection 之前，None 后走原 match 分支"},
            {"clause": "白名单合规", "result": "pass",
             "evidence": "git diff --stat 仅两源文件 +872/-15，无越界文件"},
        ],
        "checks": COMMON_CHECKS + ["实现独立核验：diff 逐段复核 + 接线路径 + 白名单"],
    },
    {
        "step_id": "S-1796749122081-94297a28",
        "name": "test",
        "attestation": (
            "盲审测试：独立重跑 cargo test --lib -- view_api snapshot_state → 105 passed / 0 failed / "
            "2665 filtered（B2 基线 99 + 本卡 6），与 test report 一致；复核 6 个新单测断言实质有效"
            "（LIKE 语义 6 类边界、top_callers 2 类边聚合与过滤、heatmap 同文件口径两分支 + 非法 "
            "group_by、orphan 排除被调集合 + module_filter、deepest depth<0 回落与物化后排序、"
            "无 ready scope 四族回落 + comment_coverage 恒 None）；独立复算生产只读探针 → "
            "五族全 fallback / verdict=PASS，且 legacy 侧 orphan=17203、deepest=83、"
            "comment-coverage=22078（非空）⇒ K 原生空集必不等价，回落即等价。"
        ),
        "clauses": [
            {"clause": "焦点单测独立复现", "result": "pass",
             "evidence": "独立重跑 105 passed / 0 failed（2665 filtered）"},
            {"clause": "合成夹具覆盖五族装配口径", "result": "pass",
             "evidence": "6 个新单测断言逐条核对（LIKE/计数/同文件口径/DISTINCT/排序/回落）"},
            {"clause": "生产只读回落验证成立", "result": "pass",
             "evidence": "独立复算 cg_b3_test_probe.py：全 fallback，diff_zero_by_construction=true"},
            {"clause": "未覆盖项如实披露且归属明确", "result": "pass",
             "evidence": "边物化/depth 归 G-D1-3、注释列归 CG-C3、kind 词表 G-B3-4 已披露"},
        ],
        "checks": COMMON_CHECKS + ["独立重跑焦点单测与回落探针各一次，结果与 test 证据一致"],
    },
    {
        "step_id": "S-1796749122081-942a7810",
        "name": "audit",
        "attestation": (
            "盲审 audit：4/4 steps done（task_events 只读核验：report 事件 21749 带 snapshot "
            "fb4e594cfa220cf1，handoff 21752 为 executor→reviewer）；audit 报告的 evidence_path/hash "
            "（cg-b3-evidence-manifest.md / sha256:18cb3c03…）与任务事件逐字一致；8 份证据 sha256 "
            "独立重算全部一致；白名单核对通过（3 个无关 deliverable untracked 未吸收）；"
            "新增行无 TODO/FIXME/println!/dbg!；cargo fmt 复核确认 B3 新增区间无格式偏差"
            "（仓库存量偏差位于更早已提交区域，不属本卡）；红线核验：零生产写入、"
            "EPIC/D1/D3 未触碰；范围外事项（边物化与 depth→G-D1-3、注释列→CG-C3/schema、"
            "kind 词表→G-B3-4、find_uncovered_functions 不在 B3 行）处置准确，无越权声明。"
            "回滚=git checkout 两文件 + 删除证据纯增量成立。"
            "附加观察（不构成阻断）：五族命令名未登记进 GRAPH_CAPABLE_COMMANDS，灰度门控恒 false，"
            "与 B1/B2 一致，放量需后续灰度卡统一登记；legacy heatmap 同文件 join 口径若被判定为缺陷，"
            "应另开缺陷卡同时修改两侧，不宜在切库卡内单边修正。"
        ),
        "clauses": [
            {"clause": "步骤完整性", "result": "pass",
             "evidence": "task_steps 4/4 done，无 failed/pending；report 事件 21749 快照一致"},
            {"clause": "证据 provenance 完整", "result": "pass",
             "evidence": "8/8 证据 hash 独立重算一致；audit report 的 path/hash 与事件逐字一致"},
            {"clause": "红线与回滚", "result": "pass",
             "evidence": "未动库文件、探针 mode=ro+query_only、纯增量可 git checkout 回退"},
            {"clause": "范围外事项处置", "result": "pass",
             "evidence": "边物化/注释列/kind 词表/find_uncovered 分别归属 G-D1-3、CG-C3、G-B3-4、不在范围"},
        ],
        "checks": COMMON_CHECKS + ["审计核查：范围外事项转交边界准确，无越权关闭"],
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
            "request_id": f"req-cgb3-reviewer-pass-20261209-b-{idx:02d}",
            "lease_token": LEASE_TOKEN,
            "fencing_counter": FENCING,
            "identity": identity(),
        }
        res = client.call("verdict.submit", params)
        verdict_id = (res.get("result") or {}).get("verdict_id") or res.get("verdict_id")
        print(json.dumps({
            "step": step["name"],
            "verdict_id": verdict_id,
            "view_manifest_hash": params["view_manifest_hash"],
            "ok": res.get("ok"),
            "error": res.get("error"),
        }, ensure_ascii=False))
    return 0


if __name__ == "__main__":
    sys.exit(main())
