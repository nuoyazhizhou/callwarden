#!/usr/bin/env python3
"""Bootstrap RPC helper for migrate-bootstrap-a1 (T-1795331166364-09564dc0 contract bootstrap).

Usage:
  python cw_bootstrap_rpc.py register <session_suffix>
  python cw_bootstrap_rpc.py lease <task_id> <session_suffix>
  python cw_bootstrap_rpc.py release <task_id> <token> <session_suffix>
"""
from __future__ import annotations

import json
import sys

sys.path.insert(0, "C:/git_work")

from callwarden.server.daemon_client import HttpDaemonRpcClient  # noqa: E402

AGENT_ID = "migrate-bootstrap-a1"
AGENT_INSTANCE_ID = "migrate-bootstrap-a1-inst"
MODEL_ID = "hunyuan-hy"
REGISTER_ROLE = "adjudicator"
LEASE_ROLE = "reviewer"


def build_identity(session_suffix: str) -> dict:
    return {
        "agent_id": AGENT_ID,
        "agent_instance_id": AGENT_INSTANCE_ID,
        "client_id": "workbuddy-adjudicator",
        "provider": "workbuddy",
        "model_id": MODEL_ID,
        "model_mode": "agent",
        "system_fingerprint": "workbuddy",
        "session_id": f"sess-migrate-bootstrap-a1-{session_suffix}",
        "role": REGISTER_ROLE,
        "runtime_hash": "workbuddy-migrate-bootstrap-a1",
    }


def main() -> int:
    cmd = sys.argv[1]
    client = HttpDaemonRpcClient()
    if cmd == "register":
        ident = build_identity(sys.argv[2])
        res = client.call("agent.register", {
            "agent_id": AGENT_ID,
            "agent_name": AGENT_ID,
            "capabilities": ["governance-bootstrap"],
            "identity": ident,
        })
        print(json.dumps(res, ensure_ascii=False, indent=1))
        return 0
    if cmd == "lease":
        task_id = sys.argv[2]
        ident = build_identity(sys.argv[3])
        res = client.call("lease.acquire", {
            "task_id": task_id,
            "role": LEASE_ROLE,
            "identity": ident,
            "ttl_seconds": 3600,
        })
        print(json.dumps(res, ensure_ascii=False, indent=1))
        return 0
    if cmd == "release":
        task_id, token = sys.argv[2], sys.argv[3]
        ident = build_identity(sys.argv[4])
        res = client.call("lease.release", {
            "task_id": task_id,
            "role": LEASE_ROLE,
            "token": token,
            "identity": ident,
        })
        print(json.dumps(res, ensure_ascii=False, indent=1))
        return 0
    print(f"unknown command: {cmd}", file=sys.stderr)
    return 2


if __name__ == "__main__":
    sys.exit(main())
