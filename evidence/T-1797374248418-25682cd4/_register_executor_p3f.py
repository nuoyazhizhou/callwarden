"""注册 P3-F executor 独立身份到共享 daemon（只注册，不碰任务数据）。

任务：T-1797374248418-25682cd4（P3-F 纠正 P3-E 读层口径并实测首轮命令提示）
"""
import json
import sys

sys.path.insert(0, r"C:\git_work")

from callwarden.server.daemon_client import HttpDaemonRpcClient  # noqa: E402

AGENT_ID = "wb-p3f-executor-20261215"
AGENT_INSTANCE_ID = "wb-p3f-executor-inst-20261215"
SESSION_ID = "wb-p3f-executor-sess-20261215-7c41d9a2"

client = HttpDaemonRpcClient()
result = client.call("agent.register", {
    "agent_id": AGENT_ID,
    "agent_name": AGENT_ID,
    "agent_instance_id": AGENT_INSTANCE_ID,
    "session_id": SESSION_ID,
    "role": "executor",
    "capabilities": ["p3f-report-errata-controlled-experiment"],
    "identity": {
        "agent_id": AGENT_ID,
        "session_id": SESSION_ID,
        "model_id": "wb-p3f-executor",
        "role": "executor",
        "agent_instance_id": AGENT_INSTANCE_ID,
    },
})
print(json.dumps(result, ensure_ascii=False, indent=2))
