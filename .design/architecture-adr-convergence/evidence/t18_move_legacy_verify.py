# -*- coding: utf-8 -*-
"""移库后验证：重发布 snapshot → query.status → search/file → task show。

callwarden.db 已移入 backups/ 后 daemon 47904 报 snapshot_not_ready（冷加载路径
resolve_codegraph_db_path 指向已移走的旧库）。graph_model.snapshot.build 幂等且
成功后会发布 snapshot 到 daemon 内存缓存（t18_graph_rebuild_step2.py 实证），
故重调 build 恢复服务，再验证 K 层与任务系统可用性。
"""
import json
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.dirname(
    os.path.dirname(os.path.dirname(os.path.abspath(__file__)))))))

from callwarden.server.daemon_client import get_daemon_client  # noqa: E402

ROOT = r"c:\git_work\callwarden"
WS_INSTANCE = "4baea3ff12c2ea5c"


def call_rpc(method, params):
    client = get_daemon_client()
    if getattr(client, "is_http_client", False) and hasattr(client, "call_with_autostart"):
        return client.call_with_autostart(method, params)
    call = getattr(client, "call", None) or getattr(client, "_rpc").call
    return call(method, params)


def main() -> int:
    # 1. 重发布 snapshot（幂等，成功后进入 daemon 内存缓存）
    built = call_rpc("graph_model.snapshot.build", {
        "repo_root": ROOT,
        "repo_id": 1,
        "commit": "HEAD",
    })
    print(json.dumps(built, ensure_ascii=False, indent=1))
    if not isinstance(built, dict) or "snapshot_id" not in built:
        print("FATAL: snapshot build failed")
        return 1

    # 2. K 层查询状态
    status = call_rpc("query.status", {"workspace_instance_id": WS_INSTANCE})
    print(f"query.status: rpc_status={status.get('status')} file_count={status.get('file_count')}")
    rpc_ok = status.get("status") == "ok"

    # 3. K 层读路径（search/file 经 daemon query RPC）
    search = call_rpc("query.search", {"query": "handle_metrics_summary", "limit": 3})
    search_hits = search.get("results") if isinstance(search, dict) else None
    print(f"query.search hits={len(search_hits) if isinstance(search_hits, list) else 'N/A'}")

    # 4. 任务系统（governance.db 独立于旧库，应正常）
    task_show = call_rpc("task.show", {"task_id": "T-1796110611001-a2144a64"})
    task_ok = isinstance(task_show, dict) and task_show.get("task", {}).get("id") == "T-1796110611001-a2144a64"
    print(f"task.show ok={task_ok}")

    verify_ok = rpc_ok and isinstance(search_hits, list) and task_ok
    print(json.dumps({
        "verify": "callwarden.db 移入 backups/ 后服务可用性",
        "snapshot_id": built.get("snapshot_id"),
        "k_file_count": status.get("file_count"),
        "rpc_status": status.get("status"),
        "search_hits": len(search_hits) if isinstance(search_hits, list) else None,
        "task_show_ok": task_ok,
        "verify_ok": verify_ok,
    }, ensure_ascii=False, indent=1))
    return 0 if verify_ok else 1


if __name__ == "__main__":
    sys.exit(main())
