# -*- coding: utf-8 -*-
"""任务 19（T-1796110677931-37641a54）executor 租约领取。"""
import json
import os
import sys
import uuid

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.dirname(
    os.path.dirname(os.path.dirname(os.path.abspath(__file__)))))))

from callwarden.server.daemon_client import get_daemon_client  # noqa: E402

TASK_ID = "T-1796110677931-37641a54"

IDENTITY = {
    "agent_id": "trae-executor",
    "agent_instance_id": "inst-1793414579172-exec",
    "session_id": "sess-1793414579172",
    "model_id": "DeepSeek-V4.1-Flash",
    "role": "executor",
}


def call(client, method, params):
    if getattr(client, "is_http_client", False) and hasattr(client, "call_with_autostart"):
        return client.call_with_autostart(method, params)
    call_fn = getattr(client, "call", None) or getattr(client, "_rpc").call
    return call_fn(method, params)


def main() -> int:
    client = get_daemon_client()
    acquire = call(client, "lease.acquire", {
        "task_id": TASK_ID,
        "role": "executor",
        "ttl_seconds": 7200,
        "identity": IDENTITY,
        "request_id": f"req-acq-{uuid.uuid4().hex}",
    })
    print("lease.acquire:", json.dumps(acquire, ensure_ascii=False, default=str)[:800])
    token = (acquire.get("lease_token") or acquire.get("token")
             or acquire.get("lease", {}).get("lease_token"))
    fencing = (acquire.get("fencing_counter") or acquire.get("fencing")
               or acquire.get("lease", {}).get("fencing_counter"))
    if not token:
        print("FATAL: no lease token")
        return 1
    print("TOKEN=" + str(token))
    print("FENCING=" + str(fencing))
    return 0


if __name__ == "__main__":
    sys.exit(main())
