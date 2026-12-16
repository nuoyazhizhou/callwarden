# -*- coding: utf-8 -*-
"""注册 P3-F adjudicator 独立身份到共享 daemon（只注册，不碰任务数据）。

任务：T-1797374248418-25682cd4（P3-F 纠正 P3-E 读层口径并实测首轮命令提示）
独立性：agent/instance/session 均新注册，不同于 executor（wb-p3f-executor-20261215）
与 reviewer（wb-p3f-reviewer-20261215）。
"""
import json
import secrets
import sys

sys.path.insert(0, r"C:\git_work")

from callwarden.server.daemon_client import HttpDaemonRpcClient  # noqa: E402

AGENT_ID = "wb-p3f-adjudicator-20261216"
AGENT_INSTANCE_ID = "wb-p3f-adjudicator-inst-20261216"
SESSION_ID = "wb-p3f-adjudicator-sess-20261216-" + secrets.token_hex(4)

client = HttpDaemonRpcClient()
result = client.call("agent.register", {
    "agent_id": AGENT_ID,
    "agent_name": AGENT_ID,
    "agent_instance_id": AGENT_INSTANCE_ID,
    "session_id": SESSION_ID,
    "role": "adjudicator",
    "capabilities": ["p3f-final-adjudication"],
    "identity": {
        "agent_id": AGENT_ID,
        "session_id": SESSION_ID,
        "model_id": "workbuddy",
        "role": "adjudicator",
        "agent_instance_id": AGENT_INSTANCE_ID,
    },
})
print("SESSION_ID:", SESSION_ID)
print(json.dumps(result, ensure_ascii=False, indent=2))
