"""T-1798224762221-d28a77dc reviewer 治理收尾（独立评审，盲审 first pass）。

身份已注册（wb-rev-t1798224-r1，role=reviewer，lease L-23d42b48682acf86）。
本脚本：verdict.submit（blind_first_pass, overall=pass）-> task.handoff
（reviewer_pass -> adjudicator）-> lease.release -> 复读投影。
"""
import json
import os
import sys
from pathlib import Path

sys.path.insert(0, r"C:\git_work")
from callwarden.server.daemon_client import HttpDaemonRpcClient

TASK_ID = "T-1798224762221-d28a77dc"
STEP_ID = "S-1798224762227-d2db73e4"
AGENT_ID = "wb-rev-t1798224-r1"
INSTANCE_ID = "inst-wb-rev-t1798224-r1-20261225b"
SESSION_ID = "sess-wb-rev-t1798224-r1-20261225b"
VERDICT_REQUEST_ID = "verdict-t1798224-r1-blind-r1"
HANDOFF_REQUEST_ID = "handoff-t1798224-reviewer-pass-r1"
SNAPSHOT_ID = "e1edc9a198a73205"
VIEW_MANIFEST_HASH = "sha256:a928db67adb85df826540a8a82f352d299b82828962a8d48b5851c8f59f476b2"

manifest = sorted(
    (Path(os.environ["USERPROFILE"]) / ".callwarden").glob("http-daemon.*.manifest.json"),
    key=lambda p: p.stat().st_mtime,
    reverse=True,
)[0]
endpoint = json.loads(manifest.read_text(encoding="utf-8"))["endpoint"]
client = HttpDaemonRpcClient(endpoint=endpoint, verify_health=False, validate_manifest=False)

identity = {
    "agent_id": AGENT_ID,
    "agent_instance_id": INSTANCE_ID,
    "client_id": "workbuddy-local",
    "provider": "workbuddy",
    "model_id": "sage-2.1-flash",
    "model_mode": "reviewer-independent",
    "system_fingerprint": "",
    "session_id": SESSION_ID,
    "role": "reviewer",
    "runtime_hash": "cw-reviewer-independent-v1",
}

# 1) 复用已持有 lease（credentials.bin 落盘 token）
creds = json.loads((Path(os.environ["USERPROFILE"]) / ".callwarden" / "role-sessions" / AGENT_ID / "credentials.bin").read_text(encoding="utf-8"))
raw_token = creds["lease_token"]
fencing = creds["fencing_counter"]

# 2) verdict.submit（blind_first_pass）
findings = []

clause_results = [
    {"clause": "AC1", "result": "pass", "evidence": "独立复跑 ruff --isolated --select F401 server/ scripts/ tests/ 全部 All checks passed（0 条）；19 条原始命中逐条五分类核验：server 7 条（agent_protocol subprocess 顶层非探测、agent_watcher watchdog×4 与 daemon_mutex/metrics wintypes×2 为 try 块内搭车导入）全删，tests 12 条全删；保留豁免仅 cli/main.py（release.config_loader try/except 双路径探测，11075-11097 行亲核）与 db/db_lsp.py（pylsp 探测 + db/ 禁触），pyproject 注释逐条有归属说明"},
    {"clause": "AC2", "result": "pass", "evidence": "独立复跑项目配置 ruff check server/ 与 pyproject.toml 均 All checks passed；tests/ 7 条错误逐条基线归因（E402×1 test_cli_journal.py、F821×3 test_d2 基线 git show HEAD 同规则 4 errors→本版 3、F841×3 test_req15_receipt_isolated.py，均非 F401 类、非本卡引入）；db/db_base.py 20 条按原批注留待其任务，本卡零触碰"},
    {"clause": "AC3", "result": "pass", "evidence": "独立复跑 test_cert_expiry_monitor.py + test_d3_real_process_spawn_guard.py + test_cli_daemon_stop.py 共 24 passed；executor 全量 11 文件合跑 101 passed/4 failed/0 error，4 failed（tools_summary @mcp.tool(meta=...) TypeError）经 git show HEAD 基线版本合跑复现完全相同失败集——既有 FastMCP 兼容失败，与本卡删除 patch 导入无关；首轮合跑 1 个 teardown ERROR 经基线+复跑双验证为并行会话写 Production_Data_Root 时间窗口重叠的偶发环境错误"},
    {"clause": "AC4", "result": "pass", "evidence": "git show 64f89e87 --name-only 独立核验：16 个代码文件全部在卡面白名单内（pyproject.toml + server×4 + tests×11），db/ 路径 0 条；grep 独立核验删除符号（watchdog 事件×4/wintypes×2/subprocess）全仓生产代码零引用、无星号导入、无 getattr 动态引用；cli/main.py:13724 等外部导入仅引用保留名（run_agent_watcher_loop/HAS_WATCHDOG/AgentWatcher/_AgentChangeHandler）"},
]

verdict = client.call("verdict.submit", {
    "task_id": TASK_ID,
    "step_id": STEP_ID,
    "contract_id": "TC-T-1798224762221-d28a77dc",
    "contract_revision": 1,
    "contract_hash": "sha256:d7a7052c6dee0da4d6a45a5b99d072b592fedd48258aae52aceb4764ee3ca8ee",
    "role_contract_id": "rcr-T-1798224762221-d28a77dc-reviewer-r1",
    "role_contract_revision": 1,
    "role_contract_hash": "sha256:b1a1a191dafd68e79a0af4c48b7c326ec393a124135d51f508bdbddaef29a746",
    "phase": "blind_first_pass",
    "overall": "pass",
    "snapshot_id": SNAPSHOT_ID,
    "view_manifest_hash": VIEW_MANIFEST_HASH,
    "request_id": VERDICT_REQUEST_ID,
    "clause_results": clause_results,
    "findings": findings,
    "attestation": (
        "独立评审（wb-rev-t1798224-r1 / inst-wb-rev-t1798224-r1-20261225b / sess-wb-rev-t1798224-r1-20261225b）"
        "对固定代码版本 64f89e8721a3a57bb5aa1e6632655c214f069254（基线 a95b9ae212fb92055eb9dea1bda2c0361c97976c）"
        "完成盲审：未采信 executor 自报，全部独立取证——git show 逐行核对主提交与 ledger 提交 diff；"
        "独立复跑 isolated F401（server/scripts/tests 全零）与项目配置 ruff（server/pyproject 全绿）；"
        "独立 grep 核验 7 个删除符号全仓零引用（含 re-export/星号/getattr 动态引用三路径）；"
        "独立复跑 3 个涉事测试文件 24 passed；4 failed 与 7 errors 逐条基线归因（git show HEAD 复现）；"
        "证据哈希 c4afccea0545ff93 与 daemon 树外归档（evidence-archive/.../v1/）逐字节一致。"
        "工作树中 docs/architecture.md 与 tests/test_architecture_doc.py 的未提交修改经时间戳核验为并行会话"
        "OBS003 WIP 实时写入，executor 未触碰、未纳入提交，处理正确。无 MASKING（纯导入删除，无断言放宽）。"
        "本 verdict 为独立专业判断。"
    ),
    "identity": identity,
    "lease_token": raw_token,
    "fencing_counter": fencing,
})
print("verdict.submit ok:", {k: verdict.get(k) for k in ("verdict_id", "event_id", "success", "status")})

# 3) task.handoff（reviewer_pass -> adjudicator）
handoff = client.call("task.handoff", {
    "task_id": TASK_ID,
    "from_role": "reviewer",
    "outcome": "reviewer_pass",
    "next_role": "adjudicator",
    "next_action": "adjudicate_current_verdict",
    "reason": (
        "T-1798224762221-d28a77dc reviewer PASS（盲审 first pass）：LEFTOVER5-R1 F401 收口实现正确——"
        "19 条命中五分类处置无遗漏无掩盖（server 搭车导入×7 删除、tests×12 删除、cli/main+db/db_lsp 真实探测豁免保留"
        "并注明理由、db/db_base 20 条按批注留待其任务、备份目录未动）；pyproject 撤销 3 个 server 豁免后"
        "isolated 与项目配置 ruff 双路径全绿；涉事测试 101 passed/4 failed（基线同失败，既有 FastMCP 兼容）；"
        "严格 16 白名单文件、db/ 零触碰。四 AC 独立复验通过，无 findings。交独立 Adjudicator 裁决关单。"
    ),
    "independence_requirement": "required",
    "request_id": HANDOFF_REQUEST_ID,
    "step_id": STEP_ID,
    "report_request_id": VERDICT_REQUEST_ID,
    "evidence_path": "evidence/T-1798224762221-d28a77dc/step3-verify-ac.md",
    "evidence_hash": "c4afccea0545ff93f998abc1952996d7288cbf103f4d86f798dee0c864932e93",
    "lease_token": raw_token,
    "fencing_counter": fencing,
    "identity": identity,
})
print("task.handoff ok:", {k: handoff.get(k) for k in ("status", "event_id", "replayed", "request_id")})

# 4) lease.release
release = client.call("lease.release", {
    "task_id": TASK_ID,
    "lease_token": raw_token,
    "identity": identity,
})
print("lease.release ok:", {k: release.get(k) for k in ("status", "fencing_counter", "released_at")})

receipt = {
    "task_id": TASK_ID,
    "step_id": STEP_ID,
    "lease": {"lease_id": creds.get("lease_id"), "fencing_counter": fencing},
    "verdict_request_id": VERDICT_REQUEST_ID,
    "verdict_response": verdict,
    "handoff_request_id": HANDOFF_REQUEST_ID,
    "handoff_response": handoff,
    "lease_release": release,
}
out = Path(__file__).resolve().parent / "reviewer-verdict-receipt.json"
out.write_text(json.dumps(receipt, ensure_ascii=False, indent=2), encoding="utf-8")
print("receipt written:", out)
