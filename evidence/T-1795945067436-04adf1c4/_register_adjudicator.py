"""注册 adjudicator-lastgasp-01 独立身份到共享 daemon（只注册，不碰任务数据）。"""
import sys

sys.path.insert(0, r"C:\git_work")

from callwarden.server.daemon_client import HttpDaemonRpcClient  # noqa: E402

client = HttpDaemonRpcClient()
result = client.call("agent.register", {
    "agent_id": "adjudicator-lastgasp-01",
    "agent_name": "adjudicator-lastgasp-01",
    "agent_instance_id": "adjudicator-lastgasp-01-inst",
    "session_id": "adjudicator-lastgasp-01-sess",
    "role": "reviewer",
    "capabilities": ["alm-adjudication"],
    "identity": {
        "agent_id": "adjudicator-lastgasp-01",
        "session_id": "adjudicator-lastgasp-01-sess",
        "model_id": "adjudicator-lastgasp-01",
        "role": "reviewer",
        "agent_instance_id": "adjudicator-lastgasp-01-inst",
    },
})
print("register result:", result)
