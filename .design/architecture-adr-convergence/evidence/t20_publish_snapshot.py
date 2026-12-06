# -*- coding: utf-8 -*-
"""发布权威 snapshot 并打印 snapshot_id（task.report 需要 registry 已注册的值）。"""
import json
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.dirname(
    os.path.dirname(os.path.dirname(os.path.abspath(__file__)))))))

from callwarden.server.daemon_client import get_daemon_client  # noqa: E402

WORKSPACE_INSTANCE_ID = "4baea3ff12c2ea5c"
DB_PATH = os.path.expanduser("~/.callwarden/callwarden.db")


def call(client, method, params):
    if getattr(client, "is_http_client", False) and hasattr(client, "call_with_autostart"):
        return client.call_with_autostart(method, params)
    call_fn = getattr(client, "call", None) or getattr(client, "_rpc").call
    return call_fn(method, params)


def main() -> int:
    client = get_daemon_client()
    result = call(client, "mcp.daemon_client.publish_snapshot", {
        "workspace_instance_id": WORKSPACE_INSTANCE_ID,
        "db_path": os.path.abspath(DB_PATH),
        "build_context_hash": "",
        "snapshot_id": "",
    })
    print("publish_snapshot:", json.dumps(result, ensure_ascii=False, default=str)[:800])

    published = call(client, "snapshot.publish", {
        "workspace_instance_id": WORKSPACE_INSTANCE_ID,
        "build_context_hash": "",
        "db_path": (result or {}).get("db_path") if isinstance(result, dict) else os.path.abspath(DB_PATH),
        "snapshot_id": "",
    })
    print("snapshot.publish:", json.dumps(published, ensure_ascii=False, default=str)[:800])
    return 0


if __name__ == "__main__":
    sys.exit(main())
