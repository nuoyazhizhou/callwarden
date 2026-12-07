#!/usr/bin/env python3
"""CG-D1P-RUNTIME test：干净 env 下重复重启，验证任务库权威持久生效（重启不丢卡）。"""
from __future__ import annotations

import json
import os
import subprocess
import sys
import time

ROOT = "C:/git_work/callwarden"
HOME = os.path.expanduser("~")
CURRENT = os.path.join(HOME, ".callwarden", "runtime", "current")

CARDS = {
    "D1": "T-1796655786003-145dc7b4",
    "D2": "T-1796655786359-29a34824",
    "D3": "T-1796654835333-bc0f8c10",
    "D1P-RUNTIME": "T-1796686653832-0e661544",
    "D1P-FTS": "T-1796686658959-3ffdd30c",
}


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


def cw(*args: str) -> str:
    proc = subprocess.run([sys.executable, os.path.join(ROOT, "cw.py"), *args],
                          cwd=ROOT, capture_output=True, text=True, encoding="utf-8", errors="replace")
    return (proc.stdout or "").strip()


def main() -> int:
    label = sys.argv[1] if len(sys.argv) > 1 else "restart"
    print(f"=== {label} ===")
    pid = daemon_pid()
    print(f"pid before: {pid}")
    if pid:
        subprocess.run(["taskkill", "/F", "/PID", str(pid)], capture_output=True)
        for _ in range(20):
            time.sleep(0.5)
            if not daemon_pid():
                break
        if daemon_pid():
            print("FATAL: still running")
            return 1
    print("daemon stopped")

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

    # 卡片可见性
    for name, tid in CARDS.items():
        out = cw("task", "show", tid)
        first = [ln.strip() for ln in out.splitlines() if ln.strip().startswith("Status:")]
        print(f"{name}: {first[0] if first else out.splitlines()[:1]}")

    # 本次任务治理面（workspace binding 由 task show 的 Governance 段体现）
    own = cw("task", "show", CARDS["D1P-RUNTIME"])
    gov = [ln.strip() for ln in own.splitlines() if "lifecycle_status" in ln or "workspace" in ln.lower()]
    print("own governance:", gov[:4])

    # D2 观测面
    st = cw("status")
    print("\n".join([ln for ln in st.splitlines() if "codegraph_source" in ln or "status:" in ln]))

    # workspace binding 反查（next-action 需要真实 workspace instance）
    na = cw("task", "next-action", CARDS["D1"], "--workspace-instance-id", "4baea3ff12c2ea5c", "--json")
    try:
        na_obj = json.loads(na)
        print("D1 next-action:", json.dumps({k: na_obj.get(k) for k in
                                             ("lifecycle_status", "workflow_status", "current_role",
                                              "next_role", "next_action", "matches_current_routing")},
                                            ensure_ascii=False))
    except (ValueError, TypeError):
        print("D1 next-action raw:", na[:400])
    return 0


if __name__ == "__main__":
    sys.exit(main())
