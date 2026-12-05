"""注册 adjudicator-legacyfix 身份到共享 daemon（只注册，不碰任务数据）。

任务：T-1796187953825-70595ac9（第三方遗留生产缺陷收口）裁决轮。
identity_policy=legacy_identity_v1；与 executor-legacyfix / reviewer-legacyfix 的
agent_instance_id / session_id 均不同（独立性满足投影 different_agent_instance_from/
different_session_from 约束）。
"""
import json
import sys

sys.path.insert(0, r"C:\git_work\callwarden")

from callwarden.server.daemon_client import HttpDaemonRpcClient  # noqa: E402

AGENT_ID = "adjudicator-legacyfix"
INSTANCE_ID = "adjudicator-legacyfix"
SESSION_ID = "sess-adjudicator-legacyfix-20261203-r1"
MODEL_ID = "workbuddy"

client = HttpDaemonRpcClient()
result = client.call("agent.register", {
    "agent_id": AGENT_ID,
    "agent_name": AGENT_ID,
    "agent_instance_id": INSTANCE_ID,
    "session_id": SESSION_ID,
    "role": "adjudicator",
    "capabilities": ["legacy-drift-production-fix-adjudication"],
    "identity": {
        "agent_id": AGENT_ID,
        "session_id": SESSION_ID,
        "model_id": MODEL_ID,
        "role": "adjudicator",
        "agent_instance_id": INSTANCE_ID,
    },
})
print(json.dumps(result, ensure_ascii=False, indent=2))
