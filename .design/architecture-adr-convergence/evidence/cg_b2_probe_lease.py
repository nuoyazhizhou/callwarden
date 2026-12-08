#!/usr/bin/env python3
"""CG-B2 前置探测：任务事件（snapshot_id）+ executor 租约。"""
from __future__ import annotations

import json
import sys
import uuid

sys.path.insert(0, "C:/git_work")

from callwarden.server.daemon_client import HttpDaemonRpcClient  # noqa: E402

TASK_ID = "T-1796733220237-246c41cc"
AGENT_ID = "executor-adr-s3"
SESSION_ID = "executor-adr-s3-inst1"
MODEL_ID = "DeepSeek-V4.1-Flash"


def identity() -> dict:
    return {
        "agent_id": AGENT_ID,
        "agent_instance_id": SESSION_ID,
        "client_id": AGENT_ID,
        "provider": "trae",
        "model_id": MODEL_ID,
        "model_mode": "agent",
        "system_fingerprint": "trae",
        "session_id": SESSION_ID,
        "role": "executor",
        "runtime_hash": "trae-cgb2-executor",
    }


def lease_params() -> dict:
    return {
        "task_id": TASK_ID,
        "role": "executor",
        "agent_id": AGENT_ID,
        "session_id": SESSION_ID,
        "model_id": MODEL_ID,
        "agent_instance_id": SESSION_ID,
    }


def main() -> int:
    c = HttpDaemonRpcClient()

    # 1. 任务事件：找 snapshot.publish 的 snapshot_id
    try:
        ev = c.call("task.events", {"task_id": TASK_ID, "limit": 50})
        print("== task.events ==")
        print(json.dumps(ev, ensure_ascii=False, default=str)[:4000])
    except Exception as exc:
        print("task.events failed:", exc)

    # 2. executor 租约
    try:
        r = c.call("lease.acquire", {**lease_params(), "request_id": f"req-{uuid.uuid4().hex}",
                                     "identity": identity()})
    except Exception as exc:
        print("acquire fallback (active?):", exc)
        r = c.call("lease.status", {**lease_params()})
    lease = r.get("result") or r
    print("== executor lease ==")
    print(json.dumps(lease, ensure_ascii=False)[:500])
    return 0


if __name__ == "__main__":
    sys.exit(main())
