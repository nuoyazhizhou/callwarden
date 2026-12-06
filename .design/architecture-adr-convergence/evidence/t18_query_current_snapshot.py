# -*- coding: utf-8 -*-
"""查当前 daemon 的 workspace snapshot 状态（report 的 review_input_snapshot 用）。"""
import json
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.dirname(
    os.path.dirname(os.path.dirname(os.path.abspath(__file__)))))))

from callwarden.server.daemon_client import get_daemon_client  # noqa: E402

WS = "4baea3ff12c2ea5c"


def call_rpc(method, params):
    client = get_daemon_client()
    if getattr(client, "is_http_client", False) and hasattr(client, "call_with_autostart"):
        return client.call_with_autostart(method, params)
    call = getattr(client, "call", None) or getattr(client, "_rpc").call
    return call(method, params)


status = call_rpc("query.status", {"workspace_instance_id": WS})
print(json.dumps(status, ensure_ascii=False, indent=1, default=str))
