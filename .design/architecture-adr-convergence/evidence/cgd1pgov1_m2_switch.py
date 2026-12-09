#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""CG-D1P-GOV-1-M2：daemon 任务库切换（governance.db <-> callwarden.db）+ 受控重启。

用法：
    python cgd1pgov1_m2_switch.py --target governance --sync
    python cgd1pgov1_m2_switch.py --target callwarden
    python cgd1pgov1_m2_switch.py --target governance

行为：
1. `--sync`：先运行 M1 幂等并集脚本（把 M1 收尾与 M2 卡写入 governance.db）；
2. 备份当前 daemon.json 到 ~/.callwarden/backups/m2-<ts>/；
3. 仅修改 `task_db_path`，其它键原样保留；
4. 停止 cw-daemon（taskkill /F）并等待进程消失；
5. 以配置优先方式重启（清理 CW_DAEMON_TASK_DB 后调用
   `daemon_autostart._start_daemon_windows`）；
6. 就绪轮询：`cw task show <M2 卡>` 成功即视为任务库可读；
7. 任一环节失败 → 还原 daemon.json 并重启回滚。

输出：JSON 摘要（目标、配置前后 hash、PID、耗时、就绪结果、同步报告）。
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import subprocess
import sys
import time

REPO = r"c:\git_work\callwarden"
HOME = os.path.expanduser("~")
CFG = os.path.join(HOME, ".callwarden", "daemon", "daemon.json")
GOVERNANCE = os.path.join(HOME, ".callwarden", "governance.db")
LEGACY = os.path.join(HOME, ".callwarden", "callwarden.db")
SYNC_SCRIPT = os.path.join(
    REPO, ".design", "architecture-adr-convergence", "evidence", "cgd1pgov1_m1_union.py")
M2_TASK = "T-1796784656200-02ad6114"
DAEMON_IMAGE = "cw-daemon.exe"


def sha256_file(path: str) -> str:
    h = hashlib.sha256()
    with open(path, "rb") as fh:
        for chunk in iter(lambda: fh.read(1024 * 1024), b""):
            h.update(chunk)
    return h.hexdigest()


def daemon_pids() -> list:
    out = subprocess.run(
        ["powershell", "-NoProfile", "-Command",
         "(Get-Process cw-daemon -ErrorAction SilentlyContinue).Id"],
        capture_output=True, text=True, encoding="utf-8", errors="replace")
    return [int(x) for x in out.stdout.split() if x.strip().isdigit()]


def stop_daemon(timeout: float = 20.0) -> list:
    before = daemon_pids()
    if before:
        subprocess.run(["taskkill", "/IM", DAEMON_IMAGE, "/F"],
                       capture_output=True, text=True)
    deadline = time.time() + timeout
    while time.time() < deadline:
        if not daemon_pids():
            return before
        time.sleep(0.5)
    raise RuntimeError(f"daemon 未在 {timeout}s 内退出: {daemon_pids()}")


def start_daemon() -> None:
    sys.path.insert(0, r"C:\git_work")
    os.environ.pop("CW_DAEMON_TASK_DB", None)
    from callwarden.server.daemon_autostart import _start_daemon_windows  # noqa: PLC0415

    if not _start_daemon_windows():
        raise RuntimeError("_start_daemon_windows() 返回 False")


def task_show() -> tuple:
    proc = subprocess.run(
        [sys.executable, "cw.py", "task", "show", M2_TASK],
        cwd=REPO, capture_output=True, text=True,
        encoding="utf-8", errors="replace", timeout=60)
    return proc.returncode, (proc.stdout or "") + (proc.stderr or "")


def wait_ready(timeout: float = 60.0) -> dict:
    deadline = time.time() + timeout
    attempts = 0
    last = ""
    while time.time() < deadline:
        attempts += 1
        try:
            code, out = task_show()
        except subprocess.TimeoutExpired:
            code, out = 1, "timeout"
        last = out.strip().splitlines()[:3]
        if code == 0 and M2_TASK in out:
            return {"ready": True, "attempts": attempts, "pid": daemon_pids()}
        time.sleep(1.0)
    return {"ready": False, "attempts": attempts, "pid": daemon_pids(), "last": last}


def run_sync() -> dict:
    stamp = time.strftime("%Y%m%d_%H%M%S")
    report = os.path.join(HOME, ".callwarden", "backups", "m2-" + stamp,
                          "sync-before-switch.json")
    os.makedirs(os.path.dirname(report), exist_ok=True)
    proc = subprocess.run(
        [sys.executable, SYNC_SCRIPT, "--report", report],
        cwd=REPO, capture_output=True, text=True,
        encoding="utf-8", errors="replace", timeout=900)
    if proc.returncode != 0:
        raise RuntimeError(f"增量同步失败: {(proc.stderr or '')[-800:]}")
    with open(report, encoding="utf-8") as fh:
        data = json.load(fh)
    return {
        "report": report,
        "inserted": data["inserted_total"],
        "updated": data["updated_total"],
        "fk": data["foreign_key_check_violations"],
    }


def write_config(target_path: str) -> tuple:
    with open(CFG, encoding="utf-8") as fh:
        cfg = json.load(fh)
    before = cfg.get("task_db_path")
    if before == target_path:
        return before, before, False
    cfg["task_db_path"] = target_path
    with open(CFG, "w", encoding="utf-8", newline="\n") as fh:
        fh.write(json.dumps(cfg, ensure_ascii=False, indent=2) + "\n")
    return before, target_path, True


def backup_config() -> str:
    stamp = time.strftime("%Y%m%d_%H%M%S")
    dst = os.path.join(HOME, ".callwarden", "backups", "m2-" + stamp, "daemon.json")
    os.makedirs(os.path.dirname(dst), exist_ok=True)
    with open(CFG, "rb") as src, open(dst, "wb") as out:
        out.write(src.read())
    return dst


def switch(target: str, do_sync: bool) -> int:
    target_path = GOVERNANCE if target == "governance" else LEGACY
    started = time.time()
    summary = {"target": target, "target_path": target_path}
    backup = backup_config()
    summary["config_backup"] = backup
    summary["config_sha256_before"] = sha256_file(CFG)
    old_pids = daemon_pids()
    summary["old_pids"] = old_pids
    summary["sync"] = run_sync() if do_sync else None
    before_path, after_path, changed = write_config(target_path)
    summary["task_db_path_before"] = before_path
    summary["task_db_path_after"] = after_path
    summary["config_changed"] = changed
    summary["config_sha256_after"] = sha256_file(CFG)
    try:
        summary["stopped_pids"] = stop_daemon()
        start_daemon()
        ready = wait_ready()
        summary["ready"] = ready
        if not ready.get("ready"):
            raise RuntimeError(f"重启后任务库不可读: {ready}")
    except Exception as exc:  # noqa: BLE001
        summary["error"] = str(exc)
        with open(backup, "rb") as src, open(CFG, "wb") as out:
            out.write(src.read())
        summary["reverted_config"] = True
        try:
            stop_daemon()
            start_daemon()
            summary["reverted_ready"] = wait_ready(30.0)
        except Exception as exc2:  # noqa: BLE001
            summary["revert_error"] = str(exc2)
        summary["elapsed_secs"] = round(time.time() - started, 1)
        print(json.dumps(summary, ensure_ascii=False, indent=2))
        return 1
    summary["elapsed_secs"] = round(time.time() - started, 1)
    print(json.dumps(summary, ensure_ascii=False, indent=2))
    return 0


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--target", required=True, choices=("governance", "callwarden"))
    parser.add_argument("--sync", action="store_true")
    args = parser.parse_args()
    return switch(args.target, args.sync)


if __name__ == "__main__":
    sys.exit(main())
