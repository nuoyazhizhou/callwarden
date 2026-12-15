#!/usr/bin/env python3
"""T8 executor governance RPC helper (register/roleview/acquire/release/taskget)."""
from __future__ import annotations

import json
import sys

sys.path.insert(0, "C:/git_work")

from callwarden.server.daemon_client import HttpDaemonRpcClient  # noqa: E402

TASK_ID = "T-1795837037942-710955b4"
AGENT_ID = "t8-exec-7e41a2c9"
AGENT_INSTANCE_ID = "inst-t8-exec-7e41a2c9"
SESSION_ID = "sess-t8-exec-7e41a2c9"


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
        "runtime_hash": "workbuddy-executor-t8",
    }


def main() -> int:
    cmd = sys.argv[1]
    client = HttpDaemonRpcClient()
    ident = build_identity()
    call = (
        client.call_with_autostart
        if hasattr(client, "call_with_autostart")
        else client.call
    )
    if cmd == "register":
        res = call("agent.register", {
            "agent_id": AGENT_ID,
            "agent_name": AGENT_ID,
            "capabilities": ["rust", "python", "test"],
            "identity": ident,
        })
    elif cmd == "roleview":
        res = call("get_role_view", {
            "task_id": TASK_ID,
            "role": "executor",
            "identity": ident,
        })
    elif cmd == "acquire":
        res = call("lease.acquire", {
            "task_id": TASK_ID,
            "role": "executor",
            "identity": ident,
            "ttl_seconds": 3600,
        })
    elif cmd == "release":
        token = sys.argv[2]
        res = call("lease.release", {
            "task_id": TASK_ID,
            "role": "executor",
            "token": token,
            "identity": ident,
        })
    elif cmd == "taskget":
        res = call("task.status", {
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
