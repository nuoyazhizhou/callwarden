# -*- coding: utf-8 -*-
"""移库回滚：旧库从 backups/ 移回原位，恢复 daemon 服务。

回滚依据（实测证据，见 t18_move_legacy_recover_output.txt）：
1. query.status 可经 snapshot.publish（db_path=旧库副本）恢复，但 cw search 失败
   （build_and_publish 失败: no such table: file_instances）、cw task show 失败
   （no such table: workspaces）——daemon 冷加载与任务系统仍依赖旧库。
2. 规划前置不满足：移库属 CG-D3（停写旧库 → 观察期 ≥7 天零回退 → 移库），
   观察期尚未开始；「移库后 cw 全命令可用」是 CG-D3 验收条件，当前不满足。

回滚步骤：停 daemon → 删除自动创建的空库（<1MB 守卫）→ 旧库移回原位 →
重启 → 验证 query.status / cw search / cw task show。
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
CW_DIR = os.path.join(HOME, ".callwarden")
BACKUP_DB = os.path.join(CW_DIR, "backups", "callwarden.pre-cutover-20261206_085954")
ROOT = r"c:\git_work\callwarden"
WS_INSTANCE = "4baea3ff12c2ea5c"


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

    # 1. 删除自动创建的空库（<1MB 守卫：原库 1.7GB，空库 ~77KB）
    for suffix in ("", "-wal", "-shm"):
        p = os.path.join(CW_DIR, f"callwarden.db{suffix}")
        if os.path.exists(p):
            size = os.path.getsize(p)
            if size >= 1024 * 1024:
                print(f"FATAL: {p} too large ({size}), not an auto-created empty db")
                return 1
            os.remove(p)
            print(f"removed auto-created: callwarden.db{suffix} ({size} bytes)")

    # 2. 旧库移回原位（move，不复制不删除）
    moved = []
    for suffix in ("", "-wal", "-shm"):
        src = f"{BACKUP_DB}{suffix}"
        dst = os.path.join(CW_DIR, f"callwarden.db{suffix}")
        if os.path.exists(src):
            os.rename(src, dst)
            moved.append(suffix)
            print(f"restored: callwarden.db{suffix}")
    if "" not in moved:
        print("FATAL: backup db missing")
        return 1

    # 3. 重启 daemon
    ok = _start_daemon_windows()
    print(f"autostart: {ok}")
    if not ok:
        return 1
    time.sleep(3)
    print(f"daemon pid after restart: {daemon_pid()}")

    # 4. 验证
    status = call_rpc("query.status", {"workspace_instance_id": WS_INSTANCE})
    print(f"query.status: rpc_status={status.get('status')} file_count={status.get('file_count')}")

    search = subprocess.run(
        [sys.executable, os.path.join(ROOT, "cw.py"), "search", "handle_metrics_summary"],
        capture_output=True, text=True, cwd=ROOT, timeout=120)
    search_lines = [l for l in (search.stdout or "").splitlines() if l.strip()]
    print(f"cw search rc={search.returncode} lines={len(search_lines)}")

    task_show = subprocess.run(
        [sys.executable, os.path.join(ROOT, "cw.py"), "task", "show",
         "T-1796110611001-a2144a64"],
        capture_output=True, text=True, cwd=ROOT, timeout=120)
    print(f"cw task show rc={task_show.returncode}")

    rollback_ok = (
        status.get("status") == "ok"
        and search.returncode == 0
        and len(search_lines) > 0
        and task_show.returncode == 0
    )
    print(json.dumps({
        "rollback": "callwarden.db 从 backups/ 移回原位（移库前置不满足：CG-D3 观察期未开始）",
        "restored": [f"callwarden.db{s}" for s in moved],
        "k_file_count": status.get("file_count"),
        "rpc_status": status.get("status"),
        "search_rc": search.returncode,
        "search_lines": len(search_lines),
        "task_show_rc": task_show.returncode,
        "rollback_ok": rollback_ok,
    }, ensure_ascii=False, indent=1))
    return 0 if rollback_ok else 1


if __name__ == "__main__":
    sys.exit(main())
