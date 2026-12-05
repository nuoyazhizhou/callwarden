#!/usr/bin/env python3
"""Submit reviewer blind_first_pass verdict for T-1796108999469-6b442af4-sub-1 (CG-A1).

Reviewer 独立复核通过后提交 verdict.submit：
- 复核对象：代码提交 40cae55（view_api.rs + snapshot_state.rs）、证据提交 43caaa0、台账提交 d6b2e29
- 独立重跑：view_api 16/16 绿；双读对拍 3 文件差异 0；cw status=ok
- 4 个全量测试失败均为既有（基线 stash 复现，与本次 diff 无耦合）
"""
from __future__ import annotations

import hashlib
import json
import sys

sys.path.insert(0, "C:/git_work")

from callwarden.server.daemon_client import HttpDaemonRpcClient  # noqa: E402

TASK_ID = "T-1796108999469-6b442af4-sub-1"
STEP_ID = "S-1796496629378-8a4c7800"
CONTRACT_ID = "TC-T-1796108999469-6b442af4-sub-1"
CONTRACT_REVISION = 1
CONTRACT_HASH = "sha256:8701b7b7974010906fb1c823d6e7da7f913828f20c68e63c94a48ad0a0258b2a"
ROLE_CONTRACT_ID = "rcl-T-1796108999469-6b442af4-sub-1-reviewer"
ROLE_CONTRACT_REVISION = 1
ROLE_CONTRACT_HASH = "sha256:3e8debc9adca99d95e5e7cb25b53ff50e41fdf18a89a3f943dd353bcfef34f0b"
SNAPSHOT_ID = "ad53045445443736"  # 任务事件历史（3 次 step report）携带的 workspace snapshot 溯源，verdict 必须一致
REQUEST_ID = "req-cga1-reviewer-pass-20261206-02"
LEASE_TOKEN = "dcc5b03e20d4f6eee7fdd43ff21a79d6ddfc52244dd2b8d3120dfd88bbc9f625"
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
        "43caaa0afc7f90a394c5a5bdc95fee1dbfa07a8f",
        "d6b2e29495102d40d4b769df2f7d17900e194ecc",
    ],
    "evidence": [
        {
            "path": ".design/architecture-adr-convergence/evidence/cga1_dual_read_compare_output.txt",
            "sha256": "c8ff0a64aab8192b5a55b74ef14c1c34eee0ecc5b99f087e50bc057716c64bfb",
        },
        {
            "path": ".design/architecture-adr-convergence/evidence/cga1_dual_read_compare.py",
        },
    ],
    "checks": [
        "git show 40cae55 diff 复核：view_api.rs file_symbols 视图 + snapshot_state.rs handle_query_file K 层切面",
        "view_api 16/16 独立重跑绿（cargo test -p callwarden-core --lib graph_store::view_api）",
        "双读对拍 3 文件独立重跑差异 0：blob_store.rs 31/31、workspace.rs 103/103、file_query.rs 9/9",
        "cw status=ok，workspace_instance_id=4baea3ff12c2ea5c",
        "全量 2807 passed/4 failed/1 ignored；4 失败均为既有（基线 stash 复现，与 diff 无耦合）",
        "任务 3/3 steps done；证据 hash 与 report 一致",
    ],
}
VIEW_MANIFEST_HASH = hashlib.sha256(canonical_json(VIEW_MANIFEST).encode("utf-8")).hexdigest()

ATTESTATION = (
    "独立盲评（blind_first_pass）：git show 40cae55 全量 diff 复核（view_api.rs 新增"
    " ViewFileSymbol/file_symbols 视图 + 6 单测；snapshot_state.rs handle_query_file 先走"
    " query_file_symbols_via_graph，ACL owned_workspace → client_view_root → 治理库 root_path"
    " 匹配 → repo 最新 snapshot → view_api，任何环节失败 Ok(None) 回落旧"
    " query_local_file_symbols；返回 JSON 数组与旧契约对齐）。独立重跑 view_api 16/16 绿、"
    "双读对拍 3 文件差异 0（blob_store.rs 31/31、workspace.rs 103/103、file_query.rs 9/9）、"
    "cw status=ok（4baea3ff12c2ea5c）。全量 2807 passed/4 failed/1 ignored，4 失败均为既有"
    "（基线 stash 复现且与本次 diff 无耦合）。任务 3/3 steps done，证据 hash"
    " c8ff0a64…64bfb 与 report 一致。评审未改任何源码/文档/证据/任务状态。"
)

CLAUSE_RESULTS = [
    {
        "clause": "验收 1：view_api.rs file_symbols 视图实现（view_file_entry → ok parse 最小 parse_id → blob_symbols）+ 单测",
        "result": "pass",
        "evidence": "git show 40cae55：ViewFileSymbol/file_symbols + is_valid_rel_path/path_within_scope 守卫；独立重跑 cargo test -p callwarden-core --lib graph_store::view_api = 16 passed（含 6 个 file_symbols 测试）",
    },
    {
        "clause": "验收 2：snapshot_state.rs handle_query_file K 层切面 + 失败回落旧路径",
        "result": "pass",
        "evidence": "diff 复核：ACL owned_workspace 前置；client_view_root → governance.db workspaces root_path 规范化匹配（active 优先、id 最小次之）→ graph.db repo 最新 snapshot → view_api::file_symbols；任何环节失败 Ok(None) 回落旧 query_local_file_symbols",
    },
    {
        "clause": "验收 3：返回格式与旧路径契约一致（JSON 数组）",
        "result": "pass",
        "evidence": "diff 中 Value::Array(symbols_json) 直接返回；对拍脚本经 daemon_client.get_file_symbols（按 List[Dict] 消费）成功解析 3 文件全部符号",
    },
    {
        "clause": "验收 4：全量测试（4 个既有失败披露）",
        "result": "pass",
        "evidence": "2807 passed/4 failed/1 ignored；4 失败（graph_model_migration compare_uses_governance_baseline_and_tolerance、route_matrix test_coverage_is_248 257 vs 248、route_matrix test_meta_tools_length 257 vs 248、task_collab governance test_task_handoff_stepless_adjudicator_arms_and_step_guard）均为既有，git stash 基线 HEAD 复现，与本次 diff 无耦合",
    },
    {
        "clause": "验收 5：双读对拍差异 0 + cw status=ok",
        "result": "pass",
        "evidence": "独立重跑对拍：blob_store.rs k=31/legacy=31、workspace.rs 103/103、file_query.rs 9/9（name/kind/start_line/end_line 集合）；cw status=ok，workspace_instance_id=4baea3ff12c2ea5c，daemon 新二进制 PID 4256",
    },
]

FINDINGS = [
    {
        "id": "R-CGA1-01-01",
        "severity": "💭",
        "title": "K 层 view_symbol_json 字段口径与旧库存在已披露差异（id=local_id、file_instance_id=0、has_comment/comment_status/module_path=null）",
        "evidence": "blob 层无列号/模块路径/评论维度；对拍仅对比 name/kind/start_line/end_line（差异 0）；差异已在 view_api.rs doc 注释、step report 与 handoff reason 中披露",
        "conclusion": "非阻塞：属 CG-A1 任务卡预期范围；建议后续卡片（CG-A3 及之后）在扩展字段对齐时统一补齐",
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
        "runtime_hash": "trae-cga1-reviewer",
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
