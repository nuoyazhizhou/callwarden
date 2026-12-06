# -*- coding: utf-8 -*-
"""graph.db 重建第 2 步：snapshot.build + K 层验证（daemon 35160 已就绪）。"""
import json
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.dirname(
    os.path.dirname(os.path.dirname(os.path.abspath(__file__)))))))

from callwarden.server.daemon_client import get_daemon_client  # noqa: E402

ROOT = r"c:\git_work\callwarden"


def call_rpc(method, params):
    client = get_daemon_client()
    if getattr(client, "is_http_client", False) and hasattr(client, "call_with_autostart"):
        return client.call_with_autostart(method, params)
    call = getattr(client, "call", None) or getattr(client, "_rpc").call
    return call(method, params)


def main() -> int:
    built = call_rpc("graph_model.snapshot.build", {
        "repo_root": ROOT,
        "repo_id": 1,
        "commit": "HEAD",
    })
    print(json.dumps(built, ensure_ascii=False, indent=1))
    if not isinstance(built, dict) or "snapshot_id" not in built:
        print("FATAL: snapshot build failed")
        return 1

    status = call_rpc("query.status", {"workspace_instance_id": "4baea3ff12c2ea5c"})
    print(f"query.status: rpc_status={status.get('status')} file_count={status.get('file_count')}")

    # K 层视图 = snapshot entry + overlay 增量（未跟踪/修改文件），故 >= entry_count 即恢复
    rebuild_ok = (
        status.get("status") == "ok"
        and isinstance(status.get("file_count"), int)
        and status["file_count"] >= built.get("entry_count", 0) > 0
    )
    print(json.dumps({
        "rebuild": "graph.db 删除重建",
        "snapshot_id": built.get("snapshot_id"),
        "entry_count": built.get("entry_count"),
        "k_file_count": status.get("file_count"),
        "rpc_status": status.get("status"),
        "rebuild_ok": rebuild_ok,
    }, ensure_ascii=False, indent=1))
    return 0 if rebuild_ok else 1


if __name__ == "__main__":
    sys.exit(main())
