"""注册 testdebt-executor-r1 executor 身份到共享 daemon（仅注册，不碰任务数据）。

REQ-GOV-TESTDEBT-STEpless / T-1796195986964-c5fc6c60
全新身份，与 implementer/reviewer/adjudicator 零重叠（E_GOVERNANCE_CROSS_ROLE_INDEPENDENCE）。
"""
import sys

sys.path.insert(0, r"C:\git_work")

from callwarden.server.daemon_client import HttpDaemonRpcClient  # noqa: E402

AGENT_ID = "testdebt-executor-r1"
INSTANCE_ID = "testdebt-executor-r1-inst1"
SESSION_ID = "sess-testdebt-executor-r1-20261202"
MODEL_ID = "hy4flash-free"

client = HttpDaemonRpcClient()
result = client.call("agent.register", {
    "agent_id": AGENT_ID,
    "agent_name": "testdebt-executor-r1",
    "agent_instance_id": INSTANCE_ID,
    "session_id": SESSION_ID,
    "role": "executor",
    "capabilities": ["stepless-test-debt-cleanup"],
    "identity": {
        "agent_id": AGENT_ID,
        "session_id": SESSION_ID,
        "model_id": MODEL_ID,
        "role": "executor",
        "agent_instance_id": INSTANCE_ID,
    },
})
print("register result:", result)
