"""注册 reviewer-r8 独立身份到共享 daemon（只注册，不碰任务数据）。"""
import sys

sys.path.insert(0, r"C:\git_work")

from callwarden.server.daemon_client import HttpDaemonRpcClient  # noqa: E402

client = HttpDaemonRpcClient()
result = client.call("agent.register", {
    "agent_id": "reviewer-r8",
    "agent_name": "reviewer-r8",
    "agent_instance_id": "reviewer-r8-inst",
    "session_id": "reviewer-r8-sess",
    "role": "reviewer",
    "capabilities": ["alm-review"],
    "identity": {
        "agent_id": "reviewer-r8",
        "session_id": "reviewer-r8-sess",
        "model_id": "reviewer-r8",
        "role": "reviewer",
        "agent_instance_id": "reviewer-r8-inst",
    },
})
print("register result:", result)
