#!/usr/bin/env python3
"""CG-D2（T-1796655786359-29a34824）Reviewer 盲审 verdict 提交脚本。

独立复核对象：
- 代码提交 60b5bff6f548e82ca8b2c0b10a7689b0f8413477（8 files, +539/-32）
- 证据/台账提交 adac5ea（cgd1/d2/d3 precheck、cgd2 三件证据、部署/回滚脚本、ledger）
- 独立重跑：codegraph_source 11/11、metrics_handlers 13/13、fs_handlers 72/72(1 ignored)、
  daemon_client_handlers 26/26、snapshot_state 69/69；证据 hash 4/4 匹配；cw status=ok
"""
from __future__ import annotations

import hashlib
import json
import sys

sys.path.insert(0, "C:/git_work")

from callwarden.server.daemon_client import HttpDaemonRpcClient  # noqa: E402

TASK_ID = "T-1796655786359-29a34824"
CONTRACT_ID = "TC-T-1796655786359-29a34824"
CONTRACT_REVISION = 1
CONTRACT_HASH = "sha256:59a015e242665123fad18744e6ca3feecaac74d0a50bd04fdc52195472313d5a"
ROLE_CONTRACT_ID = "rcl-T-1796655786359-29a34824-reviewer"
ROLE_CONTRACT_REVISION = 1
ROLE_CONTRACT_HASH = "sha256:3e8debc9adca99d95e5e7cb25b53ff50e41fdf18a89a3f943dd353bcfef34f0b"
SNAPSHOT_ID = "37ee08f847f1fc98"  # collab publish generation 6
LEASE_TOKEN = "6eb1f409fa6b9faa693aa4e1b66741027edcbd626582b93c32d8a8ce540d7b6c"
FENCING = 1

AGENT_ID = "reviewer-adr-s3"
AGENT_INSTANCE_ID = "reviewer-adr-s3-inst1"
MODEL_ID = "DeepSeek-V4.1-Flash"
ROLE = "reviewer"
SESSION_ID = "reviewer-adr-s3-20261203"

CODE_COMMIT = "60b5bff6f548e82ca8b2c0b10a7689b0f8413477"
EVIDENCE_COMMIT = "adac5ea"
EVIDENCE = [
    (".design/architecture-adr-convergence/evidence/cgd2-precheck.md",
     "d2cd3a2ca42d85e9ab589dda6ef35325449ab70eaea2a25f41fe0aa2f60540be"),
    (".design/architecture-adr-convergence/evidence/cgd2-switch.md",
     "0a602e5713aa3d6a370bb8ce9747a26bddbc2dbf937a7bec866166c3bffa7ba4"),
    (".design/architecture-adr-convergence/evidence/cgd2-legacy-fallback.md",
     "ed4d6aa828d91ee905211c98d3759241fd599f5df226119fdb4f36cd1ae0d81e"),
    (".design/architecture-adr-convergence/evidence/cgd2-checkpoint.md",
     "bb7a203a386b607d08bfaabcc6c8bbf15fa68654f08f483871df67d12d7655ac"),
]

COMMON_CHECKS = [
    f"git show --stat {CODE_COMMIT}：8 files, +539/-32（新增 codegraph_source.rs）",
    "独立重跑 cargo test：codegraph_source 11/11、metrics_handlers 13/13、fs_handlers 72/72(1 ignored)、daemon_client_handlers 26/26、snapshot_state 69/69",
    "证据 SHA-256 4/4 与 report 一致；cw status=ok（workspace_instance_id=4baea3ff12c2ea5c）",
    "任务 4/4 steps done；inbound handoff=executor_ready_for_review，matches_current_routing=true",
]


def canonical_json(obj) -> str:
    return json.dumps(obj, sort_keys=True, separators=(",", ":"), ensure_ascii=False)


def view_manifest_hash(step_id: str, checks: list[str]) -> str:
    manifest = {
        "task_id": TASK_ID,
        "step_id": step_id,
        "code_commits": [CODE_COMMIT, EVIDENCE_COMMIT],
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
        "runtime_hash": "trae-cgd2-reviewer",
    }


STEPS = [
    {
        "step_id": "S-1796655786368-2a2c0b78",
        "name": "precheck",
        "attestation": (
            "盲审 precheck：核验 graph/legacy 两条读路径均可用（legacy 2300 文件/38848 符号；"
            "graph 1 snapshot/1479 路径/25166 符号），确认现状无命令级/workspace 级灰度、"
            "阶段 3 仅有整库路径切换；设计口径与 §5 D2/§9 决策 5 一致：默认 legacy、"
            "GRAPH_CAPABLE_COMMANDS=[symbol,file,search,stats]、五条 fail-closed、解析不打开不写库、"
            "观测面 query.status.codegraph_source + cw status 行。证据 hash 与 report 一致，未改任何代码/数据。"
        ),
        "clauses": [
            {"clause": "前置：graph 与 legacy 读路径均可用", "result": "pass",
             "evidence": "独立只读查询：legacy 非 archived 文件 2300/符号 38848；graph 1 snapshot/1479 可见路径/25166 符号；A1/A3/C1/C2 读点存在，A2 仅 view_api 无 RPC 已披露"},
            {"clause": "缺口识别：当前缺命令级与 workspace 级灰度", "result": "pass",
             "evidence": "A1/A3/C1/C2 为表存在/自动探测；codegraph_db_path_template 为整库切换；precheck §2 记录"},
            {"clause": "口径冻结：默认 legacy、命令集合、fail-closed、只读、观测", "result": "pass",
             "evidence": "precheck §3.1-3.6 与实现一致；单测 default_is_legacy/unsupported_command_stays_legacy/invalid_source_value_fails_closed_to_legacy 等逐条覆盖"},
            {"clause": "证据 hash 与 report 一致", "result": "pass",
             "evidence": "cgd2-precheck.md sha256 d2cd3a2…540be 独立重算匹配"},
        ],
        "checks": COMMON_CHECKS + ["只读核查：未执行任何库写入；未部署/未改 daemon"],
    },
    {
        "step_id": "S-1796655786369-2a2d3778",
        "name": "implement",
        "attestation": (
            "盲审实现：git show 60b5bff 全量复核。新增 codegraph_source.rs（SourceSpec/SourceDecision、"
            "命令级+workspace 级灰度、graph.db 路径解析、status JSON、11 单测）；mod.rs 注册；"
            "4 个 live 读点接线：snapshot_state.handle_query_file 仅 symbol/file 级放行时读 K 层；"
            "metrics_handlers 的 status/metrics_summary 受 stats 级控制并新增 codegraph_source 字段；"
            "fs_handlers 符号正文在放行时用 SQLITE_OPEN_READ_ONLY 读 graph.db（不调 initialize_or_migrate），"
            "未命中回落 legacy；daemon_client_handlers search 在放行且图库存在时覆盖 db_path。"
            "Python thin client 透传 workspace_instance_id，cw status 输出观测行。"
            "fail-closed：非法 source、白名单含未接入命令、非 graph 能力命令、缺 ws、图库缺失均回落 legacy。"
            "未改 schema/未写数据/未新增依赖。"
        ),
        "clauses": [
            {"clause": "开关解析与 fail-closed 边界", "result": "pass",
             "evidence": "codegraph_source.rs: parse_commands/parse_workspaces/from_values/resolve；单测 11 条覆盖默认/未接入/白名单三态/非法值/大小写/status 形状/路径覆盖/不建文件"},
            {"clause": "4 个 live 读点接线正确且默认 legacy 不读 graph", "result": "pass",
             "evidence": "diff 复核 snapshot_state.rs（level_allows symbol/file 门控）、metrics_handlers.rs（resolve stats 门控 + status_json）、fs_handlers.rs（只读 graph 优先、移除无条件表探测）、daemon_client_handlers.rs（resolve_graph_db_for search 覆盖）"},
            {"clause": "只读保证与无迁移副作用", "result": "pass",
             "evidence": "graph 连接 SQLITE_OPEN_READ_ONLY|NO_MUTEX；未调用 initialize_or_migrate；单测 resolution_does_not_touch_graph_db 断言解析不创建文件"},
            {"clause": "观测面与 thin client", "result": "pass",
             "evidence": "query.status.codegraph_source 字段；cli/main.py 输出 codegraph_source 行与 invalid 告警；server/daemon_client.py 透传 workspace_instance_id"},
            {"clause": "无 schema/数据/依赖变更", "result": "pass",
             "evidence": "git show --stat 60b5bff 仅 8 文件；无 Cargo.toml/schema 变更；无 DDL/无 FTS 重建"},
        ],
        "checks": COMMON_CHECKS + ["git show 60b5bff -- rust_ext/src/daemon/codegraph_source.rs 全量阅读（370 行含测试）"],
        "findings": [
            {
                "id": "R-CGD2-01",
                "severity": "💭",
                "title": "新 runtime 上线受任务库权威配置不一致阻断（G-D2-ENV-1..3）",
                "evidence": "演练首次按 autostart 默认启动时任务权威被 daemon.json task_db_path=governance.db 切走，D1/D2/D3 不可见（E_TASK_NOT_FOUND_OR_UNAUTHORIZED / E_TASK_WORKSPACE_UNBOUND）；显式 CW_DAEMON_TASK_DB=callwarden.db 后恢复。执行者已回滚 runtime 并在 cgd2-legacy-fallback.md §4 登记。",
                "owner_route": "planner",
                "conclusion": "非阻塞（不属 D2 实现缺陷）：需在部署卡/冷加载解耦卡中统一任务权威并完成 binding 迁移后再常态上线新二进制；本卡代码可通过，生产灰度放量延后。",
            }
        ],
    },
    {
        "step_id": "S-1796655786369-2a2d7724",
        "name": "test",
        "attestation": (
            "盲审测试：独立重跑 5 个套件全绿（11/13/72+1 ignored/26/69），证据 hash 4/4 匹配。"
            "复核活体三态演练记录：新二进制 + 显式任务库隔离下 legacy→graph→legacy，"
            "三态 status=ok 且任务治理正常；切回 legacy 后 search/file 输出与初始一致；"
            "graph.db 与 cas.db SHA-256 演练前后逐字节一致 ⇒ 切读不重建库；"
            "callwarden.db 大小一致、hash 变化归因于 task report 写入与 WAL checkpoint。"
            "披露的 A3 K 层计数链对治理库 repo_id 的隐式依赖属实：演练环境任务库为旧库，"
            "graph 模式 files 仍 2300，属 fail-soft 回落而非开关失效。"
        ),
        "clauses": [
            {"clause": "单元/handler 测试独立重跑", "result": "pass",
             "evidence": "codegraph_source 11/11、metrics_handlers 13/13、fs_handlers 72/72(1 ignored)、daemon_client_handlers 26/26、snapshot_state 69/69（本 Reviewer 进程内重跑）"},
            {"clause": "默认 legacy 与切回 legacy 一致", "result": "pass",
             "evidence": "活体记录：初始 legacy files=2300、source=legacy；graph 后切回 legacy files=2300、search/file 输出逐项一致；任务 Progress 2/4 正常"},
            {"clause": "切读不重建库（库文件不变性）", "result": "pass",
             "evidence": "graph.db 38304578…f172adc、cas.db 5a571fc8…7ec355a 前后一致；callwarden.db 大小一致；无 DDL/迁移/FTS 重建"},
            {"clause": "graph 模式数据级差异的披露是否充分", "result": "pass",
             "evidence": "cgd2-legacy-fallback.md §2.2/§4 明确 A3 计数链依赖治理库 repo_id 导致 fail-soft，并指向 CG-D1 覆盖/FTS 缺口；未夸大为 graph 数据级已验证"},
            {"clause": "回滚可复现", "result": "pass",
             "evidence": "cgd2_deploy.py/cgd2_rollback_runtime.py 记录停 daemon→备份→替换 exe→指定 env 启动；回滚后 task next-action D2=in_progress 且 step_id 正确"},
        ],
        "checks": COMMON_CHECKS + ["独立重算 graph.db/cas.db sha256 与 test 证据表一致"],
    },
    {
        "step_id": "S-1796655786369-2a2dc9f4",
        "name": "audit",
        "attestation": (
            "盲审审计：核对交付清单与卡内范围一一对应（8 文件），确认无 schema/数据/依赖变更、"
            "无越权 apply/close、无生产数据迁移；证据/台账提交 adac5ea 与代码提交 60b5bff 分离；"
            "披露项 6 条均可在证据中定位；结论与实测一致。"
            "允许的 contract allowed_edit_scope 仅列证据文件，与 C1/C2 一致（步骤目标=证据），"
            "代码变更按卡 objective/acceptance 授权并在 checkpoint 逐文件披露，未扩大冻结范围之外的其他改动。"
        ),
        "clauses": [
            {"clause": "交付清单完整且与卡范围一致", "result": "pass",
             "evidence": "checkpoint §1：codegraph_source.rs + mod.rs + snapshot_state.rs + metrics_handlers.rs + fs_handlers.rs + daemon_client_handlers.rs + cli/main.py + server/daemon_client.py"},
            {"clause": "提交与台账可追溯", "result": "pass",
             "evidence": "代码 60b5bff；证据/台账 adac5ea；ledger 新增 t1796655786359_cgd2_delivery_20261208；commit message 含 task_id"},
            {"clause": "披露充分性", "result": "pass",
             "evidence": "checkpoint §3 六条 + legacy-fallback §4 环境缺口；含默认 file_count 口径变化、graph 数据级未验证、runtime 未上线、A2/B 排除、无 FTS、search ws 约束"},
            {"clause": "仓库卫生", "result": "pass",
             "evidence": "仅白名单 add；无关 untracked deliverables/*_20261207.md 未纳入提交；未触碰 EPIC 与其他卡"},
        ],
        "checks": COMMON_CHECKS + ["git status：仅本卡 8 代码文件 + 证据/台账入库"],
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
            "request_id": f"req-cgd2-reviewer-pass-20261208-{idx:02d}",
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
