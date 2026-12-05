#!/usr/bin/env python3
"""In-memory orchestration of reviewer lease -> verdict -> recheck -> release.
Raw lease token is never printed, never written to any file.
"""
import json
import subprocess
import sys
import uuid

CW = "cw.py"
TASK = "T-1796091515334-939d4a7c"
STEP = "S-1796091515390-96f56ec0"
AGENT = "callwarden-alm-reviewer-t1796091515334-r1"
INST = "inst-reviewer-t1796091515334-r1-a7f3c2"
SESS = "sess-reviewer-t1796091515334-r1-b9d4e6"
MODEL = "hunyuan-hy"
ROLE = "reviewer"

TC_ID = "TC-T-1796091515334-939d4a7c"
TC_HASH = "sha256:7c2c0beb427551261a16566ee5f7bef207c25ed1e6ca704f855fb10e2aae8797"
RC_ID = "rcl-T-1796091515334-939d4a7c-reviewer"
RC_HASH = "sha256:3e8debc9adca99d95e5e7cb25b53ff50e41fdf18a89a3f943dd353bcfef34f0b"
SNAP = "1b8518e892e04b96"
VMAN = "efc1343c74cd322a29a0a1a9eb8589d1efa3da36fcb811eb0abf8edaba5dc0c5"
REQ_ID = "req-review-t1796091515334-r1-" + str(uuid.uuid4())

ATTEST = (
    "独立评审R1:全新reviewer身份(instance/session均不同于executor);"
    "只读复核commit 03f068a(父c40d709)8文件diff+快照1b8518e892e04b96+双合同rev1+5份证据哈希复算一致;"
    "canonical独立重跑 lease 52/0 与 task_loop 262/0 全绿;"
    "检测逻辑与E_LEASE_AMBIGUOUS_ACTIVE传播经12点逐点源码核验正确且未误映射FENCING_STALE;"
    "因must级AC-1五入口行为级取证不完整且冻结范围task_loop/lifecycle_lease_test.rs未修改,判BLOCKED;"
    "未apply/未close/未supersede/未裁决,任务停留review"
)

findings = [
    {
        "severity": "block",
        "subject": "[owner_route=executor][in_scope][AC-1] 五入口行为级取证不完整+冻结范围测试文件遗漏",
        "fact": (
            "where: 4条新测试全部在 task_collab_tests_lease.rs, 仅行为级覆盖 validate_lease_for_mutation 与共享helper; "
            "task_collab_lease.rs(acquire/release/extend)、task_loop/lifecycle_lease.rs(validate/recover/write_acquire/write_renew/write_release)、"
            "report_handoff.rs::check_lease、task_collab_lifecycle_apply.rs(reviewer/close holder) 共11处取行点仅编译+回归覆盖; "
            "brief §三冻结的 task_loop/lifecycle_lease_test.rs 未改. "
            "root_cause: AC-1为must级, 明确要求对acquire/report/release/extend/adjudicate五入口逐一构造双active行验证返回E_LEASE_AMBIGUOUS_ACTIVE且无写入; "
            "当前仅1入口行为级成立, 其余靠共享helper单测+代码审读推断. 证据文档§3.1把单条validate测试标为整条AC-1覆盖属失实, §5.3自认apply/close无行为取证. "
            "reproduction: 阅读 task_collab_tests_lease.rs 新增4测试 + end-to-end-evidence.md §3.1/§5.3. "
            "impact: fail-closed安全修复的其余入口fail-closed未被测试锁住, 回归可能静默退化. "
            "minimal_fix: 在冻结范围task_loop/lifecycle_lease_test.rs(及必要task_collab_tests_lease.rs)补行为级测试, 每入口以temp_db构造同task executor(N)+implementer(N+1)双active行, "
            "断言返回E_LEASE_AMBIGUOUS_ACTIVE且两行token_hash/counter/status不变(acquire另断言不新增第三行); 更正证据文档§3.1覆盖标注. 纯测试补充, 实现代码无需改. "
            "acceptance: 五入口各有独立行为断言且全绿; blocking=true"
        ),
    },
    {
        "severity": "warn",
        "subject": "[owner_route=executor][in_scope][AC-2] 新触碰取行点缺反向不放松针对性断言",
        "fact": (
            "where: task_collab_lease.rs acquire/release/extend 三处与 task_loop 五处新增检测后, 无单行active+过期/token不匹配/counter过期仍返回"
            "E_LEASE_EXPIRED/E_LEASE_TOKEN_MISMATCH/E_LEASE_FENCING_STALE 且业务码映射不变的针对性新增断言. "
            "root_cause: AC-2与异常矩阵要求反向语义逐项不变; 目前靠既有52+262回归兜底, 但新增检测插入在取行前, 参数/顺序写错可能影响单行路径. "
            "reproduction: 审阅异常矩阵行 vs 新增测试清单. "
            "impact: 单行负向语义无显式锁定. "
            "minimal_fix: 至少为acquire/release/extend各补一条单行负向断言(沿用异常矩阵三行). "
            "acceptance: 三入口单行负向断言全绿且业务码映射不变; blocking=false"
        ),
    },
    {
        "severity": "info",
        "subject": "[owner_route=executor][in_scope] workspace_id=None 检测点不变量应写明",
        "fact": (
            "where: task_collab_lifecycle_ops.rs::validate_lease_for_mutation、report_handoff.rs::check_lease、task_collab_lifecycle_apply.rs 两处holder均以workspace_id=None做歧义检测. "
            "核验: 这四处后续查询也只按task_id定位, 传参一致; task_id为T-<时间戳>-<哈希>全局唯一, 不构成跨任务/跨workspace误判. "
            "minimal_fix: 证据文档显式记录'task_id全局唯一'不变量. blocking=false"
        ),
    },
    {
        "severity": "info",
        "subject": "[owner_route=executor][in_scope] 证据文档行数口径不一致",
        "fact": (
            "where: end-to-end-evidence.md §1 称合计292 insertions/5 deletions, 而 git diff --stat c40d709..03f068a 为8文件370 insertions(含证据文档自身78行); 292实为7个代码/测试文件之和. "
            "minimal_fix: 标明'代码292行+证据文档78行'. 不影响结论; blocking=false"
        ),
    },
]

FINDINGS_JSON = json.dumps(findings, ensure_ascii=False)


def run(args):
    p = subprocess.run([sys.executable, CW] + args, capture_output=True, text=True, encoding="utf-8", errors="replace")
    return p.returncode, p.stdout, p.stderr


def sanitize(obj):
    if isinstance(obj, dict):
        return {k: ("<redacted>" if k in ("token", "lease_token") else sanitize(v)) for k, v in obj.items()}
    if isinstance(obj, list):
        return [sanitize(v) for v in obj]
    return obj


# 1) acquire reviewer lease
rc, out, err = run([
    "lease", "acquire", TASK, "--role", ROLE,
    "--agent-id", AGENT, "--agent-instance-id", INST,
    "--session-id", SESS, "--model-id", MODEL, "--json",
])
print("ACQUIRE_RC=", rc)
try:
    acq = json.loads(out)
except Exception:
    print("ACQUIRE_STDOUT=", out[:800]); print("ACQUIRE_STDERR=", err[:800]); sys.exit(1)
print("ACQUIRE_SANITIZED=", json.dumps(sanitize(acq), ensure_ascii=False))
if rc != 0 or not acq.get("ok"):
    sys.exit(1)
token = acq.get("token") or acq.get("lease_token")
fencing = acq.get("fencing_counter")
if not token or fencing is None:
    print("MISSING TOKEN OR FENCING"); sys.exit(1)
lease_id = acq.get("lease_id")
print("LEASE_ID=", lease_id, "FENCING=", fencing, "TOKEN_PRESENT=", bool(token))

# 2) submit verdict (BLOCKED)
rc, out, err = run([
    "collab", "verdict",
    "--task-id", TASK, "--step-id", STEP,
    "--contract-id", TC_ID, "--contract-hash", TC_HASH, "--contract-revision", "1",
    "--role-contract-id", RC_ID, "--role-contract-hash", RC_HASH, "--role-contract-revision", "1",
    "--snapshot-id", SNAP, "--view-manifest-hash", VMAN, "--request-id", REQ_ID,
    "--phase", "blind_first_pass", "--overall", "block",
    "--attestation", ATTEST, "--findings", FINDINGS_JSON,
    "--agent-id", AGENT, "--agent-instance-id", INST, "--session-id", SESS,
    "--model-id", MODEL, "--role", ROLE,
    "--lease-token", token, "--fencing-counter", str(fencing), "--json",
])
print("VERDICT_RC=", rc)
print("VERDICT_STDOUT=", out[:2000])
print("VERDICT_STDERR=", err[:1500])
verdict_ok = (rc == 0)

# 3) recheck governance projection
rc2, out2, err2 = run(["task", "governance-projection", TASK, "--json"])
print("RECHECK_RC=", rc2)
try:
    proj = json.loads(out2)
    print("RECHECK_STATE=", json.dumps({
        "lifecycle_status": proj.get("lifecycle_status"),
        "workflow_status": proj.get("workflow_status"),
        "review_state": proj.get("review", {}).get("state"),
        "verdicts_count": len(proj.get("verdicts", [])),
        "verdicts_overall": [v.get("overall") for v in proj.get("verdicts", [])],
        "verdicts_findings_count": [len(v.get("findings", [])) if isinstance(v.get("findings"), list) else "n/a" for v in proj.get("verdicts", [])],
        "decision": proj.get("decision"),
        "action": proj.get("action"),
    }, ensure_ascii=False))
except Exception:
    print("RECHECK_STDOUT=", out2[:1200]); print("RECHECK_STDERR=", err2[:800])

# 4) release reviewer lease
rc3, out3, err3 = run([
    "lease", "release", TASK, "--role", ROLE, "--token", token,
    "--agent-id", AGENT, "--agent-instance-id", INST,
    "--session-id", SESS, "--model-id", MODEL, "--json",
])
print("RELEASE_RC=", rc3)
print("RELEASE_STDOUT=", out3[:1200])
print("RELEASE_STDERR=", err3[:800])

# 5) confirm no active reviewer lease remains
rc4, out4, err4 = run(["lease", "status", TASK, "--json"])
print("LEASE_STATUS_RC=", rc4)
print("LEASE_STATUS_STDOUT=", out4[:1600])
print("REQ_ID=", REQ_ID)
print("VERDICT_OK=", verdict_ok)
