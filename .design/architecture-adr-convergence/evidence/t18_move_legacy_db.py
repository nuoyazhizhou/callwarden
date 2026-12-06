# -*- coding: utf-8 -*-
"""验收 #6 最后一项：用户已确认，把 callwarden.db 移入 backups/（只移动、不删除）。

步骤：停 daemon → 移动 callwarden.db（含 -wal/-shm）→ 重启 → 验证 K 层服务可用。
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
CW_DIR = os.path.join(HOME, ".callwarden")
BACKUPS = os.path.join(CW_DIR, "backups")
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
    os.makedirs(BACKUPS, exist_ok=True)
    ts = time.strftime("%Y%m%d_%H%M%S")

    pid = daemon_pid()
    print(f"daemon pid: {pid}")
    if pid:
        subprocess.run(["taskkill", "/F", "/PID", str(pid)], capture_output=True)
        time.sleep(2)
        if daemon_pid():
            print("FATAL: daemon still running")
            return 1

    moved = []
    for suffix in ("", "-wal", "-shm"):
        src = os.path.join(CW_DIR, f"callwarden.db{suffix}")
        if os.path.exists(src):
            dst = os.path.join(BACKUPS, f"callwarden{suffix}.pre-cutover-{ts}")
            shutil.move(src, dst)
            moved.append((src, dst))
            print(f"moved: {os.path.basename(src)} -> {os.path.basename(dst)}")
    if not moved:
        print("FATAL: callwarden.db not found")
        return 1

    ok = _start_daemon_windows()
    print(f"autostart: {ok}")
    if not ok:
        return 1
    time.sleep(3)
    print(f"daemon pid after restart: {daemon_pid()}")

    # 验证 1：K 层查询正常
    status = call_rpc("query.status", {"workspace_instance_id": "4baea3ff12c2ea5c"})
    print(f"query.status: rpc_status={status.get('status')} file_count={status.get('file_count')}")

    # 验证 2：search / file 可用
    search = subprocess.run(
        [sys.executable, os.path.join(ROOT, "cw.py"), "search", "handle_metrics_summary"],
        capture_output=True, text=True, cwd=ROOT, timeout=120)
    search_lines = [l for l in (search.stdout or "").splitlines() if l.strip()]
    print(f"cw search rc={search.returncode} lines={len(search_lines)}")

    # 验证 3：任务系统可用（governance.db 独立于旧库）
    task_show = subprocess.run(
        [sys.executable, os.path.join(ROOT, "cw.py"), "task", "show",
         "T-1796110611001-a2144a64"],
        capture_output=True, text=True, cwd=ROOT, timeout=120)
    print(f"cw task show rc={task_show.returncode}")

    move_ok = (
        status.get("status") == "ok"
        and isinstance(status.get("file_count"), int)
        and status["file_count"] >= 1000
        and search.returncode == 0
        and len(search_lines) > 0
        and task_show.returncode == 0
    )
    print(json.dumps({
        "move": "callwarden.db -> backups/（用户已确认）",
        "moved_count": len(moved),
        "k_file_count": status.get("file_count"),
        "rpc_status": status.get("status"),
        "search_rc": search.returncode,
        "task_show_rc": task_show.returncode,
        "move_ok": move_ok,
    }, ensure_ascii=False, indent=1))
    return 0 if move_ok else 1


if __name__ == "__main__":
    sys.exit(main())
