# CG-D2 验证后回滚 runtime：恢复 2026-12-08_002247 备份 daemon，
# 并以 CW_DAEMON_TASK_DB=callwarden.db 启动，恢复部署前任务权威（D 组卡所在库）。
import os
import shutil
import subprocess
import sys
import time

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__)))))
RUNTIME = os.path.join(os.path.expanduser("~"), ".callwarden", "runtime")
CURRENT = os.path.join(RUNTIME, "current")
BACKUP = os.path.join(RUNTIME, "previous-20261208_002247")
TASK_DB = os.path.join(os.path.expanduser("~"), ".callwarden", "callwarden.db")


def daemon_pid() -> int:
    out = subprocess.run(
        ["powershell", "-NoProfile", "-Command",
         "(Get-Process cw-daemon -ErrorAction SilentlyContinue).Id"],
        capture_output=True, text=True).stdout.strip()
    return int(out) if out.isdigit() else 0


def main() -> int:
    pid = daemon_pid()
    print(f"daemon pid before: {pid}")
    if pid:
        subprocess.run(["taskkill", "/F", "/PID", str(pid)], capture_output=True)
        for _ in range(20):
            time.sleep(0.5)
            if not daemon_pid():
                break
    if daemon_pid():
        print("FATAL: daemon still running")
        return 1
    print("daemon stopped")

    shutil.copy2(os.path.join(BACKUP, "cw-daemon.exe"), os.path.join(CURRENT, "cw-daemon.exe"))
    print("rolled back cw-daemon.exe from previous-20261208_002247")

    os.environ["CW_DAEMON_TASK_DB"] = TASK_DB
    os.environ.pop("CW_CODEGRAPH_SOURCE", None)
    print(f"CW_DAEMON_TASK_DB={TASK_DB}")

    sys.path.insert(0, ROOT)
    from server.daemon_autostart import _start_daemon_windows
    ok = _start_daemon_windows()
    print(f"autostart: {ok}")
    if not ok:
        return 1

    for _ in range(30):
        time.sleep(1)
        proc = subprocess.run(
            [sys.executable, os.path.join(ROOT, "cw.py"), "task", "next-action",
             "T-1796655786359-29a34824", "--json"],
            cwd=ROOT, capture_output=True, text=True)
        if proc.returncode == 0:
            print(f"governance restored pid={daemon_pid()}")
            print(proc.stdout[:400])
            return 0
    print(f"FATAL: task authority not restored; last={proc.stdout[:300]} {proc.stderr[:300]}")
    return 1


if __name__ == "__main__":
    sys.exit(main())
