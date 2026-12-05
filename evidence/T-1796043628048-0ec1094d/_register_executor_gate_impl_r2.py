"""注册 executor-gate-impl-t1796-r2 身份到共享 daemon（只注册，不碰任务数据）。

session 为全新自造 uuid：d27d226a-35ad-4306-bb46-9be6818c7f6c
不复用任何缓存 session/token。
"""
import sys

sys.path.insert(0, r"C:\git_work\callwarden")

from callwarden.server.daemon_client import HttpDaemonRpcClient  # noqa: E402

AGENT_ID = "executor-gate-impl-t1796-r2"
SESSION_ID = "d27d226a-35ad-4306-bb46-9be6818c7f6c"

client = HttpDaemonRpcClient()
result = client.call("agent.register", {
    "agent_id": AGENT_ID,
    "agent_name": AGENT_ID,
    "agent_instance_id": AGENT_ID,
    "session_id": SESSION_ID,
    "role": "executor",
    "capabilities": ["gate-impl-executor"],
    "identity": {
        "agent_id": AGENT_ID,
        "session_id": SESSION_ID,
        "model_id": "GLM-5.3-Flash",
        "role": "executor",
        "agent_instance_id": AGENT_ID,
    },
})
print("register result:", result)
