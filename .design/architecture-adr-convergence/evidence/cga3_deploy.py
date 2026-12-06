# CG-A3 部署：停旧 daemon → 备份 runtime → 替换 exe → 重启
# （metrics_handlers.rs file_count K 层切面；复用 CG-A1 部署流程）
import os
import shutil
import subprocess
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))))

RUNTIME = os.path.join(os.path.expanduser("~"), ".callwarden", "runtime")
CURRENT = os.path.join(RUNTIME, "current")
NEW_EXE = os.path.join(
    os.path.dirname(os.path.dirname(os.path.dirname(
        os.path.dirname(os.path.abspath(__file__))))),
    "rust_ext", "target", "release", "cw-daemon.exe")


def daemon_pid() -> int:
    out = subprocess.run(
        ["powershell", "-NoProfile", "-Command",
         "(Get-Process cw-daemon -ErrorAction SilentlyContinue).Id"],
        capture_output=True, text=True).stdout.strip()
    return int(out) if out.isdigit() else 0


def main() -> int:
    pid = daemon_pid()
    print(f"daemon pid: {pid}")
    if pid:
        subprocess.run(["taskkill", "/F", "/PID", str(pid)], capture_output=True)
        time.sleep(2)
        pid = daemon_pid()
        print(f"after kill pid: {pid}")
        if pid:
            print("FATAL: daemon still running")
            return 1

    ts = time.strftime("%Y%m%d_%H%M%S")
    backup = os.path.join(RUNTIME, f"previous-{ts}")
    shutil.copytree(CURRENT, backup)
    print(f"backup: {backup}")

    shutil.copy2(NEW_EXE, os.path.join(CURRENT, "cw-daemon.exe"))
    print("new exe deployed")

    from server.daemon_autostart import _start_daemon_windows
    ok = _start_daemon_windows()
    print(f"autostart: {ok}")
    if not ok:
        return 1

    time.sleep(3)
    pid = daemon_pid()
    print(f"new daemon pid: {pid}")
    return 0 if pid else 1


if __name__ == "__main__":
    sys.exit(main())
