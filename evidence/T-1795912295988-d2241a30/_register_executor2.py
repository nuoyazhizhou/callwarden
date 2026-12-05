"""注册 executor-daemonlive-2 身份到共享 daemon（只注册，不碰任务数据）。"""
import sys

sys.path.insert(0, r"C:\git_work\callwarden")

from callwarden.server.daemon_client import HttpDaemonRpcClient  # noqa: E402

client = HttpDaemonRpcClient()
result = client.call("agent.register", {
    "agent_id": "executor-daemonlive-2",
    "agent_name": "executor-daemonlive-2",
    "agent_instance_id": "executor-daemonlive-2",
    "session_id": "executor-daemonlive-2",
    "role": "executor",
    "capabilities": ["daemon-liveness-executor"],
    "identity": {
        "agent_id": "executor-daemonlive-2",
        "session_id": "executor-daemonlive-2",
        "model_id": "Sage-S2.1-Flash",
        "role": "executor",
        "agent_instance_id": "executor-daemonlive-2",
    },
})
print("register result:", result)
