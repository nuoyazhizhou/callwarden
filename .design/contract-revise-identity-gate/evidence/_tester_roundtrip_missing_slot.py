"""tester 独立验收（T-1796102753284-fb28ec7c / AC-1 live 复核）：
对已部署（d775832, PID 36756）daemon 做 task.contract_revise 缺槽位拒绝 round-trip。

与 executor step#5 probe（req-rip-audit-rt1-missingslot）的差异：
- 独立 request_id：req-rip-tester-rt1-missingslot（被拒请求写 dedupe，重试须换新 ID）
- tester 身份：callwarden-alm-tester（独立验收身份）
- 只做拒绝臂——合法槽位 envelope 会真实落库 r2 mutation，验收不做。

预期：E_CONTRACT_IDENTITY_POLICY_MISSING（门禁臂 task_collab_contract.rs:1203-1215，
位于授权分流之前），且 contract revision 链零污染（r1 仍为 latest）。
"""
import json
import sys

sys.path.insert(0, r"C:\git_work\callwarden")

from callwarden.server.daemon_client import HttpDaemonRpcClient  # noqa: E402

TASK_ID = "T-1796102753284-fb28ec7c"
EXPECTED_HASH = "sha256:0530f4dc4c099345c200150968d979520b34645f37c03f7f9ecc169558b1aac9"
REQUEST_ID = sys.argv[1] if len(sys.argv) > 1 else "req-rip-tester-rt1-missingslot"

# 缺 identity_policy 槽位的合法形态 envelope（结构对齐 Rust 负矩阵臂），
# 其余参数与本任务真实绑定一致；凭据字段为 tester 身份 + 占位 lease
# （源码顺序：槽位门禁臂先于 legacy 路径的 require_lease_params /
# verify_registered_identity / validate_reviewer_lease_for_adjudication，
# 占位 lease 不影响拒绝臂结论，如实记录）。
envelope = {
    "contract_id": "TC-T-1796102753284-fb28ec7c",
    "revision": 2,
    "supersedes_revision": 1,
    "supersedes_contract_hash": EXPECTED_HASH,
    "profile": "code_change",
    "objective": "tester acceptance round-trip: missing slot must be rejected",
    "source_provenance": "rip-tester-rt1",
    "interfaces": ["cw.py task contract-revise"],
    "allowed_edit_scope": [".design/contract-revise-identity-gate/evidence/tester-acceptance.md"],
    "acceptance_clauses": ["AC-1 tester live round-trip"],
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
    "evidence_path": ".design/contract-revise-identity-gate/evidence/tester-acceptance.md",
    "evidence_hash": "unavailable-tester-rejection-probe",
    "lease_token": "tester-probe-lease-placeholder",
    "fencing_counter": 1,
    "identity": {
        "agent_id": "callwarden-alm-tester",
        "session_id": "sess-callwarden-alm-tester-rip",
        "model_id": "workbuddy-agent",
        "role": "tester",
        "agent_instance_id": "inst-callwarden-alm-tester-rip",
    },
    "actor": "callwarden-alm-tester",
}

client = HttpDaemonRpcClient()
try:
    result = client.call("task.contract_revise", params)
    print("UNEXPECTED SUCCESS (gate missing?):", json.dumps(result, ensure_ascii=False)[:500])
    sys.exit(1)
except Exception as exc:  # noqa: BLE001 —— 拒绝以异常形式返回，记录完整语义
    print("round-trip rejection (expected):")
    print("  type:", type(exc).__name__)
    print("  detail:", str(exc)[:800])

print()
print("verification: contract chain must remain r1")
