"""注册 executor-b-final 身份到共享 daemon（只注册，不碰任务数据）。

step#5 audit（T-1796102753284-fb28ec7c）：部署 + 回归 + 证据。
"""
import sys

sys.path.insert(0, r"C:\git_work\callwarden")

from callwarden.server.daemon_client import HttpDaemonRpcClient  # noqa: E402

AGENT_ID = "callwarden-alm-executor-t1796102753284-bf"
INSTANCE_ID = "inst-executor-t1796102753284-bf-7m3x"
SESSION_ID = "sess-executor-t1796102753284-bf-2v8n"

client = HttpDaemonRpcClient()
result = client.call("agent.register", {
    "agent_id": AGENT_ID,
    "agent_name": "executor-b-final",
    "agent_instance_id": INSTANCE_ID,
    "session_id": SESSION_ID,
    "role": "executor",
    "capabilities": ["contract-revise-identity-gate-audit"],
    "identity": {
        "agent_id": AGENT_ID,
        "session_id": SESSION_ID,
        "model_id": "workbuddy-agent",
        "role": "executor",
        "agent_instance_id": INSTANCE_ID,
    },
})
print("register result:", result)
