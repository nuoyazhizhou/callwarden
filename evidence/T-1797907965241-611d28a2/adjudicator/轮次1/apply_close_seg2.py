# -*- coding: utf-8 -*-
"""G4 Adjudicator 第二段（主理人已批准）：apply/close 收尾。

权威链路（role-protocol.md §adjudicator-apply-close-lease）：
  1. 前置复读：task 投影（期待 READY/ADJUDICATE）+ reviewer lease 无 active
  2. lease.acquire：外层 role=reviewer，identity=本人注册五字段（identity.role=adjudicator）
  3. task.apply（lease_token + fencing_counter + identity）→ 复读投影（期待 applied_pending_close）
  4. task.close（同一 reviewer 作用域凭据）→ 复读投影（期待 closed/completed/COMPLETE）
  5. lease.release（同 role + 同 identity + 同 token）→ 复读无 active lease

安全纪律：
  - raw token 只存在于本进程内存，不打印、不落盘、不进 evidence；
  - 任一步被拒（结构化错误）原样输出 code+message 并以非零码退出，不重试、不绕过；
  - 回执脱敏后写入 adjudicator/轮次1/apply-close-receipt-r1.md（新文件，不动已钉扎清单）。
"""
import json
import sys
from datetime import datetime
from hashlib import sha256
from pathlib import Path

for _p in (r"C:/git_work", r"C:/git_work/callwarden"):
    if _p not in sys.path:
        sys.path.insert(0, _p)

from server.daemon_client import HttpDaemonRpcClient, DaemonRemoteError  # noqa: E402

TASK = "T-1797907965241-611d28a2"
AGENT_ID = "wb-adj-g4-611d28a2"
INSTANCE_ID = "inst-wb-adj-g4-611d28a2-20261222"
SESSION_ID = "sess-wb-adj-g4-611d28a2-20261222-c8fe6ca5"
MODEL_ID = "workbuddy"
ROLE_OUTER = "reviewer"          # lease 外层作用域（apply/close 受保护写要求）
TTL_SECONDS = 1800

IDENTITY = {
    "agent_id": AGENT_ID,
    "agent_instance_id": INSTANCE_ID,
    "session_id": SESSION_ID,
    "model_id": MODEL_ID,
    "role": "adjudicator",       # 本人注册身份恒为 adjudicator
}

RECEIPT_PATH = Path(__file__).resolve().parent / "apply-close-receipt-r1.md"

client = HttpDaemonRpcClient()
log = {"generated_at": datetime.now().isoformat(timespec="seconds"), "steps": []}


def step(name, payload):
    log["steps"].append({"step": name, **payload})
    print(f"=== {name} ===")
    print(json.dumps(payload, ensure_ascii=False, indent=2, default=str))


def projection():
    s = client.call("task.status", {"task_id": TASK})
    g = s.get("governance", {})
    return {
        "lifecycle_status": s.get("lifecycle_status"),
        "workflow_status": s.get("workflow_status"),
        "decision": g.get("decision"),
        "action": g.get("action"),
        "current_role": g.get("current_role"),
        "next_action": g.get("next_action"),
        "blocking_reasons": g.get("blocking_reasons"),
        "review_state": (g.get("review") or {}).get("state"),
    }


def fail(name, err):
    """原样回报结构化错误并停止（不重试不绕过）。"""
    detail = {"error": str(err), "code": getattr(err, "code", ""), "step": name}
    step(name, {"rejected": detail})
    print(f"FATAL: {name} 被拒，原样回报并停止", file=sys.stderr)
    sys.exit(2)


# ---------- 0) 前置复读 ----------
try:
    before = projection()
    lease_before = client.call("lease.status", {"task_id": TASK, "role": ROLE_OUTER})
except DaemonRemoteError as e:
    fail("prefetch", e)
step("0-preflight", {"projection": before, "reviewer_lease": lease_before})
if lease_before.get("status") == "active":
    print("FATAL: reviewer lease 仍 active，拒绝重复 acquire", file=sys.stderr)
    sys.exit(2)

# ---------- 1) lease.acquire（外层 reviewer，identity=adjudicator 本人）----------
try:
    lease = client.call("lease.acquire", {
        "task_id": TASK,
        "role": ROLE_OUTER,
        "ttl_seconds": TTL_SECONDS,
        "identity": IDENTITY,
    })
except DaemonRemoteError as e:
    fail("lease.acquire", e)
raw_token = lease.get("token", "")
if not raw_token:
    print(f"FATAL: lease.acquire 未返回 raw token: {json.dumps(lease, ensure_ascii=False)}", file=sys.stderr)
    sys.exit(2)
counter = lease.get("fencing_counter")
step("1-lease.acquire", {
    "ok": True,
    "lease_id": lease.get("lease_id"),
    "role": ROLE_OUTER,
    "fencing_counter": counter,
    "acquired_at": lease.get("acquired_at"),
    "expires_at": lease.get("expires_at"),
    "holder_identity": {k: IDENTITY[k] for k in ("agent_id", "agent_instance_id", "session_id", "model_id", "role")},
    "raw_token": "<in-process only, not logged>",
})

try:
    lease_check = client.call("lease.status", {"task_id": TASK, "role": ROLE_OUTER})
except DaemonRemoteError as e:
    fail("lease.status(after acquire)", e)
step("1b-lease.status", lease_check)
if lease_check.get("status") != "active" or lease_check.get("lease_id") != lease.get("lease_id"):
    print("FATAL: acquire 后复读未确认 active lease", file=sys.stderr)
    sys.exit(2)

apply_close_args = {
    "task_id": TASK,
    "reviewer": "reviewer",
    "identity": IDENTITY,
    "lease_token": raw_token,
    "fencing_counter": counter,
}

# ---------- 2) task.apply → 复读（期待 applied_pending_close）----------
try:
    apply_res = client.call("task.apply", apply_close_args)
except DaemonRemoteError as e:
    fail("task.apply", e)
step("2-task.apply", apply_res)
after_apply = projection()
step("2b-projection(after apply)", after_apply)

# ---------- 3) task.close → 复读（期待 closed/completed/COMPLETE）----------
try:
    close_res = client.call("task.close", apply_close_args)
except DaemonRemoteError as e:
    fail("task.close", e)
step("3-task.close", close_res)
after_close = projection()
step("3b-projection(after close)", after_close)

# ---------- 4) lease.release → 复读无 active ----------
try:
    release_res = client.call("lease.release", {
        "task_id": TASK,
        "role": ROLE_OUTER,
        "token": raw_token,
        "identity": IDENTITY,
    })
except DaemonRemoteError as e:
    fail("lease.release", e)
step("4-lease.release", release_res)
lease_after = client.call("lease.status", {"task_id": TASK, "role": ROLE_OUTER})
step("4b-lease.status(after release)", lease_after)

# ---------- 5) 断言终态 ----------
expectations = {
    "apply -> applied_pending_close": after_apply.get("workflow_status") == "applied_pending_close",
    "close -> lifecycle closed": after_close.get("lifecycle_status") == "closed",
    "close -> workflow completed": after_close.get("workflow_status") == "completed",
    "close -> decision COMPLETE": after_close.get("decision") == "COMPLETE",
    "close -> no blocking": not after_close.get("blocking_reasons"),
    "lease released (no active)": lease_after.get("status") != "active",
}
step("5-assertions", expectations)
ok_all = all(expectations.values())

# ---------- 6) 脱敏回执落盘（新文件，不动已钉扎清单） ----------
def sanitize(obj):
    if isinstance(obj, dict):
        return {k: ("<redacted>" if k in ("token", "lease_token") else sanitize(v)) for k, v in obj.items()}
    if isinstance(obj, list):
        return [sanitize(v) for v in obj]
    return obj

receipt_md = [
    "# G4-STREAM-BARRIER · Adjudicator 第二段 apply/close 回执（轮次 1 · 脱敏）",
    "",
    f"- task_id: {TASK}",
    f"- dispatch_id: REQ15-G4-STREAM-BARRIER-611d28a2",
    f"- 裁决官（五字段）: {AGENT_ID} / {INSTANCE_ID} / {SESSION_ID} / {MODEL_ID} / adjudicator",
    f"- lease 作用域: 外层 role={ROLE_OUTER}（apply/close 受保护写），identity.role=adjudicator（本人注册身份）",
    f"- raw token: 未落盘、未输出（仅本进程内使用）；lease_id={lease.get('lease_id')}，fencing_counter={counter}",
    "",
    "## 步骤回执（daemon 实读）",
    "",
    "```json",
    json.dumps(sanitize(log), ensure_ascii=False, indent=2, default=str),
    "```",
    "",
    "## 终态断言",
    "",
    "```json",
    json.dumps(expectations, ensure_ascii=False, indent=2),
    "```",
    "",
    f"- 全部断言通过: {ok_all}",
    "",
]
RECEIPT_PATH.write_text("\n".join(receipt_md), encoding="utf-8")
receipt_hash = sha256(RECEIPT_PATH.read_bytes()).hexdigest()
print(f"receipt written: {RECEIPT_PATH}")
print(f"receipt sha256: {receipt_hash}")

sys.exit(0 if ok_all else 3)
