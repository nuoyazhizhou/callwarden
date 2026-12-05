#!/usr/bin/env python3
"""Adjudicator RPC helper for deepseek-adjudicator-a1 (T-1795466680543-e3d7b7e4).

Usage:
  python cw_adjudicator_rpc.py register
  python cw_adjudicator_rpc.py lease <task_id>
  python cw_adjudicator_rpc.py release <task_id> <token>
"""
from __future__ import annotations

import json
import sys
import time

sys.path.insert(0, "C:/git_work")

from callwarden.server.daemon_client import HttpDaemonRpcClient  # noqa: E402

AGENT_ID = "deepseek-adjudicator-a1"
AGENT_INSTANCE_ID = "deepseek-adjudicator-a1-inst"
MODEL_ID = "hunyuan-hy"
ROLE = "adjudicator"
SESSION_SUFFIX = "1796140288"


def build_identity(session_suffix: str = SESSION_SUFFIX) -> dict:
    return {
        "agent_id": AGENT_ID,
        "agent_instance_id": AGENT_INSTANCE_ID,
        "client_id": "workbuddy-adjudicator",
        "provider": "workbuddy",
        "model_id": MODEL_ID,
        "model_mode": "agent",
        "system_fingerprint": "workbuddy",
        "session_id": f"sess-deepseek-adjudicator-a1-{session_suffix}",
        "role": ROLE,
        "runtime_hash": "workbuddy-adjudicator",
    }


def main() -> int:
    cmd = sys.argv[1]
    client = HttpDaemonRpcClient()
    if cmd == "register":
        ident = build_identity(SESSION_SUFFIX)
        res = client.call("agent.register", {
            "agent_id": AGENT_ID,
            "agent_name": AGENT_ID,
            "capabilities": ["governance-adjudication"],
            "identity": ident,
        })
        print(json.dumps(res, ensure_ascii=False, indent=1))
        return 0
    if cmd == "lease":
        task_id = sys.argv[2]
        ident = build_identity(SESSION_SUFFIX)
        res = client.call("lease.acquire", {
            "task_id": task_id,
            "role": "reviewer",
            "identity": ident,
            "ttl_seconds": 3600,
        })
        print(json.dumps(res, ensure_ascii=False, indent=1))
        return 0
    if cmd == "release":
        task_id, token = sys.argv[2], sys.argv[3]
        ident = build_identity(SESSION_SUFFIX)
        res = client.call("lease.release", {
            "task_id": task_id,
            "role": "reviewer",
            "token": token,
            "identity": ident,
        })
        print(json.dumps(res, ensure_ascii=False, indent=1))
        return 0
    print(f"unknown command: {cmd}", file=sys.stderr)
    return 2


if __name__ == "__main__":
    sys.exit(main())
