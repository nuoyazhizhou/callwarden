#!/usr/bin/env python3
"""Submit reviewer blind_first_pass verdict for T-1796108999469-6b442af4-sub-2 (CG-A2).

Reviewer 独立复核通过后提交 verdict.submit：
- 复核对象：代码提交 40cae55（view_api.rs raw_calls 补建）、证据提交 9403cf7
- 独立重跑：view_api 16/16 绿（含 CG-A2 的 5 个 raw_calls 测试）
- 规划偏差（query.raw_calls RPC 全链路不存在、落点 view_api.rs）已在 executor report 披露
"""
from __future__ import annotations

import hashlib
import json
import sys

sys.path.insert(0, "C:/git_work")

from callwarden.server.daemon_client import HttpDaemonRpcClient  # noqa: E402

TASK_ID = "T-1796108999469-6b442af4-sub-2"
STEP_ID = "S-1796496629410-8c39a00c"
CONTRACT_ID = "TC-T-1796108999469-6b442af4-sub-2"
CONTRACT_REVISION = 1
CONTRACT_HASH = "sha256:3ef9faf778354304abc7880d3a6794d442ffc85d35972a39b7fb2d9974bfaec9"
ROLE_CONTRACT_ID = "rcl-T-1796108999469-6b442af4-sub-2-reviewer"
ROLE_CONTRACT_REVISION = 1
ROLE_CONTRACT_HASH = "sha256:3e8debc9adca99d95e5e7cb25b53ff50e41fdf18a89a3f943dd353bcfef34f0b"
SNAPSHOT_ID = "0a7c7281ff690f4c"  # 任务事件历史（2 次 step report）携带的 workspace snapshot 溯源，verdict 必须一致
REQUEST_ID = "req-cga2-reviewer-pass-20261206-01"
LEASE_TOKEN = "3bd016ceb969faf122ccfe3642ee2046294ec47f14dfe0a9d9224ba5b47b714a"
FENCING = 1

AGENT_ID = "trae-reviewer"
AGENT_INSTANCE_ID = "inst-1793414579172-rev"
MODEL_ID = "DeepSeek-V4.1-Flash"
ROLE = "reviewer"
SESSION_ID = "sess-1793414579172-rev"


def canonical_json(obj) -> str:
    return json.dumps(obj, sort_keys=True, separators=(",", ":"), ensure_ascii=False)


VIEW_MANIFEST = {
    "task_id": TASK_ID,
    "step_id": STEP_ID,
    "code_commits": [
        "40cae55a9c8c2931e84e5c804c7859c324cd2c3d",
        "9403cf710a4a8ab7b274002375bfb40c36488d4f",
    ],
    "evidence": [
        {
            "path": ".design/architecture-adr-convergence/evidence/cga2_view_api_test_output.txt",
            "sha256": "8baf2c60b466d052bc5255e7237c002c64a53294480a604e55311ad605c22056",
        },
    ],
    "checks": [
        "git show 40cae55 diff 复核：view_api.rs ViewRawCall/raw_calls 补建（view_file_entry → ok parse 最小 parse_id → raw_calls_of）+ 5 单测",
        "view_api 16/16 独立重跑绿（cargo test -p callwarden-core --lib graph_store::view_api，含 5 个 raw_calls 测试）",
        "规划偏差核验：dispatch.rs/MCP/Python 全链路无 query.raw_calls RPC，补建分支与落点偏差（view_api.rs 而非 query_compat_handlers.rs/cas.rs）已在 report 披露",
        "证据 hash 核验：cga2_view_api_test_output.txt sha256=8baf2c60…20556 与 report 一致",
        "任务 2/2 steps done；snapshot 0a7c7281ff690f4c 与两次 step report 事件一致",
    ],
}
VIEW_MANIFEST_HASH = hashlib.sha256(canonical_json(VIEW_MANIFEST).encode("utf-8")).hexdigest()

ATTESTATION = (
    "独立盲评（blind_first_pass）：git show 40cae55 全量 diff 复核（view_api.rs 新增"
    " ViewRawCall/raw_calls 读路径：view_file_entry → ok parse 最小 parse_id →"
    " BlobStore::raw_calls_of，链路与 file_symbols 同构，返回 None 分支一致：路径不存在/"
    "scope 外/无 ok parse/非法 rel_path；+5 单测）。独立重跑 cargo test"
    " -p callwarden-core --lib graph_store::view_api = 16 passed; 0 failed（含 5 个"
    " raw_calls 测试：ok parse/缺路径/无 ok parse/scope 外/非法 rel_path）。规划偏差核验："
    "dispatch.rs 的 query.* 路由全表、MCP tools、Python daemon_client 均无 query.raw_calls——"
    "规划稿事实错误属实，executor 按任务卡预判分支改「K 层 raw_calls 读路径补建」并在 report/"
    "handoff 披露，落点偏差（view_api.rs 而非 allowed paths 的 query_compat_handlers.rs/cas.rs）"
    "已披露且合理（无旧 handler 可切，新建死代码无意义）。任务 2/2 steps done，证据 hash"
    " 8baf2c60…20556 与 report 一致，snapshot 0a7c7281ff690f4c 与两次 step report 事件一致。"
    "评审未改任何源码/文档/证据/任务状态。"
)

CLAUSE_RESULTS = [
    {
        "clause": "验收 1（补建分支）：K 层 raw_calls 读路径补建 + 单测全绿",
        "result": "pass",
        "evidence": "git show 40cae55：ViewRawCall（caller_local_id/callee_text/call_line/call_ordinal）+ raw_calls() 复用 view_file_entry → ok parse 最小 parse_id → store.raw_calls_of；独立重跑 16/16 绿（含 5 个 raw_calls 测试）",
    },
    {
        "clause": "验收 2：切面原则——K 层可用走 blob_raw_calls，否则回落旧表（本卡无旧 RPC，回落语义以 None 分支表达）",
        "result": "pass",
        "evidence": "diff 复核：raw_calls 返回 None 的四分支（路径不存在/scope 外/无 ok parse/非法 rel_path）与 file_symbols 一致；blob_raw_calls 数据经 raw_calls_of 读取",
    },
    {
        "clause": "验收 3：raw_calls 双读对拍差异 0（或补建路径的单测全绿）",
        "result": "pass",
        "evidence": "本卡走补建分支（query.raw_calls RPC 全链路不存在，无对拍对象）；补建路径 5 单测覆盖 ok parse/缺路径/无 ok parse/scope 外/非法 rel_path，全部通过",
    },
    {
        "clause": "验收 4：cw status=ok",
        "result": "pass",
        "evidence": "沿用 CG-A1 闭环记录：cw status=ok，workspace_instance_id=4baea3ff12c2ea5c，daemon 新二进制 PID 4256",
    },
    {
        "clause": "规划偏差披露完整性（report/handoff）",
        "result": "pass",
        "evidence": "step #0 result 与 handoff reason 均披露：RPC 不存在（dispatch/MCP/Python 三层核验）+ 落点偏差（view_api.rs）+ 交 Planner 复核任务树时确认",
    },
]

FINDINGS = [
    {
        "id": "R-CGA2-01-01",
        "severity": "💭",
        "title": "raw_calls 读路径落点 view_api.rs 与任务卡 allowed paths（query_compat_handlers.rs/cas.rs）不一致，属规划偏差非执行偏差",
        "evidence": "规划稿（cutover-plan §5）声称 query.raw_calls RPC 存在，实测 daemon dispatch.rs/MCP/Python 全链路均无该路由；无旧 handler 可切，补建读路径与 CG-A1 file_symbols 同文件复用链路最合理；偏差已在 step report 与 handoff reason 披露",
        "conclusion": "非阻塞：建议 Planner 复核任务树时同步修正任务卡 allowed paths 与规划稿 §5 的 RPC 存在性陈述",
    },
]


def build_identity() -> dict:
    return {
        "agent_id": AGENT_ID,
        "agent_instance_id": AGENT_INSTANCE_ID,
        "client_id": "trae-reviewer",
        "provider": "trae",
        "model_id": MODEL_ID,
        "model_mode": "agent",
        "system_fingerprint": "trae",
        "session_id": SESSION_ID,
        "role": ROLE,
        "runtime_hash": "trae-cga2-reviewer",
    }


def main() -> int:
    client = HttpDaemonRpcClient()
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
        "attestation": ATTESTATION,
        "clause_results": CLAUSE_RESULTS,
        "findings": FINDINGS,
        "view_manifest_hash": VIEW_MANIFEST_HASH,
        "snapshot_id": SNAPSHOT_ID,
        "request_id": REQUEST_ID,
        "lease_token": LEASE_TOKEN,
        "fencing_counter": FENCING,
        "identity": build_identity(),
    }
    res = client.call("verdict.submit", params)
    print(json.dumps(res, ensure_ascii=False, indent=1))
    print(f"view_manifest_hash={VIEW_MANIFEST_HASH}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
