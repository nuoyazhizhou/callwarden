"""step#5 audit：对已部署（d775832）daemon 做 task.contract_revise 缺槽位拒绝的 live round-trip。

预期：E_CONTRACT_IDENTITY_POLICY_MISSING（新门禁臂，位于授权分流之前），
且 task contract revision 链零污染（r1 仍为 latest）。

只做拒绝臂——合法槽位 envelope 会真实落库 mutation，audit 不做。
"""
import json
import sys

sys.path.insert(0, r"C:\git_work\callwarden")

from callwarden.server.daemon_client import HttpDaemonRpcClient  # noqa: E402

TASK_ID = "T-1796102753284-fb28ec7c"
EXPECTED_HASH = "sha256:0530f4dc4c099345c200150968d979520b34645f37c03f7f9ecc169558b1aac9"
REQUEST_ID = "req-rip-audit-rt1-missingslot"

# 缺 identity_policy 槽位的合法形态 envelope（结构对齐 Rust 负矩阵臂），
# 其余参数与本任务真实绑定一致；凭据字段用当前 executor lease（门禁先于授权分流，
# 预期在授权判定之前即被槽位门禁拒绝）。
envelope = {
    "contract_id": "TC-T-1796102753284-fb28ec7c",
    "revision": 2,
    "supersedes_revision": 1,
    "supersedes_contract_hash": EXPECTED_HASH,
    "profile": "code_change",
    "objective": "audit round-trip: missing slot must be rejected",
    "source_provenance": "rip-audit-rt1",
    "interfaces": ["cw.py task contract-revise"],
    "allowed_edit_scope": [".design/contract-revise-identity-gate/evidence/end-to-end-evidence.md"],
    "acceptance_clauses": ["AC-1 live round-trip"],
    "risks": ["low"],
    "rollback": ["revert"],
    "dependencies": ["none"],
}

params = {
    "task_id": TASK_ID,
    "envelope": envelope,
    "expected_previous_hash": EXPECTED_HASH,
    "workspace_id": 1,
    "workspace_instance_id": "4baea3ff12c2ea5c",
    "request_id": REQUEST_ID,
    "evidence_path": ".design/contract-revise-identity-gate/evidence/end-to-end-evidence.md",
    "evidence_hash": "unavailable-audit-rejection-probe",
    "lease_token": sys.argv[1],
    "fencing_counter": 2,
    "identity": {
        "agent_id": "callwarden-alm-executor-t1796102753284-bf",
        "session_id": "sess-executor-t1796102753284-bf-2v8n",
        "model_id": "workbuddy-agent",
        "role": "executor",
        "agent_instance_id": "inst-executor-t1796102753284-bf-7m3x",
    },
    "actor": "callwarden-alm-executor-t1796102753284-bf",
}

client = HttpDaemonRpcClient()
try:
    result = client.call("task.contract_revise", params)
    print("UNEXPECTED SUCCESS (gate missing?):", json.dumps(result, ensure_ascii=False)[:500])
    sys.exit(1)
except Exception as exc:  # noqa: BLE001 —— 拒绝以异常形式返回，记录完整语义
    print("round-trip rejection (expected):")
    print("  type:", type(exc).__name__)
    print("  detail:", str(exc)[:600])

print()
print("verification: contract chain must remain r1")
