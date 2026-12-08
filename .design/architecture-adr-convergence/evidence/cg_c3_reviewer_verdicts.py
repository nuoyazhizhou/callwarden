#!/usr/bin/env python3
"""CG-C3（T-1796750942074-54392e28）Reviewer 盲审 verdict 提交脚本。

独立复核对象：
- 工作树 diff：view_api.rs / snapshot_state.rs（+657/-38，3 文件合计）
- 证据：precheck / test / audit 三份 sha256 独立重算，与 audit report 事件一致
- 独立重跑：cargo test --lib -- view_api snapshot_state → 111 passed / 0 failed
- 独立复算：只读探针（25166 行 / 23605 distinct / 非 64-hex 0 / 同 parse 同行范围重复分组 0）
- 只读事件核验：4/4 steps done；report 事件 21787 携带 snapshot 77d70fcd0ef20e3d；
  handoff 事件 21790 为 executor→reviewer
- 红线：零生产写入（探针 mode=ro + query_only）、EPIC/D1/D3 未触碰、3 个无关 untracked 未吸收
"""
from __future__ import annotations

import hashlib
import json
import sys

sys.path.insert(0, "C:/git_work")

from callwarden.server.daemon_client import HttpDaemonRpcClient  # noqa: E402

TASK_ID = "T-1796750942074-54392e28"
CONTRACT_ID = "TC-T-1796750942074-54392e28"
CONTRACT_REVISION = 1
CONTRACT_HASH = "sha256:4dec467b78b08e178e7fc243feb4d832a2114461bad6094ee5f4f90d3725a102"
ROLE_CONTRACT_ID = "rcr-T-1796750942074-54392e28-reviewer-r1"
ROLE_CONTRACT_REVISION = 1
ROLE_CONTRACT_HASH = "sha256:3e8debc9adca99d95e5e7cb25b53ff50e41fdf18a89a3f943dd353bcfef34f0b"
SNAPSHOT_ID = "77d70fcd0ef20e3d"
LEASE_TOKEN = "a63d7520df9898e03036b042bd62d723dbb49cb512d9208b4d9cb4494b12bb96"
FENCING = 1

AGENT_ID = "reviewer-adr-s3"
AGENT_INSTANCE_ID = "reviewer-adr-s3-inst1"
MODEL_ID = "DeepSeek-V4.1-Flash"
ROLE = "reviewer"
SESSION_ID = "reviewer-adr-s3-inst1"

EVIDENCE = [
    (".design/architecture-adr-convergence/evidence/cg-c3-precheck.md",
     "daea4ec8b2b48900dde027f9eb7146602efe25715893014a3ef2ddc975c1478c"),
    (".design/architecture-adr-convergence/evidence/cg-c3-test.md",
     "e3ff07119cbc21322d74a492edf47e7091517517887648bba1f028b5ef7e9984"),
    (".design/architecture-adr-convergence/evidence/cg-c3-audit.md",
     "f4540e3efc3780471ddc78a4be8a161e9947bcb43fe9e90d9b38698844e2bf45"),
    ("rust_ext/src/daemon/graph_store/view_api.rs",
     "1647732aeacda8cc816cac00fa952f200ed7c78a037e26e1c80e538cbeb22e4e"),
    ("rust_ext/src/daemon/snapshot_state.rs",
     "421227f4c01f701ce34eed135f8645854ac37f6d38ea9862ca62a37982f48a19"),
    ("docs/design/abi-error-code-contract.md",
     "ef8f9f55c9ccc7d91e9a12086f851fba545e015acd87d68d45112c224c129dfd"),
]

COMMON_CHECKS = [
    "git status/diff 核对：仅 view_api.rs / snapshot_state.rs / abi-error-code-contract.md 改动"
    " + 3 份证据新增，全部在合同白名单；3 个无关 deliverable untracked 未吸收",
    "独立重算 6 份证据/产物 SHA-256 与 audit 报告逐条一致"
    "（precheck daea4ec8… / test e3ff0711… / audit f4540e3e… / view_api 1647732a… / "
    "snapshot_state 421227f4… / abi 契约 ef8f9f55…）",
    "独立重跑 cargo test --lib -- view_api snapshot_state：111 passed / 0 failed"
    "（2665 filtered；既有 105 例零回归 + 本卡 6 例）",
    "独立复算只读探针：blob_symbols 25166 / distinct 23605 / 非 64-hex 0 / 非法行范围 0 /"
    " 同 parse 同行范围重复分组 0 / 单 hash 最高重 43",
    "只读事件核验（task_events）：4/4 steps done；report 事件 21787 带 snapshot 77d70fcd0ef20e3d；"
    "handoff 21790 为 executor→reviewer（req-handoff-c3-exec-20261209b）",
    "红线：graph.db/callwarden.db 零写入（探针 mode=ro + query_only）；"
    "EPIC T-1796108999469-6b442af4 与 D1/D3 未触碰；新增行无 TODO/FIXME/println!/dbg!",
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
        "runtime_hash": "trae-cgc3-reviewer",
    }


STEPS = [
    {
        "step_id": "S-1796750942126-574df710",
        "name": "precheck",
        "attestation": (
            "盲审 precheck：独立核对 cutover-plan §9 决策 4 原文（对外 symbol_hash + "
            "locator{path,start_line,end_line}、字段名保留 symbol_id 走 1 版本 deprecation、"
            "兼容层按 locator 反查、内部 (parse_id, local_id) 不外泄），并独立复算只读探针——"
            "K blob_symbols 25166 行 / 23605 distinct symbol_hash（内容寻址 ⇒ 同 snapshot 内 "
            "symbol_id 稳定但非唯一，唯一身份须配 locator）、非 64-hex 0、非法行范围 0、"
            "同 parse 同行范围重复分组 0；legacy 侧 16-hex 361924 与 64-hex 44440 并存，"
            "证明「旧值不得与 K 64-hex 等值比较」这一前提成立。3 处 legacy-only int 站点与"
            " G-B3-3 注释列的范围外登记与合同禁改项自洽。"
        ),
        "clauses": [
            {"clause": "设计基线引用准确（决策 4 四条逐字比对）", "result": "pass",
             "evidence": "cutover-plan §9 决策 4 与任务卡实现口径 1-5 逐条对应"},
            {"clause": "数据面实测结论可独立复现（只读）", "result": "pass",
             "evidence": "独立复算探针数值与 cg-c3-precheck.md 完全一致，零写入窗口校验通过"},
            {"clause": "站点清单可复核", "result": "pass",
             "evidence": "view_api 12 个 *_via_graph 判定逐条核对；legacy int 3 站点行号一致"},
            {"clause": "范围边界自洽", "result": "pass",
             "evidence": "legacy-only 3 站点 / G-B3-3 / EPIC / D1-D3 均在禁改清单，无越权"},
        ],
        "checks": COMMON_CHECKS + ["只读核查：precheck 阶段无任何写操作"],
    },
    {
        "step_id": "S-1796750942126-57524a18",
        "name": "implement",
        "attestation": (
            "盲审实现：逐段复核 diff——`SymbolLocator`/`SymbolIdentity` 为唯一身份构造点，"
            "`symbol_id` 由构造函数强制等于 `symbol_hash`，`to_json` 只序列化三键（无 "
            "parse_id/local_id 泄漏）；`resolve_symbol_hash_by_locator` 复用 file_symbols 投影"
            "做精确行范围匹配、多候选按 local_id 最小确定性 tiebreak、无命中返回 None，"
            "符合「旧 int / 16-hex 不参与等值比较」；`load_symbol_rows` 按 parse_id 分块查询并"
            "过滤 key_set，与既有 load_symbol_names 同构扩展；callers/detail 的边级身份由"
            "同一 loader 派生，未新增扫描；impact 的 `LegacySymbolRow` 增选 start_line/end_line，"
            "`to_json` 追加 `symbol_id`（取本载荷既有 symbol_hash 以保证输入/输出往返）与 "
            "`locator`（行号 NULL 时为 null），未覆盖既有 7 键对拍字段；orphan/deepest 由 "
            "BTreeSet 改 BTreeMap 仅为了挂身份，折叠键与排序不变、代表元按 (rel_path, local_id) "
            "最小确定性选取 ⇒ 行集/顺序与 legacy 等价；`view_symbol_json` 的 `id` 改 null、"
            "`file_instance_id` 保持 0，其余对拍键不变；所有 `*_via_graph` 的 Ok(None) 回落"
            "契约与 level_allows 门控未改。"
        ),
        "clauses": [
            {"clause": "决策 4 四条在代码层可证", "result": "pass",
             "evidence": "identity 构造/序列化/反查/不外泄四处实现逐段复核"},
            {"clause": "对拍口径零变更", "result": "pass",
             "evidence": "name/kind/start_line/end_line/content_hash 与 7 键 SymbolMetadata 均未改动"},
            {"clause": "回落契约与门控不变", "result": "pass",
             "evidence": "12 个 helper 的 Ok(None) 分支与 level_allows 判定无 diff"},
            {"clause": "白名单合规", "result": "pass",
             "evidence": "git diff --name-only 仅 3 个白名单文件"},
        ],
        "checks": COMMON_CHECKS + ["实现独立核验：逐段 diff 复核 + 对拍口径 + 白名单"],
    },
    {
        "step_id": "S-1796750942126-57534b84",
        "name": "test",
        "attestation": (
            "盲审测试：独立重跑 cargo test --lib -- view_api snapshot_state → 111 passed / 0 failed / "
            "2665 filtered（与 test 证据一致），确认新增 6 例断言实质有效：身份 JSON 无内部键、"
            "locator→symbol_id 往返 + 两类未命中、同 snapshot 重复查询确定性 + 跨 snapshot "
            "「正文不变 id 不变 / 正文变更 id 变更」、callers 边身份与 orphan/deepest 行身份、"
            "impact layer 身份与 locator、file_symbols 的 id=null；并独立复算生产只读探针，"
            "得到与 evidence 相同的 25166/23605/0/0/0/43 六项指标，其中「同 parse 同行范围"
            "重复分组 0」正是 locator 反查零歧义的实测支撑，单 hash 最高重 43 次正是"
            "「symbol_id 单独 join 不安全」的实测支撑。"
        ),
        "clauses": [
            {"clause": "焦点单测独立复现", "result": "pass",
             "evidence": "独立重跑 111 passed / 0 failed（2665 filtered）"},
            {"clause": "新增用例覆盖合同验收四条", "result": "pass",
             "evidence": "稳定 / 跨 snapshot 语义 / 无内部 id 外泄 / locator 往返各有用例"},
            {"clause": "生产只读探针可独立复算", "result": "pass",
             "evidence": "六项指标与 cg-c3-test.md 完全一致，零写入"},
            {"clause": "未覆盖项如实披露", "result": "pass",
             "evidence": "生产态 K 实机观测、真实边集歧义、G-B3-3、legacy int 3 站点均有归属"},
        ],
        "checks": COMMON_CHECKS + ["独立重跑焦点单测与只读探针各一次，结果与 test 证据一致"],
    },
    {
        "step_id": "S-1796750942126-5753e954",
        "name": "audit",
        "attestation": (
            "盲审 audit：4/4 steps done（只读核验 task_steps；report 事件 21787 携带 "
            "snapshot 77d70fcd0ef20e3d 与证据 sha256:f4540e3e…；handoff 事件 21790 为 "
            "executor→reviewer，request_id req-handoff-c3-exec-20261209b）；6 份证据/产物 "
            "sha256 独立重算全部一致；白名单核对通过、3 个无关 untracked 未吸收；"
            "新增行无 TODO/FIXME/println!/dbg!；红线（零生产写入、EPIC/D1/D3）核验通过；"
            "回滚为纯增量 git checkout，无 schema/数据/配置变更。"
            "附加观察（不构成阻断）：① impact layer 的 `symbol_id` 取本载荷既有 legacy "
            "symbol_hash（保证输入/输出往返），与 K 层 64-hex 值空间不同，已在契约 §2.6 与 "
            "audit §4 明示，统一化依赖 legacy ABI 卡与灰度切流；② K 切面仍由 "
            "GRAPH_CAPABLE_COMMANDS + level_allows 门控（生产 source=legacy），本卡不改变放量状态。"
        ),
        "clauses": [
            {"clause": "步骤完整性", "result": "pass",
             "evidence": "task_steps 4/4 done；report 21787 快照/证据 hash 一致"},
            {"clause": "证据 provenance 完整", "result": "pass",
             "evidence": "6/6 hash 独立重算一致；audit 报告清单与实测逐字匹配"},
            {"clause": "红线与回滚", "result": "pass",
             "evidence": "未动库文件、探针 mode=ro+query_only、纯增量可 checkout 回退"},
            {"clause": "范围外事项处置准确", "result": "pass",
             "evidence": "legacy int 3 站点→legacy ABI 卡；G-B3-3→schema 扩展卡；"
                         "灰度观测→切流卡；真实边集歧义→G-D1-3"},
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
            "request_id": f"req-cgc3-reviewer-pass-20261209-{idx:02d}",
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
