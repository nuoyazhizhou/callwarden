"""Final release after successful handoff (event 25544 persisted, reviewer_pass).
The r41 run lost its lease token when lease.release failed on param name: the lease domain
(task_collab_lease.rs handle_lease_release) reads params["token"], while verdict/handoff read
params["lease_token"]. Recovery: re-acquire (fencing counter increments), release with "token",
read final projection. Mirrors A6 r42_release_final.json precedent.
"""

import json
import subprocess
import sys
from pathlib import Path

sys.path.insert(0, r"C:\git_work")
from callwarden.server.daemon_client import HttpDaemonRpcClient  # noqa: E402

TASK_ID = "T-1797300767880-a0067788"
WS_INST = "4baea3ff12c2ea5c"
CANONICAL = r"C:/git_work/callwarden"

IDENTITY = {
    "agent_id": "wb-rev-t1797300767880-ho-r1",
    "agent_instance_id": "inst-wb-rev-t1797300767880-ho-r1-20261226",
    "session_id": "sess-wb-rev-t1797300767880-ho-r1-20261226-c7d2",
    "model_id": "sage-2.1-flash",
    "role": "reviewer",
    "client_id": "workbuddy-local",
    "provider": "workbuddy",
    "model_mode": "reviewer-audit",
    "runtime_hash": "cw-reviewer-t1797300767880-ho-r1-20261226-v1",
}

EV = Path(r"C:/git_work/callwarden/evidence/T-1797300767880-a0067788/r1-20261226/review")

client = HttpDaemonRpcClient()

# 0) projection readback: expect handoff visible (adjudication_pending)
proj0 = json.loads(subprocess.run(
    ["cw", "task", "next-action", TASK_ID, "--workspace-instance-id", WS_INST, "--json"],
    cwd=CANONICAL, capture_output=True, text=True, encoding="utf-8", errors="replace").stdout)
print("PROJECTION_PRE_RELEASE:", json.dumps({k: proj0.get(k) for k in ("lifecycle_status", "workflow_status", "current_role", "next_role", "next_action", "decision", "action", "review")}, ensure_ascii=False))

# 1) re-acquire reviewer lease (lost token superseded via fencing)
lease = client.call("lease.acquire", {
    "task_id": TASK_ID,
    "role": "reviewer",
    "ttl_seconds": 3600,
    "identity": IDENTITY,
})
raw_token = lease.get("token", "")
assert raw_token, f"lease.acquire returned no token: {sorted(lease.keys())}"
print("LEASE_REACQUIRED:", json.dumps({k: lease.get(k) for k in ("lease_id", "fencing_counter", "expires_at", "role")}, ensure_ascii=False))

# 2) release with the lease-domain param name "token" (NOT "lease_token")
release = client.call("lease.release", {
    "task_id": TASK_ID,
    "role": "reviewer",
    "token": raw_token,
    "identity": IDENTITY,
})
print("RELEASE:", json.dumps({k: release.get(k) for k in ("status", "fencing_counter", "released_at")}, ensure_ascii=False))

# 3) final projection
proj1 = json.loads(subprocess.run(
    ["cw", "task", "next-action", TASK_ID, "--workspace-instance-id", WS_INST, "--json"],
    cwd=CANONICAL, capture_output=True, text=True, encoding="utf-8", errors="replace").stdout)
print("PROJECTION_FINAL:", json.dumps({k: proj1.get(k) for k in ("lifecycle_status", "workflow_status", "current_role", "next_role", "next_action", "decision", "action", "review")}, ensure_ascii=False))

out = {
    "task_id": TASK_ID,
    "step_id": "S-1797300767903-a165c96c",
    "reviewer_identity": {k: IDENTITY[k] for k in ("agent_id", "agent_instance_id", "session_id", "model_id", "role")},
    "projection_pre_release": {k: proj0.get(k) for k in ("lifecycle_status", "workflow_status", "current_role", "next_role", "next_action", "decision", "action", "review")},
    "lease_reacquire": {k: lease.get(k) for k in ("lease_id", "fencing_counter", "expires_at", "role")},
    "lease_release": release,
    "final_projection": {k: proj1.get(k) for k in ("lifecycle_status", "workflow_status", "current_role", "next_role", "next_action", "decision", "action", "review")},
    "note": "lease.release 参数名为 token（lease 域 task_collab_lease.rs），与 verdict/handoff 的 lease_token 不同；r41 首次 release 因此以 invalid_params: 缺少 token 失败，本脚本以正确参数名完成释放。token 未落盘。",
    "token_redaction": "lease token 仅进程内使用，未落盘未回显（Req 11.2 / role-protocol §7）",
}
(EV / "r42_release_final.json").write_text(json.dumps(out, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
print("RECEIPT:", EV / "r42_release_final.json")
