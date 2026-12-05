#!/usr/bin/env python3
"""注册 supersede 执行所需的双身份（agent.register，HTTP RPC）。

背景：task.supersede P0-H 门禁要求 reviewer lease holder 与 acting adjudicator
为不同的已注册身份（agent/instance/session 三者分离）。本脚本注册：
  - reviewer-supersede-s1（role=reviewer）：持有旧任务 reviewer 租约
  - adjudicator-adr-s1（role=adjudicator）：调用 task.supersede 的 acting 身份
"""
from __future__ import annotations

import json
import sys

sys.path.insert(0, "C:/git_work")

from callwarden.server.daemon_client import HttpDaemonRpcClient  # noqa: E402

MODEL_ID = "DeepSeek-V4.1-Flash"


def build_identity(agent_id: str, instance_id: str, session_id: str, role: str) -> dict:
    return {
        "agent_id": agent_id,
        "agent_instance_id": instance_id,
        "client_id": f"trae-{role}",
        "provider": "trae",
        "model_id": MODEL_ID,
        "model_mode": "agent",
        "system_fingerprint": "trae",
        "session_id": session_id,
        "role": role,
        "runtime_hash": f"trae-{agent_id}",
    }


AGENTS = [
    (
        "reviewer-supersede-s1",
        "reviewer-supersede-s1-inst1",
        "reviewer-supersede-s1-20261202",
        "reviewer",
    ),
    (
        "adjudicator-adr-s1",
        "adjudicator-adr-s1-inst1",
        "adjudicator-adr-s1-20261202",
        "adjudicator",
    ),
]


def main() -> int:
    client = HttpDaemonRpcClient()
    for agent_id, instance_id, session_id, role in AGENTS:
        res = client.call("agent.register", {
            "agent_id": agent_id,
            "agent_name": agent_id,
            "capabilities": [f"governance-{role}"],
            "identity": build_identity(agent_id, instance_id, session_id, role),
        })
        print(f"=== agent.register {agent_id} ({role}) ===")
        print(json.dumps(res, ensure_ascii=False, indent=1))
    return 0


if __name__ == "__main__":
    sys.exit(main())
