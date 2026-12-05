#!/usr/bin/env python3
"""Register goodbuddy-reviewer-r2 identity and acquire reviewer lease."""
from __future__ import annotations

import json
import sys

sys.path.insert(0, "C:/git_work")

from callwarden.server.daemon_client import HttpDaemonRpcClient  # noqa: E402

AGENT_ID = "goodbuddy-reviewer-r2"
AGENT_INSTANCE_ID = "goodbuddy-reviewer-r2-inst"
MODEL_ID = "hunyuan-hy"
ROLE = "reviewer"
SESSION_SUFFIX = sys.argv[1] if len(sys.argv) > 1 else "ts"


def build_identity(session_suffix: str) -> dict:
    return {
        "agent_id": AGENT_ID,
        "agent_instance_id": AGENT_INSTANCE_ID,
        "client_id": "workbuddy-reviewer",
        "provider": "workbuddy",
        "model_id": MODEL_ID,
        "model_mode": "agent",
        "system_fingerprint": "workbuddy",
        "session_id": f"sess-goodbuddy-r2-{session_suffix}",
        "role": ROLE,
        "runtime_hash": "workbuddy-goodbuddy-reviewer-r2",
    }


def main() -> int:
    client = HttpDaemonRpcClient()
    ident = build_identity(SESSION_SUFFIX)
    res = client.call("agent.register", {
        "agent_id": AGENT_ID,
        "agent_name": AGENT_ID,
        "capabilities": ["code-review"],
        "identity": ident,
    })
    print("=== agent.register ===")
    print(json.dumps(res, ensure_ascii=False, indent=1))
    res2 = client.call("lease.acquire", {
        "task_id": "T-1795466681663-26a126dc",
        "role": ROLE,
        "identity": ident,
        "ttl_seconds": 3600,
    })
    print("=== lease.acquire ===")
    print(json.dumps(res2, ensure_ascii=False, indent=1))
    return 0


if __name__ == "__main__":
    sys.exit(main())
