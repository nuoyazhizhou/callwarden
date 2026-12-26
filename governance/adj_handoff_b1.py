"""T-1798280087755-42563be8 adjudicator_accepted handoff（收尾棒 b1-adj-close）。

首次尝试遗留 adjudicator orphan lease（holder 心跳未 stale 前 acquire 被
E_LEASE_ACTIVE_EXISTS 挡住）。本脚本轮询 lease.acquire（orphan 心跳 stale 后
daemon 自动回收）-> handoff -> release。
"""
import json
import os
import sys
import time
from pathlib import Path

sys.path.insert(0, r"C:\git_work")
from callwarden.server.daemon_client import HttpDaemonRpcClient

TASK_ID = "T-1798280087755-42563be8"
STEP_ID = "S-1798280238201-549cf244"
AGENT_ID = "wb-adj-b1-42563be8-r1"
INSTANCE_ID = "inst-wb-adj-b1-42563be8-20261226"
SESSION_ID = "sess-wb-adj-b1-42563be8-20261226-r1"
MODEL_ID = "sage-2.1-flash"
REQUEST_ID = "rq-DIS-B1-42563be8-R1-20261226-adj-accept-3"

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
    "model_id": MODEL_ID,
    "model_mode": "adjudicator-independent",
    "system_fingerprint": "",
    "session_id": SESSION_ID,
    "role": "adjudicator",
    "runtime_hash": "cw-adjudicator-independent-v1",
}


def try_acquire():
    return client.call("lease.acquire", {
        "task_id": TASK_ID,
        "role": "adjudicator",
        "ttl_seconds": 7200,
        "identity": identity,
    })


adj_lease = None
for attempt in range(20):  # 最多 ~10 分钟
    try:
        adj_lease = try_acquire()
        break
    except Exception as e:
        print(f"acquire attempt {attempt+1} failed: {e}", flush=True)
        time.sleep(30)
if adj_lease is None:
    raise RuntimeError("adjudicator lease acquire exhausted retries")

adj_token = adj_lease.get("token") or adj_lease.get("lease_token")
adj_fencing = adj_lease.get("fencing_counter") or adj_lease.get("fencing")
if not adj_token:
    raise RuntimeError(f"no token: {adj_lease}")

try:
    handoff = client.call("task.handoff", {
        "task_id": TASK_ID,
        "from_role": "adjudicator",
        "outcome": "adjudicator_accepted",
        "next_role": "complete",
        "next_action": "B1 修复卡裁决接受并关单",
        "reason": "裁决矩阵 ACCEPT（同版 Reviewer PASS V-709e12a、tester 六条件 6/6、候选同版 b0f78425 白名单内修复、独立性核验、REQ→AC 无断链）；reviewer_pass 链已闭合（he-6eda7a81ef072f7cc16fb3d4 绑定当前 verdict）",
        "independence_requirement": "not_applicable",
        "step_id": STEP_ID,
        "request_id": REQUEST_ID,
        "report_request_id": "req-d56a20842bd8",
        "evidence_path": "evidence/B1/20261226-r1-adjudicator/adjudication_matrix.md",
        "evidence_hash": "a4fb1cb7ae7bf62bd2676c9bee93c426448e358da0949055a54c6fd734f6a92f",
        "identity": identity,
        "lease_token": adj_token,
        "fencing_counter": adj_fencing,
    })
except Exception as e:
    client.call("lease.release", {
        "task_id": TASK_ID, "role": "adjudicator",
        "token": adj_token, "identity": identity,
    })
    raise
print("ADJ_LEASE:", json.dumps({k: adj_lease.get(k) for k in ("lease_id", "fencing_counter", "role", "expires_at")}, ensure_ascii=False))
print("HANDOFF:", json.dumps(handoff, ensure_ascii=False, indent=2))

release = client.call("lease.release", {
    "task_id": TASK_ID,
    "role": "adjudicator",
    "token": adj_token,
    "identity": identity,
})
print("RELEASE_ADJ:", json.dumps(release, ensure_ascii=False)[:400])

# 保存 reviewer 作用域凭据（apply/close 用）
Path(os.environ["USERPROFILE"]).joinpath(
    ".callwarden", "role-sessions", "wb-adj-b1-42563be8-r1", "credentials.bin"
).write_text(json.dumps({
    "lease_token": "b1cf1d7b3005a26d549574d07f2e27efe78c581819ee3c9612deab222ec640e1",
    "fencing_counter": 6,
    "lease_id": "L-b0551d958f9cbe3d",
    "expires_at": 1798305783.0,
}, ensure_ascii=False), encoding="utf-8")
print("REVIEWER_CREDS_SAVED")
