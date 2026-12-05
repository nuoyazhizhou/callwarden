"""注册 executor-baseline2 身份到共享 daemon（只注册，不碰任务数据）。"""
import sys

sys.path.insert(0, r"C:\git_work\callwarden")

from callwarden.server.daemon_client import HttpDaemonRpcClient  # noqa: E402

AGENT_ID = "callwarden-alm-executor-t1796112148603-b2"
INSTANCE_ID = "inst-executor-t1796112148603-b2-4t2"
SESSION_ID = "sess-executor-t1796112148603-b2-8q1"

client = HttpDaemonRpcClient()
result = client.call("agent.register", {
    "agent_id": AGENT_ID,
    "agent_name": "executor-baseline2",
    "agent_instance_id": INSTANCE_ID,
    "session_id": SESSION_ID,
    "role": "executor",
    "capabilities": ["pytest-baseline-reconciliation-executor"],
    "identity": {
        "agent_id": AGENT_ID,
        "session_id": SESSION_ID,
        "model_id": "Sage-S2.1-Flash",
        "role": "executor",
        "agent_instance_id": INSTANCE_ID,
    },
})
print("register result:", result)
