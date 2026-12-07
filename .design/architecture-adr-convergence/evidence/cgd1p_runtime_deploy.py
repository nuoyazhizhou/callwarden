#!/usr/bin/env python3
"""CG-D1P-RUNTIME implement：任务库权威统一 + 部署含 C1/C2/D2 的 runtime。

顺序（与证据 cgd1p-runtime-deploy.md 对应）：
1. 备份 daemon.json；
2. 把 task_db_path 改为 callwarden.db（其余键保持不变）；
3. 停 daemon（taskkill /F）；
4. 备份 runtime/current -> runtime/previous-<ts>；
5. 用 rust_ext/target/release/cw-daemon.exe 替换 runtime/current/cw-daemon.exe；
6. 在**干净 env**（清除 CW_DAEMON_TASK_DB / CW_CODEGRAPH_SOURCE）下按配置重启；
7. 等待 daemon ping 就绪。
"""
from __future__ import annotations

import hashlib
import json
import os
import shutil
import subprocess
import sys
import time

ROOT = "C:/git_work/callwarden"
HOME = os.path.expanduser("~")
CALLWARDEN = os.path.join(HOME, ".callwarden")
DAEMON_JSON = os.path.join(CALLWARDEN, "daemon", "daemon.json")
RUNTIME = os.path.join(CALLWARDEN, "runtime")
CURRENT = os.path.join(RUNTIME, "current")
NEW_EXE = os.path.join(ROOT, "rust_ext", "target", "release", "cw-daemon.exe")
TARGET_TASK_DB = os.path.join(CALLWARDEN, "callwarden.db")


def sha256(path: str) -> str:
    h = hashlib.sha256()
    with open(path, "rb") as fh:
        for chunk in iter(lambda: fh.read(8 * 1024 * 1024), b""):
            h.update(chunk)
    return h.hexdigest()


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
    print("=== before ===")
    pid = daemon_pid()
    print(f"daemon pid: {pid}")
    print(f"old exe sha256: {sha256(os.path.join(CURRENT, 'cw-daemon.exe'))}")
    print(f"daemon.json sha256: {sha256(DAEMON_JSON)}")
    print(f"NEW_EXE sha256: {sha256(NEW_EXE)} size={os.path.getsize(NEW_EXE)}")

    # 1. 备份 daemon.json
    ts = time.strftime("%Y%m%d_%H%M%S")
    backup_json = f"{DAEMON_JSON}.bak-cgd1p-{ts}"
    shutil.copy2(DAEMON_JSON, backup_json)
    print(f"config backup: {backup_json} sha256={sha256(backup_json)}")

    # 2. 改 task_db_path
    with open(DAEMON_JSON, "r", encoding="utf-8") as fh:
        cfg = json.load(fh)
    before = cfg.get("task_db_path")
    cfg["task_db_path"] = TARGET_TASK_DB
    with open(DAEMON_JSON, "w", encoding="utf-8") as fh:
        json.dump(cfg, fh, ensure_ascii=False, indent=2)
        fh.write("\n")
    print(f"task_db_path: {before} -> {cfg['task_db_path']}")
    print(f"daemon.json sha256 after: {sha256(DAEMON_JSON)}")

    # 3. 停 daemon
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

    # 4. 备份 runtime
    backup_runtime = os.path.join(RUNTIME, f"previous-{ts}")
    shutil.copytree(CURRENT, backup_runtime)
    print(f"runtime backup: {backup_runtime} exe_sha256={sha256(os.path.join(backup_runtime, 'cw-daemon.exe'))}")

    # 5. 替换 exe
    shutil.copy2(NEW_EXE, os.path.join(CURRENT, "cw-daemon.exe"))
    print(f"deployed exe sha256: {sha256(os.path.join(CURRENT, 'cw-daemon.exe'))}")

    # 6. 干净 env 下按配置重启
    os.environ.pop("CW_DAEMON_TASK_DB", None)
    os.environ.pop("CW_CODEGRAPH_SOURCE", None)
    print(f"env CW_DAEMON_TASK_DB={os.environ.get('CW_DAEMON_TASK_DB', '<unset>')}")
    print(f"env CW_CODEGRAPH_SOURCE={os.environ.get('CW_CODEGRAPH_SOURCE', '<unset>')}")
    sys.path.insert(0, ROOT)
    from server.daemon_autostart import _start_daemon_windows
    ok = _start_daemon_windows()
    print(f"autostart: {ok}")
    if not ok:
        return 1

    for _ in range(40):
        time.sleep(1)
        if ping():
            print(f"daemon ready pid={daemon_pid()}")
            return 0
    print("FATAL: daemon not ready in 40s")
    return 1


if __name__ == "__main__":
    sys.exit(main())
