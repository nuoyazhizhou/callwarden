"""注册 executor-loopforge-r3 executor 身份到共享 daemon（仅注册，不碰任务数据）。

T-1795466678317-5f23dbcc fix_defect S-0d21409aa12e0c6e6323e474（verdict V-b86fd196b276e15a3d84e775 F1/F2 整改）。
新会话身份，与 reviewer/adjudicator 零重叠。
"""
import sys

sys.path.insert(0, r"C:\git_work")

from callwarden.server.daemon_client import HttpDaemonRpcClient  # noqa: E402

AGENT_ID = "executor-loopforge-r3"
INSTANCE_ID = "executor-loopforge-r3"
SESSION_ID = "sess-executor-loopforge-r3-20261203"
MODEL_ID = "loopforge-executor"

client = HttpDaemonRpcClient()
result = client.call("agent.register", {
    "agent_id": AGENT_ID,
    "agent_name": "executor-loopforge-r3",
    "agent_instance_id": INSTANCE_ID,
    "session_id": SESSION_ID,
    "role": "executor",
    "capabilities": ["remediation-fix-defect"],
    "identity": {
        "agent_id": AGENT_ID,
        "session_id": SESSION_ID,
        "model_id": MODEL_ID,
        "role": "executor",
        "agent_instance_id": INSTANCE_ID,
    },
})
print("register result:", result)
