#!/usr/bin/env python3
"""CG-D1P-FTS（T-1796686658959-3ffdd30c）Reviewer 盲审 verdict 提交脚本。

独立复核对象：
- 证据提交 f6949c8（6 files, +537：4 份证据 + 2 个脚本）
- 台账提交 7ecff51（追加 CG-D1P-FTS entry，+24/-1 纯追加）
- 独立核验：graph.db 30 表/3 触发器/9 个 FTS 对象；graph_fts_state=25166；
  MATCH/LIKE 三列集合等价 575/575、726/726、143/143、239/239；fn(<3字符) 0/6043 设计回退；
  graph.db 660B8704…（29,122,560 B）；备份 38304578…（17,408,000 B）存在；
  cas.db 5A571FC8… 不变；证据 hash 4/4 匹配。
"""
from __future__ import annotations

import hashlib
import json
import sys

sys.path.insert(0, "C:/git_work")

from callwarden.server.daemon_client import HttpDaemonRpcClient  # noqa: E402

TASK_ID = "T-1796686658959-3ffdd30c"
CONTRACT_ID = "TC-T-1796686658959-3ffdd30c"
CONTRACT_REVISION = 1
CONTRACT_HASH = "sha256:1e5c329a82787b9f81ba82365bece750644ffb3fb3b9ca156c0b5d63ee2bdd35"
ROLE_CONTRACT_ID = "rcl-T-1796686658959-3ffdd30c-reviewer"
ROLE_CONTRACT_REVISION = 1
ROLE_CONTRACT_HASH = "sha256:3e8debc9adca99d95e5e7cb25b53ff50e41fdf18a89a3f943dd353bcfef34f0b"
SNAPSHOT_ID = "46708fcb3dc17ee8"  # collab publish generation 5
LEASE_TOKEN = "b9e13b29e7294d5de417b4071e03868c209e0a42218f45a0bfe1e3842798b7f3"
FENCING = 1

AGENT_ID = "reviewer-adr-s3"
AGENT_INSTANCE_ID = "reviewer-adr-s3-inst1"
MODEL_ID = "DeepSeek-V4.1-Flash"
ROLE = "reviewer"
SESSION_ID = "reviewer-adr-s3-20261203"

EVIDENCE_COMMIT = "f6949c86fea7c8b4ac453086c5ab90584de96d3c"
LEDGER_COMMITS = ["7ecff51"]
EVIDENCE = [
    (".design/architecture-adr-convergence/evidence/cgd1p-fts-precheck.md",
     "c3a0533b5103f1a5459cca068cfe40b7de31b200c2e02cdb6ff4579a5fca9b38"),
    (".design/architecture-adr-convergence/evidence/cgd1p-fts-build.md",
     "f157f1f51d69bb1164b05e0df3936dc1aa15b560b7ae4e8734ee99c438f2d155"),
    (".design/architecture-adr-convergence/evidence/cgd1p-fts-verify.md",
     "1ce4bca59aff505f1ee2f778b7dcb9f307f122475503dd050582182a932df750"),
    (".design/architecture-adr-convergence/evidence/cgd1p-fts-checkpoint.md",
     "5200ec2ba68fe98d4bc0d8f68a5ef55f1a81924974e93f90626806730a5c23de"),
]

COMMON_CHECKS = [
    "git show --stat f6949c8：6 files, +537/-0（4 证据 + 2 脚本），零源码改动",
    "独立重算证据 SHA-256 4/4 与 report 一致（c3a0533b/f157f1f5/1ce4bca5/5200ec2b）",
    "独立只读复核 graph.db：30 表、3 触发器（ai/ad/au）、9 个 FTS 对象、graph_fts_state=25166",
    "MATCH/LIKE 三列集合等价：graph 575/575、query 726/726、search 143/143、handler 239/239；fn 0/6043 设计回退",
    "graph.db 660B8704…611A（29,122,560 B）；cas.db 5A571FC8…E7EC355A 不变；备份 38304578…F172ADC（17,408,000 B）存在",
    "4/4 steps done；inbound handoff=executor_ready_for_review（event 21623），status=review",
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
        "runtime_hash": "trae-cgd1p-fts-reviewer",
    }


STEPS = [
    {
        "step_id": "S-1796686658981-4149e020",
        "name": "precheck",
        "attestation": (
            "盲审 precheck：核对 FTS 建库前基线。graph.db 17,408,000 B / SHA-256 38304578…F172ADC，"
            "24 表、无任何 FTS 对象；源表 blob_symbols/snapshots/paths=25,166/1/1,479；"
            "cas.db 5A571FC8…E7EC355A；建库入口为 daemon 内置 ensure_graph_schema+rebuild_blob_symbols_fts"
            "（graph_store/schema.rs:393-440，无外部脚本写库）；§6 冻结 8 项验收标准与回滚基线。"
            "证据可独立复现，未改任何库/代码。"
        ),
        "clauses": [
            {"clause": "建库前基线完整（库 hash/表数/源表行数/无 FTS 对象）", "result": "pass",
             "evidence": "precheck §1-§3；独立核对备份 38304578…（17,408,000 B）与写前一致"},
            {"clause": "建库路径冻结（daemon 内置，无外部写库）", "result": "pass",
             "evidence": "precheck §4-§5；schema.rs ensure_graph_schema/rebuild_blob_symbols_fts 静态复核一致"},
            {"clause": "验收标准与回滚基线可执行", "result": "pass",
             "evidence": "precheck §6：8 项验收+备份 hash 锚点；checkpoint §5 回滚路径与之一致"},
            {"clause": "证据 hash 与 report 一致", "result": "pass",
             "evidence": "cgd1p-fts-precheck.md sha256 c3a0533b…9b38 独立重算匹配"},
        ],
        "checks": COMMON_CHECKS + ["只读核查：precheck 阶段无任何写操作"],
    },
    {
        "step_id": "S-1796686658981-414c9fa4",
        "name": "implement",
        "attestation": (
            "盲审实现：建库过程与产物可核验。停 daemon→备份 graph.db（hash 与写前一致）→重启→"
            "cw graph-model repo list 触发 ensure_graph_schema+rebuild：24→30 表（blob_symbols_fts + "
            "4 影子表 + graph_fts_state），三触发器 ai/ad/au，回填 25,166 行并标记 state；"
            "graph.db 17,408,000→29,122,560 B / 660B8704…611A；只读重放幂等通过；"
            "cas.db 与备份 hash 不变。E_GOVERNANCE_DB_UNAVAILABLE(no such table: repos) 属建库后 "
            "graph_model RPC 的既有 schema 分裂，已披露并登记 G-D1P-GOV-1，不影响本卡目标。"
        ),
        "clauses": [
            {"clause": "写前备份且 hash 锚定", "result": "pass",
             "evidence": "build §1-§2；备份 38304578…（17,408,000 B）独立重算匹配"},
            {"clause": "FTS 对象齐备（虚表+4 影子表+state+3 触发器）", "result": "pass",
             "evidence": "独立只读复核：30 表、9 个 FTS 对象名、3 触发器"},
            {"clause": "回填行数与 state 标记", "result": "pass",
             "evidence": "graph_fts_state=('blob_symbols_fts',25166,…)；fts 行数=源表 25,166"},
            {"clause": "幂等与不变性", "result": "pass",
             "evidence": "build §4 只读重放 OK/marked=25166；cas.db 5A571FC8…、备份 hash 不变"},
            {"clause": "schema 分裂披露（G-D1P-GOV-1）", "result": "pass",
             "evidence": "build §7 如实记录 repos 缺表失败时点在 FTS 建表之后；owner_route=planner"},
        ],
        "checks": COMMON_CHECKS + ["独立复核 graph.db 新旧 SHA：38304578…（备份）→ 660B8704…（现库）"],
    },
    {
        "step_id": "S-1796686658981-414d4d78",
        "name": "test",
        "attestation": (
            "盲审测试：独立重跑直接 SQL 验证。MATCH/LIKE 三列集合等价 graph 575/575、query 726/726、"
            "search 143/143、handler 239/239；fn(<3字符) FTS=0/LIKE=6,043，按设计由 "
            "query_graph_search 内部 LIKE 回退（search.rs:91-116，build_fts_query 对 CJK/<3字符 返回 Err）；"
            "复合词 query_graph_search 双侧均 0 且集合相等，precheck『>0』期望对复合词不成立，"
            "属验收口径偏差而非 FTS 缺陷。双轮 CLI 冒烟（graph pid 21636 / legacy pid 10780）结果一致，"
            "如实披露 CLI search 不传 workspace_instance_id 恒走 legacy；files 未切 K 层计数"
            "归因 G-D1P-GOV-1，明确标注未达成、不计入 PASS，未夸大结论。"
        ),
        "clauses": [
            {"clause": "FTS 读路径集合等价（>=3 字符 ASCII）", "result": "pass",
             "evidence": "独立重跑：575/575、726/726、143/143、239/239，与 verify §2 一致"},
            {"clause": "短词/CJK 设计回退", "result": "pass",
             "evidence": "fn FTS=0/LIKE=6,043；search.rs:91-116 回退路径静态复核一致"},
            {"clause": "CLI 冒烟结论诚实（不夸大 FTS graph 路径）", "result": "pass",
             "evidence": "verify §1：graph/legacy 两轮结果一致→CLI 不传 workspace_instance_id；改用 SQL 权威验证"},
            {"clause": "未达成项归因与披露", "result": "pass",
             "evidence": "verify §4：files 仍 2301，归因 G-D1P-GOV-1，标注未达成不计入 PASS"},
            {"clause": "不变性", "result": "pass",
             "evidence": "cas.db 5A571FC8…、备份 38304578…、源表 25,166/1/1,479 全部一致"},
        ],
        "checks": COMMON_CHECKS + ["独立重跑等价性核验脚本一次，结果与 verify 证据一致"],
    },
    {
        "step_id": "S-1796686658981-414db3d0",
        "name": "audit",
        "attestation": (
            "盲审 audit：交付清单与卡内范围一一对应（零源码改动，交付物为 FTS 对象/回填/备份/"
            "脚本 2 份/证据 4 份）；4/4 steps done；precheck §6 验收逐项对照 8 PASS + 1 未达成"
            "（files 未切 K 层，归因 G-D1P-GOV-1，不计入 PASS）；3 项披露均可定位；"
            "回滚路径可执行（备份覆盖 graph.db）；红线全项核对（未删库/未触碰 EPIC/未 claim D1/D3）。"
            "允许的 contract allowed_edit_scope 仅列证据文件，与 C1/C2/RUNTIME 一致。"
        ),
        "clauses": [
            {"clause": "交付清单完整且与卡范围一致", "result": "pass",
             "evidence": "checkpoint §1：FTS 对象/回填/备份/2 脚本/4 证据；git show f6949c8 仅 6 个证据/脚本文件"},
            {"clause": "验收对照诚实（8 PASS + 1 未达成）", "result": "pass",
             "evidence": "checkpoint §3：files 切 K 层标未达成并归因 G-D1P-GOV-1"},
            {"clause": "披露项可定位", "result": "pass",
             "evidence": "checkpoint §4：G-D1P-GOV-1、复合词口径偏差、CLI search 灰度限制"},
            {"clause": "回滚与红线", "result": "pass",
             "evidence": "checkpoint §5-§6；备份存在且 hash 可核；未触碰 EPIC T-1796108999469-6b442af4"},
        ],
        "checks": COMMON_CHECKS + ["审计核查：台账 7ecff51 纯追加（+24/-1），json 可解析"],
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
            "request_id": f"req-cgd1p-fts-reviewer-pass-20261208-{idx:02d}",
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
