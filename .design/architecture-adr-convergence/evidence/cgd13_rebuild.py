#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""G-D1-3 rebuild：删除 graph.db → 重启 daemon（自动建 schema）→ snapshot.build(真实 SHA) → refresh_overlay。

本卡唯一授权写入对象：~/.callwarden/graph.db。
legacy `callwarden.db` / `governance.db` / runtime 二进制均不写。
"""
from __future__ import annotations

import json
import os
import subprocess
import sys
import time

ROOT = r"c:\git_work\callwarden"
HOME = os.path.expanduser("~")
CW = os.path.join(HOME, ".callwarden")
GRAPH = os.path.join(CW, "graph.db")
REPO_ID = 1
WS_ID = 1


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
    if pid:
        subprocess.run(["taskkill", "/F", "/PID", str(pid)], capture_output=True)
        for _ in range(20):
            time.sleep(0.5)
            if not daemon_pid():
                break
    return daemon_pid() == 0


def start_daemon() -> bool:
    os.environ.pop("CW_DAEMON_TASK_DB", None)
    os.environ.pop("CW_CODEGRAPH_SOURCE", None)
    sys.path.insert(0, ROOT)
    from server.daemon_autostart import _start_daemon_windows
    if not _start_daemon_windows():
        return False
    for _ in range(60):
        time.sleep(1)
        if ping():
            return True
    return False


def call_rpc(method: str, params: dict):
    from server.daemon_client import get_daemon_client
    client = get_daemon_client()
    if getattr(client, "is_http_client", False) and hasattr(client, "call_with_autostart"):
        return client.call_with_autostart(method, params)
    call = getattr(client, "call", None) or getattr(client, "_rpc").call
    return call(method, params)


def main() -> int:
    out: dict = {"ok": False}
    out["head_sha"] = subprocess.run(
        ["git", "-C", ROOT, "rev-parse", "HEAD"], capture_output=True, text=True).stdout.strip()
    out["head_tree"] = subprocess.run(
        ["git", "-C", ROOT, "rev-parse", "HEAD^{tree}"], capture_output=True, text=True).stdout.strip()
    out["daemon_pid_before"] = daemon_pid()

    if not stop_daemon():
        out["error"] = "daemon stop failed"
        print(json.dumps(out, ensure_ascii=False, indent=1))
        return 1
    out["daemon_stopped"] = True

    # 删除 K 层库（备份见 evidence/cgd13-backup.md）
    removed = []
    for suffix in ("", "-wal", "-shm"):
        p = GRAPH + suffix
        if os.path.exists(p):
            os.remove(p)
            removed.append(p)
    out["removed"] = removed
    out["graph_exists_after_remove"] = os.path.exists(GRAPH)

    out["daemon_restarted"] = start_daemon()
    if not out["daemon_restarted"]:
        out["error"] = "daemon restart failed"
        print(json.dumps(out, ensure_ascii=False, indent=1))
        return 1
    out["daemon_pid_after"] = daemon_pid()

    # 触发可写 open（ensure_graph_schema 建 30 表 + FTS）
    try:
        repo_list = call_rpc("graph_model.repo.list", {})
        out["repo_list_ok"] = isinstance(repo_list, dict)
    except Exception as exc:  # noqa: BLE001 - 记录 RPC 失败原文，不吞错
        out["repo_list_error"] = f"{type(exc).__name__}: {exc}"

    t0 = time.time()
    try:
        built = call_rpc("graph_model.snapshot.build", {
            "repo_root": ROOT,
            "repo_id": REPO_ID,
            "commit": out["head_sha"],
        })
    except Exception as exc:  # noqa: BLE001
        out["build_error"] = f"{type(exc).__name__}: {exc}"
        print(json.dumps(out, ensure_ascii=False, indent=1))
        return 1
    out["build_seconds"] = round(time.time() - t0, 1)
    out["build"] = built

    try:
        out["overlay"] = call_rpc("graph_model.snapshot.refresh_overlay", {
            "root": ROOT,
            "workspace_id": WS_ID,
        })
    except Exception as exc:  # noqa: BLE001
        out["overlay_error"] = f"{type(exc).__name__}: {exc}"

    out["ok"] = isinstance(built, dict) and "snapshot_id" in built
    print(json.dumps(out, ensure_ascii=False, indent=1))
    return 0 if out["ok"] else 1


if __name__ == "__main__":
    sys.exit(main())
