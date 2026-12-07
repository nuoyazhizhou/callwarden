#!/usr/bin/env python3
"""CG-D1P-RUNTIME（T-1796686653832-0e661544）Reviewer 盲审 verdict 提交脚本。

独立复核对象：
- 证据提交 2961b0b（7 files, +648：4 份证据 + 3 个脚本）
- 台账提交 76f9b7a / 458d220（追加 CG-D1P-RUNTIME entry；458d220 为格式回归）
- 独立核验：exe SHA-256 89CC0D8B…/55,747,072 B；daemon.json task_db_path=callwarden.db；
  D1/D2/D3/本卡/FTS 卡可见；codegraph_source 观测面；C1 2,190 字符正文；C2 命中 search.rs:52；
  graph.db 38304578…、cas.db 5A571FC8… 与部署前基线一致；证据 hash 4/4 匹配。
"""
from __future__ import annotations

import hashlib
import json
import sys

sys.path.insert(0, "C:/git_work")

from callwarden.server.daemon_client import HttpDaemonRpcClient  # noqa: E402

TASK_ID = "T-1796686653832-0e661544"
CONTRACT_ID = "TC-T-1796686653832-0e661544"
CONTRACT_REVISION = 1
CONTRACT_HASH = "sha256:c5d72c267392d98ee35bfcb56f79f145ce966fdb93b9a23df19b2b346d7fab2c"
ROLE_CONTRACT_ID = "rcl-T-1796686653832-0e661544-reviewer"
ROLE_CONTRACT_REVISION = 1
ROLE_CONTRACT_HASH = "sha256:3e8debc9adca99d95e5e7cb25b53ff50e41fdf18a89a3f943dd353bcfef34f0b"
SNAPSHOT_ID = "0052ab8c50e07fb3"  # collab publish generation 5
LEASE_TOKEN = "b94cb6699223afd744753d9b83bd604409b041d9fd6037c78e623cc493e58c1f"
FENCING = 1

AGENT_ID = "reviewer-adr-s3"
AGENT_INSTANCE_ID = "reviewer-adr-s3-inst1"
MODEL_ID = "DeepSeek-V4.1-Flash"
ROLE = "reviewer"
SESSION_ID = "reviewer-adr-s3-20261203"

EVIDENCE_COMMIT = "2961b0bbcd110d148b61ed4fc54fd6503596d1f2"
LEDGER_COMMITS = ["76f9b7a84eee191dad29b46405c1b119f14764f8", "458d220626cb4e161d123912079ba0830ddacb06"]
EVIDENCE = [
    (".design/architecture-adr-convergence/evidence/cgd1p-runtime-precheck.md",
     "8b705ebdaf3cd08967d046dfe093185328e10687cb538f40b3f6acac2c56e502"),
    (".design/architecture-adr-convergence/evidence/cgd1p-runtime-deploy.md",
     "8a2404c65b2e268b7e0f09c3513d5b58257e4ef3752af774c3bc178d4f981a8b"),
    (".design/architecture-adr-convergence/evidence/cgd1p-runtime-verify.md",
     "85da038d080bbb67ea7b4810f3de2b45e502721019b980745f4561f77325062b"),
    (".design/architecture-adr-convergence/evidence/cgd1p-runtime-checkpoint.md",
     "7f14c5a10a2b0534c20435b655d735c090673987ff79ecd6aba2e132ac82af08"),
]

COMMON_CHECKS = [
    "git show --stat 2961b0b：7 files, +648/-0（4 证据 + 3 脚本），零源码改动",
    "独立重算证据 SHA-256 4/4 与 report 一致（8b705ebd/8a2404c6/85da038d/7f14c5a1）",
    "runtime exe SHA-256 89CC0D8B…BBB33433，55,747,072 B；daemon.json task_db_path=…\\callwarden.db",
    "D1/D2/D3/本卡/FTS 卡经 daemon 查询均可见；cw status codegraph_source=legacy(configured=default…)",
    "C1 workspace.file.symbol_content 返回 2,190 字符；C2 sql_fallback_search_symbols 命中 search.rs:52",
    "graph.db 38304578…F172ADC / cas.db 5A571FC8…E7EC355A 与部署前基线一致；4/4 steps done，status=review",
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
        "runtime_hash": "trae-cgd1p-runtime-reviewer",
    }


STEPS = [
    {
        "step_id": "S-1796686653857-0fddaae0",
        "name": "precheck",
        "attestation": (
            "盲审 precheck：核对运行态与配置基线。旧 daemon pid=27584 / exe SHA-256 E6744F6D…（12-06），"
            "早于 C1(b624f6a)/C2(8e4cec4)/D2(60b5bff)；daemon.json task_db_path=governance.db 与真实权威 "
            "callwarden.db 不一致（callwarden.db tasks=1959/CG-D=5/CG-C=2；governance.db 的 CG-D 为旧阶段已 closed 部署卡）；"
            "precheck 同时冻结了解析优先级 env>config>default 与回滚基线。证据可独立复现，未改配置/未部署。"
        ),
        "clauses": [
            {"clause": "基线记录完整（进程/exe/config/任务库/库 hash）", "result": "pass",
             "evidence": "precheck §1/§2/§3/§6；独立核对 exe 基线 E6744F6D、config 54D4F534、graph.db 38304578、cas.db 5A571FC8"},
            {"clause": "缺口识别与解析链结论正确", "result": "pass",
             "evidence": "config.rs resolve_authority_task_db_path 优先级与 daemon_autostart._config_declared_task_db 注入逻辑静态复核一致"},
            {"clause": "只读（未改配置/未部署/未写库）", "result": "pass",
             "evidence": "precheck §9；本步 report 前无 file 变更（git status 仅新增证据/脚本）"},
        ],
        "checks": COMMON_CHECKS + ["只读核查：precheck 阶段无任何写操作"],
    },
    {
        "step_id": "S-1796686653858-0feddb68",
        "name": "implement",
        "attestation": (
            "盲审实现：配置变更与部署物可核验。daemon.json 已由 54D4F534… 变为 EE02040F… 且 task_db_path=callwarden.db，"
            "其余键不变；备份 daemon.json.bak-cgd1p-20261208_073905 与旧内容同 hash；runtime exe 已替换为 89CC0D8B…（55,747,072 B），"
            "备份 previous-20261208_073905 保留旧 exe E6744F6D…；启动前显式清除两个 env，故为配置驱动而非 env 覆盖。"
        ),
        "clauses": [
            {"clause": "task_db_path 与真实任务权威一致，其余配置不变", "result": "pass",
             "evidence": "独立读取 daemon.json：task_db_path=C:\\Users\\wanpi\\.callwarden\\callwarden.db，registry/data_root/stage_toggle/toolchain 原值"},
            {"clause": "runtime 为新二进制且旧件可回滚", "result": "pass",
             "evidence": "当前 exe hash 89CC0D8B…、size 55747072；previous-20261208_073905 存在且旧 hash E6744F6D…"},
            {"clause": "按配置启动（非 env 覆盖）", "result": "pass",
             "evidence": "deploy 脚本打印 env CW_DAEMON_TASK_DB=<unset>/CW_CODEGRAPH_SOURCE=<unset>；新进程命令行裸 exe"},
            {"clause": "不删/不移库文件", "result": "pass",
             "evidence": "graph.db/cas.db hash 与 precheck 基线逐字节一致"},
        ],
        "checks": COMMON_CHECKS + ["部署物独立核验：exe/config 双 hash 与备份目录齐备"],
    },
    {
        "step_id": "S-1796686653858-0feea5c0",
        "name": "test",
        "attestation": (
            "盲审测试：独立执行读取面验证。连续两次重启（17828→31368→24168）后 D1/D2/D3/本卡/FTS 卡仍全部可见；"
            "D1 next-action 返回正常投影（无 E_TASK_NOT_FOUND/E_TASK_WORKSPACE_UNBOUND）；codegraph_source 观测面出现；"
            "C1 正文 2,190 字符、C2 命中 search.rs:52-117；graph.db/cas.db hash 不变；daemon.json 未被重启改写。"
            "披露的 claim_current_step 投影缺口为既有问题，不作为本卡失败项。"
        ),
        "clauses": [
            {"clause": "重启不丢卡（任务库权威持久生效）", "result": "pass",
             "evidence": "verify §1/§2；独立 cw task show 5 张卡状态与期望一致"},
            {"clause": "workspace binding 有效", "result": "pass",
             "evidence": "D1 next-action 正常投影；无 E_TASK_NOT_FOUND/E_TASK_WORKSPACE_UNBOUND"},
            {"clause": "C1/C2/D2 能力冒烟", "result": "pass",
             "evidence": "独立重跑 cgd1p_runtime_smoke.py：content_len=2190、C2 results_count=1、codegraph_source.source=legacy"},
            {"clause": "库文件与配置不变性", "result": "pass",
             "evidence": "graph.db 38304578…、cas.db 5A571FC8…；daemon.json EE02040F…"},
        ],
        "checks": COMMON_CHECKS + ["独立重跑冒烟脚本一次，结果与 verify 证据一致"],
    },
    {
        "step_id": "S-1796686653858-0fef0574",
        "name": "audit",
        "attestation": (
            "盲审 audit：交付范围、缺口处置、披露与回滚均落证据。G-D2-ENV-1/ENV-2、G-D1-5 判为已修复；"
            "G-D2-ENV-3 部分（FTS 归 T-1796686658959-3ffdd30c）；toolchain_db_path 与 task_db_path 同库披露为历史默认口径；"
            "回滚步骤可执行（旧 exe + 旧 config + 显式任务库）。零源码改动，未触碰 EPIC 与 D1/D3。"
        ),
        "clauses": [
            {"clause": "交付范围与卡内验收逐项对应", "result": "pass",
             "evidence": "checkpoint §1/§2 与独立核验一致（7 项全 PASS）"},
            {"clause": "缺口处置分类准确（无越权声明）", "result": "pass",
             "evidence": "checkpoint §3；G-D1-4/FTS 未声明完成，明确转前置卡"},
            {"clause": "红线与回滚", "result": "pass",
             "evidence": "checkpoint §5/§6；备份物存在且 hash 可核"},
        ],
        "checks": COMMON_CHECKS + ["审计核查：缺口表与前置卡边界一致，无越权关闭 G-D1-4"],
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
            "request_id": f"req-cgd1p-runtime-reviewer-pass-20261208-{idx:02d}",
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
