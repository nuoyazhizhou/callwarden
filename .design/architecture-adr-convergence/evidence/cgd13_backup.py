#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""G-D1-3 backup：记录 graph.db 指纹 → 停 daemon → 备份 → 校验哈希 → 重启 daemon。

只写 ~/.callwarden/backups/ 下的备份文件；不修改 graph.db 本身。
"""
from __future__ import annotations

import hashlib
import json
import os
import shutil
import subprocess
import sys
import time

ROOT = r"c:\git_work\callwarden"
HOME = os.path.expanduser("~")
CW = os.path.join(HOME, ".callwarden")
GRAPH = os.path.join(CW, "graph.db")
BACKUPS = os.path.join(CW, "backups")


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


def stop_daemon() -> bool:
    pid = daemon_pid()
    if not pid:
        return True
    subprocess.run(["taskkill", "/F", "/PID", str(pid)], capture_output=True)
    for _ in range(20):
        time.sleep(0.5)
        if not daemon_pid():
            return True
    return daemon_pid() == 0


def start_daemon() -> bool:
    os.environ.pop("CW_DAEMON_TASK_DB", None)
    os.environ.pop("CW_CODEGRAPH_SOURCE", None)
    sys.path.insert(0, ROOT)
    from server.daemon_autostart import _start_daemon_windows
    if not _start_daemon_windows():
        return False
    for _ in range(40):
        time.sleep(1)
        if ping():
            return True
    return False


def main() -> int:
    ts = time.strftime("%Y%m%d_%H%M%S")
    os.makedirs(BACKUPS, exist_ok=True)
    result: dict = {"ts": ts, "graph_path": GRAPH, "ok": False}

    result["size_before"] = os.path.getsize(GRAPH)
    result["sha256_before"] = sha256(GRAPH)
    result["daemon_pid_before"] = daemon_pid()

    if not stop_daemon():
        result["error"] = "daemon stop failed"
        print(json.dumps(result, ensure_ascii=False, indent=1))
        return 1
    result["daemon_stopped"] = True

    backup = os.path.join(BACKUPS, f"graph.db.pre-gd13-{ts}")
    shutil.copy2(GRAPH, backup)
    result["backup_path"] = backup
    result["backup_size"] = os.path.getsize(backup)
    result["backup_sha256"] = sha256(backup)
    result["hash_match"] = result["backup_sha256"] == result["sha256_before"]

    result["daemon_restarted"] = start_daemon()
    result["daemon_pid_after"] = daemon_pid()
    result["ok"] = bool(result["hash_match"] and result["daemon_restarted"])
    print(json.dumps(result, ensure_ascii=False, indent=1))
    return 0 if result["ok"] else 1


if __name__ == "__main__":
    sys.exit(main())
