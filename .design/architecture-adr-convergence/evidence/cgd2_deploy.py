# CG-D2 部署与灰度切换：停 daemon → 备份 runtime → 替换 exe → 指定 CW_CODEGRAPH_SOURCE 启动
# 用法：python cgd2_deploy.py legacy|graph [--backup]
import os
import shutil
import subprocess
import sys
import time

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__)))))
RUNTIME = os.path.join(os.path.expanduser("~"), ".callwarden", "runtime")
CURRENT = os.path.join(RUNTIME, "current")
NEW_EXE = os.path.join(ROOT, "rust_ext", "target", "release", "cw-daemon.exe")


def daemon_pid() -> int:
    out = subprocess.run(
        ["powershell", "-NoProfile", "-Command",
         "(Get-Process cw-daemon -ErrorAction SilentlyContinue).Id"],
        capture_output=True, text=True).stdout.strip()
    return int(out) if out.isdigit() else 0


def ping() -> bool:
    proc = subprocess.run([sys.executable, os.path.join(ROOT, "cw.py"), "daemon", "ping"],
                          cwd=ROOT, capture_output=True, text=True)
    return proc.returncode == 0


def main() -> int:
    if len(sys.argv) < 2 or sys.argv[1] not in ("legacy", "graph"):
        print("usage: cgd2_deploy.py legacy|graph [--backup]")
        return 2
    source = sys.argv[1]
    do_backup = "--backup" in sys.argv[2:]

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

    if do_backup:
        ts = time.strftime("%Y%m%d_%H%M%S")
        backup = os.path.join(RUNTIME, f"previous-{ts}")
        shutil.copytree(CURRENT, backup)
        print(f"backup: {backup}")

    if not os.path.isfile(NEW_EXE):
        print(f"FATAL: missing {NEW_EXE}")
        return 1
    shutil.copy2(NEW_EXE, os.path.join(CURRENT, "cw-daemon.exe"))
    print("new exe deployed")

    if source == "graph":
        os.environ["CW_CODEGRAPH_SOURCE"] = "graph"
    else:
        os.environ.pop("CW_CODEGRAPH_SOURCE", None)
    # 演练隔离：显式钉住任务权威为 D 组卡所在旧库（否则 daemon.json 的
    # task_db_path=governance.db 会让 autostart 切走任务库，D 组卡不可见）
    os.environ["CW_DAEMON_TASK_DB"] = os.path.join(
        os.path.expanduser("~"), ".callwarden", "callwarden.db")
    print(f"CW_CODEGRAPH_SOURCE={os.environ.get('CW_CODEGRAPH_SOURCE', '<unset>')}")
    print(f"CW_DAEMON_TASK_DB={os.environ['CW_DAEMON_TASK_DB']}")

    sys.path.insert(0, ROOT)
    from server.daemon_autostart import _start_daemon_windows
    ok = _start_daemon_windows()
    print(f"autostart: {ok}")
    if not ok:
        return 1

    for _ in range(30):
        time.sleep(1)
        if ping():
            print(f"daemon ready pid={daemon_pid()} source={source}")
            return 0
    print("FATAL: daemon not ready in 30s")
    return 1


if __name__ == "__main__":
    sys.exit(main())
