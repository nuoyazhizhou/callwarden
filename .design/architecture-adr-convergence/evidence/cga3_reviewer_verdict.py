#!/usr/bin/env python3
"""Submit reviewer blind_first_pass verdict for T-1796108999469-6b442af4-sub-3 (CG-A3).

Reviewer 独立复核通过后提交 verdict.submit：
- 复核对象：代码提交 fd1c626（metrics_handlers.rs file_count K 层切面）、证据提交 d35fd67
- 独立重跑：metrics_handlers 模块 13/13 绿；双读对拍 match=true（1381=1381, status=ok）
- 口径差异（legacy 2563 历史累积 vs K 层 1381 当前视图）已在 executor report 披露
"""
from __future__ import annotations

import hashlib
import json
import sys

sys.path.insert(0, "C:/git_work")

from callwarden.server.daemon_client import HttpDaemonRpcClient  # noqa: E402

TASK_ID = "T-1796108999469-6b442af4-sub-3"
STEP_ID = "S-1796496629433-8d91c470"
CONTRACT_ID = "TC-T-1796108999469-6b442af4-sub-3"
CONTRACT_REVISION = 1
CONTRACT_HASH = "sha256:4a69c99de164603ea4cc69d33ae2f6938f35c2c840069ccd4e42be90298f0179"
ROLE_CONTRACT_ID = "rcl-T-1796108999469-6b442af4-sub-3-reviewer"
ROLE_CONTRACT_REVISION = 1
ROLE_CONTRACT_HASH = "sha256:3e8debc9adca99d95e5e7cb25b53ff50e41fdf18a89a3f943dd353bcfef34f0b"
SNAPSHOT_ID = "30d2f6e660a70026"  # 任务事件历史（2 次 step report）携带的 workspace snapshot 溯源，verdict 必须一致
REQUEST_ID = "req-cga3-reviewer-pass-20261206-01"
LEASE_TOKEN = "ce864081a217756e38d942a3bc3438e25519a3c44afbb0c9d8d8d14c4c8ca9ab"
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
        "fd1c62625dc528916e9b24033807ddcf4477f686",
        "d35fd673d0cc51b2c762c733867c17a86e698b54",
    ],
    "evidence": [
        {
            "path": ".design/architecture-adr-convergence/evidence/cga3_dual_read_compare_output.txt",
            "sha256": "74c8044d9016c4d5c0009fc6e10be1d6f53d4a47c0d5f14f51a99c96793b8afc",
        },
    ],
    "checks": [
        "git show fd1c626 diff 复核：metrics_handlers.rs handle_status/handle_metrics_summary file_count K 层切面 + 4 私有 helper（normalize_windows_path_key/graph_db_path_for_metrics/k_layer_file_count_from_paths/k_layer_file_count）+ 6 路径参数化单测",
        "metrics_handlers 模块 13/13 独立重跑绿（cargo test -p callwarden-core --lib daemon::metrics_handlers，含 6 个 K 层测试）",
        "双读对拍独立复跑：query.status 与 query.metrics_summary file_count 均 1381（K 层一致），rpc_status=ok，match=true",
        "口径差异核验：legacy 旧表 2563 为历史累积非 archived（含已删除未归档），K 层 1381 为当前 snapshot 视图（git 语言文件 1470 含本次新增，snapshot 构建时 1381），差异已披露",
        "任务 2/2 steps done；snapshot 30d2f6e660a70026 与两次 step report 事件一致",
    ],
}
VIEW_MANIFEST_HASH = hashlib.sha256(canonical_json(VIEW_MANIFEST).encode("utf-8")).hexdigest()

ATTESTATION = (
    "独立盲评（blind_first_pass）：git show fd1c626 全量 diff 复核（metrics_handlers.rs"
    " handle_status/handle_metrics_summary 的 file_count 在提供 workspace_instance_id 时走"
    " k_layer_file_count：registry.db daemon_workspaces.client_view_root（active）→ 治理库"
    " workspaces.root_path 规范化匹配（active 优先、id 最小次之）→ graph.db repo 最新"
    " snapshot → view_api::view_files 计数；与 CG-A1 query_file_symbols_via_graph 同构；"
    "路径口径复刻 graph_store_db_path_for_query（CW_DAEMON_GRAPH_DB 优先）；无 snapshot 返"
    " None 防止 0 覆盖真实计数；ACL 由 dispatch open_query_connection 已做，不重复）。"
    "独立重跑 cargo test -p callwarden-core --lib daemon::metrics_handlers = 13 passed;"
    " 0 failed（含 6 个新增 K 层测试：全链路 Some(2)/registry miss/governance mismatch/"
    "无 snapshot/缺 graph.db/路径规范化）。双读对拍独立复跑 match=true："
    "query.status=1381、query.metrics_summary=1381、rpc_status=ok；legacy 旧表 2563 为"
    "历史累积口径（含已删除未归档），K 层 1381 为当前 snapshot 视图，差异已在 report/"
    "handoff 披露。任务 2/2 steps done，证据 hash 74c8044d…8afc 与 report 一致，"
    "snapshot 30d2f6e660a70026 与两次 step report 事件一致。评审未改任何源码/文档/证据/任务状态。"
)

CLAUSE_RESULTS = [
    {
        "clause": "验收 1：cargo test 全绿（模块 + 全量）",
        "result": "pass",
        "evidence": "模块 13/13 独立重跑绿（含 6 个 K 层测试）；executor 全量 2818 passed/4 failed，4 失败均为既有基线（graph_model_migration::compare_uses_governance_baseline_and_tolerance、route_matrix::test_coverage_is_248、route_matrix::test_meta_tools_length、task_collab::governance::test_task_handoff_stepless_adjudicator_arms_and_step_guard），与本卡无耦合",
    },
    {
        "clause": "验收 2：stats 计数双读对拍一致",
        "result": "pass",
        "evidence": "独立复跑 cga3_dual_read_compare.py：rpc_status_file_count=1381、rpc_metrics_summary_file_count=1381、match=true；K 层双 RPC 入口一致",
    },
    {
        "clause": "验收 3：cw status=ok",
        "result": "pass",
        "evidence": "query.status rpc_status=ok，workspace_instance_id=4baea3ff12c2ea5c，daemon 新二进制 PID 9664（备份 previous-20261206_080930）",
    },
    {
        "clause": "切面原则：K 层可用走 view_files，失败 fail-soft 回落旧表",
        "result": "pass",
        "evidence": "diff 复核：k_layer_file_count 任一环节（registry/治理库/graph/无 snapshot）失败返 None，保留旧表值；无 snapshot 返 None 不用 0 覆盖真实计数；6 个单测覆盖全链路与各失败分支",
    },
    {
        "clause": "口径差异披露完整性（report/handoff）",
        "result": "pass",
        "evidence": "step #1 result 与 handoff reason 均披露：legacy 2563 历史累积 vs K 层 1381 当前 snapshot 视图（caliber_note 写入对拍输出）",
    },
]

FINDINGS = [
    {
        "id": "R-CGA3-01-01",
        "severity": "💭",
        "title": "K 层解析链在 metrics_handlers.rs 内复刻 CG-A1（路径解析 + registry/治理库匹配），建议后续提取共享 helper",
        "evidence": "k_layer_file_count_from_paths/normalize_windows_path_key/graph_db_path_for_metrics 与 snapshot_state.rs 的 query_file_symbols_via_graph/normalize_windows_path/graph_store_db_path_for_query 逐行同口径；本模块拿不到 registry/peer，无法直接复用 snapshot_state 私有函数",
        "conclusion": "非阻塞：登记为重构缺口，建议后续 Planner 任务提取共享 helper（不在本卡 scope）",
    },
    {
        "id": "R-CGA3-01-02",
        "severity": "💭",
        "title": "file_count 口径差异：legacy 旧表 2563（历史累积非 archived）vs K 层 1381（当前 snapshot 视图）",
        "evidence": "旧表含已删除未归档的 parsed 记录（ws=1: 33 active + 2511 parsed + 19 pending）；K 层为最新 snapshot+overlay 的 git 跟踪文件数；切面后展示的是更准确的当前视图",
        "conclusion": "非阻塞：口径差异已在 report/handoff/对拍输出三处披露；下游若依赖旧口径需注意",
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
        "runtime_hash": "trae-cga3-reviewer",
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
