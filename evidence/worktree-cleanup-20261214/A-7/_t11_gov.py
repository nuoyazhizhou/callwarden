#!/usr/bin/env python3
"""T11 executor governance RPC helper (register/roleview/acquire/release)."""
from __future__ import annotations

import json
import sys

sys.path.insert(0, "C:/git_work")

from callwarden.server.daemon_client import HttpDaemonRpcClient  # noqa: E402

TASK_ID = "T-1795837031464-eef45a20"
AGENT_ID = "t11-exec-3c052497"
AGENT_INSTANCE_ID = "inst-t11-exec-3c052497"
SESSION_ID = "sess-t11-exec-3c052497"


def build_identity() -> dict:
    return {
        "agent_id": AGENT_ID,
        "agent_instance_id": AGENT_INSTANCE_ID,
        "client_id": "workbuddy-executor",
        "provider": "workbuddy",
        "model_id": "workbuddy-agent",
        "model_mode": "agent",
        "system_fingerprint": "workbuddy",
        "session_id": SESSION_ID,
        "role": "executor",
        "runtime_hash": "workbuddy-executor-t11",
    }


def main() -> int:
    cmd = sys.argv[1]
    client = HttpDaemonRpcClient()
    ident = build_identity()
    if cmd == "register":
        res = client.call("agent.register", {
            "agent_id": AGENT_ID,
            "agent_name": AGENT_ID,
            "capabilities": ["rust", "python", "test"],
            "identity": ident,
        })
    elif cmd == "roleview":
        res = client.call("get_role_view", {
            "task_id": TASK_ID,
            "role": "executor",
            "identity": ident,
        })
    elif cmd == "acquire":
        res = client.call("lease.acquire", {
            "task_id": TASK_ID,
            "role": "executor",
            "identity": ident,
            "ttl_seconds": 3600,
        })
    elif cmd == "release":
        token = sys.argv[2]
        res = client.call("lease.release", {
            "task_id": TASK_ID,
            "role": "executor",
            "token": token,
            "identity": ident,
        })
    elif cmd == "taskget":
        res = client.call("task.status", {
            "task_id": TASK_ID,
            "identity": ident,
        })
    else:
        print(f"unknown command: {cmd}", file=sys.stderr)
        return 2
    print(json.dumps(res, ensure_ascii=False, indent=1))
    return 0


if __name__ == "__main__":
    sys.exit(main())
