#!/usr/bin/env python3
"""In-memory orchestration: reviewer lease -> structured task.handoff reviewer_blocked
-> recheck -> release. Same identity as verdict R1. Raw token never printed/persisted.
"""
import json
import subprocess
import sys
import uuid

CW = "cw.py"
TASK = "T-1796091515334-939d4a7c"
AGENT = "callwarden-alm-reviewer-t1796091515334-r1"
INST = "inst-reviewer-t1796091515334-r1-a7f3c2"
SESS = "sess-reviewer-t1796091515334-r1-b9d4e6"
MODEL = "hunyuan-hy"
ROLE = "reviewer"

REQ_ID = "req-handoff-t1796091515334-r1-" + str(uuid.uuid4())
REASON = (
    "reviewer BLOCKED V-1784680fc241f4e03b3137db：AC-1 五入口行为级取证不完整（🔴）"
    "+ AC-2 单行负向断言缺失（🟡）+ 证据文档两处订正（💭）；按 findings 整改后重新提交独立复审"
)


def run(args):
    p = subprocess.run([sys.executable, CW] + args, capture_output=True, text=True,
                       encoding="utf-8", errors="replace")
    return p.returncode, p.stdout, p.stderr


def sanitize(obj):
    if isinstance(obj, dict):
        return {k: ("<redacted>" if k in ("token", "lease_token") else sanitize(v))
                for k, v in obj.items()}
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
print("LEASE_ID=", acq.get("lease_id"), "FENCING=", fencing, "TOKEN_PRESENT=", bool(token))

# 2) structured handoff reviewer_blocked
rc, out, err = run([
    "task", "handoff", TASK,
    "--from-role", "reviewer", "--outcome", "reviewer_blocked",
    "--next-role", "executor", "--next-action", "revise_current_step",
    "--reason", REASON,
    "--independence-requirement", "not_required",
    "--request-id", REQ_ID,
    "--step-id", "S-1796091515390-96f56ec0",
    "--report-request-id", "req-review-t1796091515334-r1-68426603-edd4-4d75-a85c-6bc60c2c2427",
    "--evidence-path", "evidence/T-1796091515334-939d4a7c/reviewer-verdict-r1.md",
    "--evidence-hash", "328f52e02e6b70f2bd098b4b9b2e68149e32e8ef11b22a3f44f934931edeec7e",
    "--agent-id", AGENT, "--agent-instance-id", INST,
    "--session-id", SESS, "--model-id", MODEL, "--role", ROLE,
    "--lease-token", token, "--fencing-counter", str(fencing),
])
print("HANDOFF_RC=", rc)
print("HANDOFF_STDOUT=", out[:2500])
print("HANDOFF_STDERR=", err[:1500])
handoff_ok = (rc == 0)

# 3) recheck next-action
rc2, out2, err2 = run(["task", "next-action", TASK, "--json"])
print("RECHECK_RC=", rc2)
try:
    proj = json.loads(out2)
    print("RECHECK_STATE=", json.dumps({
        "lifecycle_status": proj.get("lifecycle_status"),
        "workflow_status": proj.get("workflow_status"),
        "review": proj.get("review"),
        "decision": proj.get("decision"),
        "action": proj.get("action"),
        "required_role": proj.get("required_role"),
        "assignment_step_id": (proj.get("assignment") or {}).get("step_id"),
        "assignment_role": (proj.get("assignment") or {}).get("role"),
        "assignment_status": (proj.get("assignment") or {}).get("status"),
    }, ensure_ascii=False))
except Exception:
    print("RECHECK_STDOUT=", out2[:1200]); print("RECHECK_STDERR=", err2[:800])

# 4) task show --flat to see fix_defect step and task status
rc3, out3, err3 = run(["task", "show", TASK, "--flat"])
print("SHOW_RC=", rc3)
print("SHOW_STDOUT_HEAD=", out3[:3000])
print("SHOW_STDERR=", err3[:600])

# 5) release reviewer lease
rc4, out4, err4 = run([
    "lease", "release", TASK, "--role", ROLE, "--token", token,
    "--agent-id", AGENT, "--agent-instance-id", INST,
    "--session-id", SESS, "--model-id", MODEL, "--json",
])
print("RELEASE_RC=", rc4)
print("RELEASE_STDOUT=", out4[:1200])
print("RELEASE_STDERR=", err4[:800])

# 6) confirm no active reviewer lease remains
rc5, out5, err5 = run(["lease", "status", TASK, "--json"])
print("LEASE_STATUS_RC=", rc5)
print("LEASE_STATUS_STDOUT=", out5[:1600])

print("REQ_ID=", REQ_ID)
print("HANDOFF_OK=", handoff_ok)
