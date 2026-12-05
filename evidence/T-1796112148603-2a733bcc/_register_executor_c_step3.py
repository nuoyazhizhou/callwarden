"""注册 executor-c-step3 身份到共享 daemon（只注册，不碰任务数据）。"""
import sys

sys.path.insert(0, r"C:\git_work\callwarden")

from callwarden.server.daemon_client import HttpDaemonRpcClient  # noqa: E402

AGENT_ID = "executor-c-step3"
INSTANCE_ID = "executor-c-step3"
SESSION_ID = "sess-executor-c-step3-pytest-baseline"
MODEL_ID = "claude"

client = HttpDaemonRpcClient()
result = client.call("agent.register", {
    "agent_id": AGENT_ID,
    "agent_name": "executor-c-step3",
    "agent_instance_id": INSTANCE_ID,
    "session_id": SESSION_ID,
    "role": "executor",
    "capabilities": ["pytest-baseline-reconciliation-executor"],
    "identity": {
        "agent_id": AGENT_ID,
        "session_id": SESSION_ID,
        "model_id": MODEL_ID,
        "role": "executor",
        "agent_instance_id": INSTANCE_ID,
    },
})
print("register result:", result)
