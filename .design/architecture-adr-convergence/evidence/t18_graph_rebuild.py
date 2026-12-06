# -*- coding: utf-8 -*-
"""验收 #6 删除并重建 graph.db：删除空库 → 重启（自动建 schema）→ snapshot.build 重建 → 验证 K 层恢复。

前置：t18_rollback_drill 已完成（graph.db 为演练时新建的空库；原库在 graph.db.drill-bak）。
"""
import json
import os
import subprocess
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.dirname(
    os.path.dirname(os.path.dirname(os.path.abspath(__file__)))))))

from callwarden.server.daemon_client import get_daemon_client  # noqa: E402
from callwarden.server.daemon_autostart import _start_daemon_windows  # noqa: E402

HOME = os.path.expanduser("~")
GRAPH = os.path.join(HOME, ".callwarden", "graph.db")
ROOT = r"c:\git_work\callwarden"


def daemon_pid() -> int:
    out = subprocess.run(
        ["powershell", "-NoProfile", "-Command",
         "(Get-Process cw-daemon -ErrorAction SilentlyContinue).Id"],
        capture_output=True, text=True).stdout.strip()
    return int(out) if out.isdigit() else 0


def call_rpc(method, params):
    client = get_daemon_client()
    if getattr(client, "is_http_client", False) and hasattr(client, "call_with_autostart"):
        return client.call_with_autostart(method, params)
    call = getattr(client, "call", None) or getattr(client, "_rpc").call
    return call(method, params)


def main() -> int:
    pid = daemon_pid()
    print(f"daemon pid: {pid}")
    if pid:
        subprocess.run(["taskkill", "/F", "/PID", str(pid)], capture_output=True)
        time.sleep(2)
        if daemon_pid():
            print("FATAL: daemon still running")
            return 1

    # 删除演练产生的空 graph.db（可删除重建：design §8.1 阶段 3 回滚方式）
    if os.path.exists(GRAPH):
        os.remove(GRAPH)
        print(f"empty graph.db removed: {not os.path.exists(GRAPH)}")

    ok = _start_daemon_windows()
    print(f"autostart: {ok}")
    if not ok:
        return 1
    time.sleep(3)
    print(f"daemon pid after restart: {daemon_pid()}")

    # 重建 snapshot（repo 1 = callwarden）
    built = call_rpc("graph_model.snapshot.build", {
        "repo_root": ROOT,
        "repo_id": 1,
        "commit": "HEAD",
    })
    print(json.dumps(built, ensure_ascii=False, indent=1))
    if not isinstance(built, dict) or "snapshot_id" not in built:
        print("FATAL: snapshot build failed")
        return 1

    # 验证 K 层恢复
    status = call_rpc("query.status", {"workspace_instance_id": "4baea3ff12c2ea5c"})
    print(f"query.status: rpc_status={status.get('status')} file_count={status.get('file_count')}")

    rebuild_ok = (
        status.get("status") == "ok"
        and status.get("file_count") == 1381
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
