#!/usr/bin/env python3
"""注册 S3 snapshot 任务闭环所需的 reviewer 身份（agent.register，HTTP RPC）。

独立性要求（bundle §14）：reviewer 的 agent/instance/session 三者不得与
executor-adr-s1 / executor-adr-s1-inst1 / executor-adr-s1-20261202 冲突。
adjudicator-adr-s1 已在 supersede 任务注册（session 20261202，不同 agent_id）。
本脚本注册：
  - reviewer-adr-s1（role=reviewer）：持有 T-1796110066832-ef0e7350 reviewer 租约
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


def main() -> int:
    client = HttpDaemonRpcClient()
    res = client.call("agent.register", {
        "agent_id": "reviewer-adr-s1",
        "agent_name": "reviewer-adr-s1",
        "capabilities": ["governance-reviewer"],
        "identity": build_identity(
            "reviewer-adr-s1",
            "reviewer-adr-s1-inst1",
            "reviewer-adr-s1-20261203",
            "reviewer",
        ),
    })
    print("=== agent.register reviewer-adr-s1 (reviewer) ===")
    print(json.dumps(res, ensure_ascii=False, indent=1))
    return 0


if __name__ == "__main__":
    sys.exit(main())
