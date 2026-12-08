#!/usr/bin/env python3
"""CG-D1P-FTS implement：停 daemon → 备份 graph.db → 重启 → 触发 ensure_graph_schema/FTS 回填。

触发路径：`cw graph-model repo list`（daemon 以可写 Connection 打开 graph.db →
BlobStore::open_with_schema → ensure_graph_schema → graph_fts_state 无标记 → rebuild_blob_symbols_fts）。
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
    return subprocess.run([sys.executable, os.path.join(ROOT, "cw.py"), "daemon", "ping"],
                          cwd=ROOT, capture_output=True, text=True).returncode == 0


def cw(*args: str) -> subprocess.CompletedProcess:
    return subprocess.run([sys.executable, os.path.join(ROOT, "cw.py"), *args],
                          cwd=ROOT, capture_output=True, text=True, encoding="utf-8", errors="replace")


def main() -> int:
    ts = time.strftime("%Y%m%d_%H%M%S")
    os.makedirs(BACKUPS, exist_ok=True)

    print("=== before ===")
    before_hash = sha256(GRAPH)
    print(f"graph.db size={os.path.getsize(GRAPH)} sha256={before_hash}")

    pid = daemon_pid()
    print(f"daemon pid: {pid}")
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

    backup = os.path.join(BACKUPS, f"graph.db.pre-fts-{ts}")
    shutil.copy2(GRAPH, backup)
    backup_hash = sha256(backup)
    print(f"backup: {backup} size={os.path.getsize(backup)} sha256={backup_hash}")
    if backup_hash != before_hash:
        print("FATAL: backup hash mismatch")
        return 1

    # 重启 daemon（干净 env，配置驱动）
    os.environ.pop("CW_DAEMON_TASK_DB", None)
    os.environ.pop("CW_CODEGRAPH_SOURCE", None)
    sys.path.insert(0, ROOT)
    from server.daemon_autostart import _start_daemon_windows
    print(f"autostart: {_start_daemon_windows()}")
    ok = False
    for _ in range(40):
        time.sleep(1)
        if ping():
            ok = True
            break
    print(f"ping ok: {ok} pid={daemon_pid()}")
    if not ok:
        return 1

    # 触发可写 open → ensure_graph_schema → rebuild
    proc = cw("graph-model", "repo", "list", "--json")
    print("graph-model repo list rc:", proc.returncode)
    print(proc.stdout[:600])
    if proc.returncode != 0:
        print(proc.stderr[:600])

    after_hash = sha256(GRAPH)
    print(f"=== after ===\ngraph.db size={os.path.getsize(GRAPH)} sha256={after_hash}")
    print(json.dumps({"before": before_hash, "after": after_hash, "backup": backup}, ensure_ascii=False))
    return 0


if __name__ == "__main__":
    sys.exit(main())
