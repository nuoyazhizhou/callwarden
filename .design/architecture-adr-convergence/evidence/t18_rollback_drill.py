# -*- coding: utf-8 -*-
"""验收 #6 回滚演练：模拟 graph.db 丢失 → daemon fail-soft 回落旧表 → 服务可用。

步骤：
1. 停 daemon
2. graph.db 改名为 graph.db.drill-bak（模拟丢失/损坏）
3. 重启 daemon（空库自动建 schema，无 snapshot → K 层切面返 None → 回落旧表）
4. 验证：query.status rpc_status=ok（file_count 回落旧表口径）；cw search 有结果
5. 输出演练证据（恢复由 t18_rollback_restore.py 执行）

前置：已采集 t18_pre_rollback_baseline（K 层 1381 / snapshot_id=1）。
"""
import json
import os
import shutil
import subprocess
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.dirname(
    os.path.dirname(os.path.dirname(os.path.abspath(__file__)))))))

from callwarden.server.daemon_client import get_daemon_client  # noqa: E402
from callwarden.server.daemon_autostart import _start_daemon_windows  # noqa: E402

HOME = os.path.expanduser("~")
GRAPH = os.path.join(HOME, ".callwarden", "graph.db")
BAK = GRAPH + ".drill-bak"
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

    if os.path.exists(BAK):
        os.remove(BAK)
    shutil.move(GRAPH, BAK)
    print(f"graph.db moved to drill-bak: {not os.path.exists(GRAPH)}")

    ok = _start_daemon_windows()
    print(f"autostart: {ok}")
    if not ok:
        return 1
    time.sleep(3)
    pid = daemon_pid()
    print(f"daemon pid after restart: {pid}")

    # 验证 1：query.status（K 层无 snapshot → fail-soft 回落旧表）
    status = call_rpc("query.status", {"workspace_instance_id": "4baea3ff12c2ea5c"})
    print(f"query.status: rpc_status={status.get('status')} file_count={status.get('file_count')}")

    # 验证 2：cw search 旧库路径可用（服务可用性核心判据）
    search = subprocess.run(
        [sys.executable, os.path.join(ROOT, "cw.py"), "search", "handle_metrics_summary"],
        capture_output=True, text=True, cwd=ROOT, timeout=120)
    search_lines = [l for l in (search.stdout or "").splitlines() if l.strip()]
    print(f"cw search rc={search.returncode} lines={len(search_lines)}")
    for l in search_lines[:5]:
        print(f"  {l[:120]}")

    drill_ok = (
        status.get("status") == "ok"
        and search.returncode == 0
        and len(search_lines) > 0
    )
    print(json.dumps({
        "drill": "graph.db 丢失模拟",
        "rpc_status": status.get("status"),
        "file_count_fallback": status.get("file_count"),
        "search_rc": search.returncode,
        "search_lines": len(search_lines),
        "drill_ok": drill_ok,
    }, ensure_ascii=False, indent=1))
    return 0 if drill_ok else 1


if __name__ == "__main__":
    sys.exit(main())
