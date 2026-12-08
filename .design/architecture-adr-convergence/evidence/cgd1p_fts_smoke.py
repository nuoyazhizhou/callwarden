#!/usr/bin/env python3
"""CG-D1P-FTS test：graph 模式 C2 FTS 检索冒烟 + 默认 legacy 回退。"""
from __future__ import annotations

import json
import os
import subprocess
import sys
import time

ROOT = "C:/git_work/callwarden"


def daemon_pid() -> int:
    out = subprocess.run(
        ["powershell", "-NoProfile", "-Command",
         "(Get-Process cw-daemon -ErrorAction SilentlyContinue).Id"],
        capture_output=True, text=True).stdout.strip()
    return int(out) if out.isdigit() else 0


def ping() -> bool:
    return subprocess.run([sys.executable, os.path.join(ROOT, "cw.py"), "daemon", "ping"],
                          cwd=ROOT, capture_output=True, text=True).returncode == 0


def cw(*args: str) -> str:
    p = subprocess.run([sys.executable, os.path.join(ROOT, "cw.py"), *args],
                       cwd=ROOT, capture_output=True, text=True, encoding="utf-8", errors="replace")
    return (p.stdout or p.stderr or "").strip()


def restart(source: str | None) -> bool:
    pid = daemon_pid()
    if pid:
        subprocess.run(["taskkill", "/F", "/PID", str(pid)], capture_output=True)
        for _ in range(20):
            time.sleep(0.5)
            if not daemon_pid():
                break
    os.environ.pop("CW_DAEMON_TASK_DB", None)
    if source:
        os.environ["CW_CODEGRAPH_SOURCE"] = source
    else:
        os.environ.pop("CW_CODEGRAPH_SOURCE", None)
    sys.path.insert(0, ROOT)
    from server.daemon_autostart import _start_daemon_windows
    ok = _start_daemon_windows()
    for _ in range(40):
        time.sleep(1)
        if ping():
            return ok
    return False


def main() -> int:
    label = sys.argv[1] if len(sys.argv) > 1 else "graph"
    source = None if label == "legacy" else label
    print(f"=== restart source={source or '<default>'} ===")
    ok = restart(source)
    print("restart ok:", ok, "pid:", daemon_pid())
    if not ok:
        return 1
    st = cw("status")
    print("\n".join([ln for ln in st.splitlines() if "codegraph_source" in ln or "files:" in ln or "status:" in ln]))
    for term in ("handler", "graph", "query"):
        out = cw("search", term)
        head = [ln.strip() for ln in out.splitlines() if ln.strip()][:2]
        print(f"search {term!r}:", head)
    print(json.dumps({"source": source, "pid": daemon_pid()}, ensure_ascii=False))
    return 0


if __name__ == "__main__":
    sys.exit(main())
