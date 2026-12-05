"""注册 executor-rustgap 身份到共享 daemon（只注册，不碰任务数据）。

任务：T-1796201799946-e2c41a07（rust-gap-write-audit-read / GAP#3-rust）
"""
import json
import sys

sys.path.insert(0, r"C:\git_work\callwarden")

from callwarden.server.daemon_client import HttpDaemonRpcClient  # noqa: E402

AGENT_INSTANCE_ID = "executor-rustgap"

client = HttpDaemonRpcClient()
result = client.call("agent.register", {
    "agent_id": AGENT_INSTANCE_ID,
    "agent_name": AGENT_INSTANCE_ID,
    "agent_instance_id": AGENT_INSTANCE_ID,
    "session_id": AGENT_INSTANCE_ID,
    "role": "executor",
    "capabilities": ["rust-gap-write-audit-read-executor"],
    "identity": {
        "agent_id": AGENT_INSTANCE_ID,
        "session_id": AGENT_INSTANCE_ID,
        "model_id": "executor-rustgap",
        "role": "executor",
        "agent_instance_id": AGENT_INSTANCE_ID,
    },
})
print(json.dumps(result, ensure_ascii=False, indent=2))
