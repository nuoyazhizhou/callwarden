#!/usr/bin/env python3
"""Adjudicator RPC helper for ua-adjudicator-a1 (T-1795466680015-c461ec68 apply/close)."""
from __future__ import annotations

import json
import sys

sys.path.insert(0, "C:/git_work")

from callwarden.server.daemon_client import HttpDaemonRpcClient  # noqa: E402

AGENT_ID = "ua-adjudicator-a1"
AGENT_INSTANCE_ID = "ua-adjudicator-a1-inst"
MODEL_ID = "hunyuan-hy"
SESSION_ID = "sess-ua-adjudicator-a1-1796125694685"


def build_identity() -> dict:
    return {
        "agent_id": AGENT_ID,
        "agent_instance_id": AGENT_INSTANCE_ID,
        "client_id": "workbuddy-adjudicator",
        "provider": "workbuddy",
        "model_id": MODEL_ID,
        "model_mode": "agent",
        "system_fingerprint": "workbuddy",
        "session_id": SESSION_ID,
        "role": "adjudicator",
        "runtime_hash": "workbuddy-ua-adjudicator-a1",
    }


def main() -> int:
    cmd = sys.argv[1]
    client = HttpDaemonRpcClient()
    if cmd == "register":
        res = client.call("agent.register", {
            "agent_id": AGENT_ID,
            "agent_name": AGENT_ID,
            "capabilities": ["governance-adjudication"],
            "identity": build_identity(),
        })
        print(json.dumps(res, ensure_ascii=False, indent=1))
        return 0
    if cmd == "lease":
        task_id = sys.argv[2]
        res = client.call("lease.acquire", {
            "task_id": task_id,
            "role": sys.argv[3],
            "identity": build_identity(),
            "ttl_seconds": 3600,
        })
        print(json.dumps(res, ensure_ascii=False, indent=1))
        return 0
    if cmd == "release":
        task_id, token = sys.argv[2], sys.argv[3]
        res = client.call("lease.release", {
            "task_id": task_id,
            "role": sys.argv[4],
            "token": token,
            "identity": build_identity(),
        })
        print(json.dumps(res, ensure_ascii=False, indent=1))
        return 0
    print(f"unknown command: {cmd}", file=sys.stderr)
    return 2


if __name__ == "__main__":
    sys.exit(main())
