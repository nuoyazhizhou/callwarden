#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""CG-D3 前置缺口 M2-TC：toolchain 数据迁移独立库 + toolchain_db_path 切换 + 受控重启。

背景：toolchain_db_path 历史默认指向 legacy callwarden.db（仅 1 行探针数据）。
D3 移库会把 callwarden.db 移入 backups/，若 toolchain_db_path 不先迁走：
ToolchainStore::open（Connection::open + 幂等 DDL）会在原路径自动建空库，
toolchain.* RPC 静默返回空集，且破坏「移库后零残留」验收。

行为：
1. 记录 callwarden.db 迁移前 sha256（迁移后必须字节级一致）；
2. 只读打开 callwarden.db（mode=ro + query_only），4 张 toolchain 表整表复制到
   新建 ~/.callwarden/toolchain.db（DDL 与 rust TOOLCHAIN_SCHEMA_DDL 逐字一致，
   INSERT OR IGNORE 幂等只增不删，保留原 id）；
3. 备份 daemon.json，仅改 toolchain_db_path，其余键原样保留；
4. 停止 cw-daemon 并以配置优先方式重启（清理 CW_DAEMON_TASK_DB 后调用
   daemon_autostart._start_daemon_windows）；
5. 就绪轮询：cw task show <本卡> 成功即视为任务库可读；
   再独立校验 cw toolchain list 含迁移行、callwarden.db sha256 未变；
6. 任一环节失败 → 还原 daemon.json 并重启回滚。

输出：JSON 摘要（迁移计数、配置前后 hash、PID、耗时、就绪与校验结果）。
"""
from __future__ import annotations

import hashlib
import json
import os
import sqlite3
import subprocess
import sys
import time

REPO = r"c:\git_work\callwarden"
HOME = os.path.expanduser("~")
CFG = os.path.join(HOME, ".callwarden", "daemon", "daemon.json")
LEGACY = os.path.join(HOME, ".callwarden", "callwarden.db")
TOOLCHAIN_DB = os.path.join(HOME, ".callwarden", "toolchain.db")
GAP_TASK = "T-1796787491999-45783a50"
DAEMON_IMAGE = "cw-daemon.exe"
TOOLCHAIN_DB_PATH_CFG = os.path.join(HOME, ".callwarden", "toolchain.db")

# 与 rust_ext/src/daemon/toolchain.rs TOOLCHAIN_SCHEMA_DDL 逐字一致
DDL = """
CREATE TABLE IF NOT EXISTS toolchains (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT UNIQUE NOT NULL,
    compiler_path TEXT NOT NULL,
    compiler_type TEXT NOT NULL,
    version TEXT DEFAULT '',
    target_triple TEXT DEFAULT '',
    sysroot TEXT DEFAULT '',
    include_dirs TEXT DEFAULT '[]',
    predefined_macros TEXT DEFAULT '{}',
    fingerprint TEXT UNIQUE NOT NULL,
    created_at REAL NOT NULL,
    updated_at REAL NOT NULL,
    description TEXT DEFAULT ''
);

CREATE TABLE IF NOT EXISTS workspace_toolchains (
    workspace_id INTEGER NOT NULL,
    toolchain_id INTEGER NOT NULL,
    build_context_hash TEXT DEFAULT '',
    PRIMARY KEY (workspace_id, toolchain_id, build_context_hash)
);

CREATE TABLE IF NOT EXISTS workspace_build_contexts (
    workspace_id INTEGER NOT NULL,
    build_context_hash TEXT NOT NULL,
    name TEXT DEFAULT '',
    compile_flags TEXT DEFAULT '[]',
    defines TEXT DEFAULT '{}',
    include_paths TEXT DEFAULT '[]',
    is_active INTEGER DEFAULT 0,
    created_at REAL NOT NULL,
    PRIMARY KEY (workspace_id, build_context_hash)
);

CREATE TABLE IF NOT EXISTS resolved_edges (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    workspace_id INTEGER NOT NULL,
    build_context_hash TEXT NOT NULL,
    caller_symbol_id INTEGER NOT NULL,
    callee_symbol_id INTEGER NOT NULL,
    callee_name TEXT NOT NULL,
    callee_file TEXT DEFAULT '',
    call_line INTEGER DEFAULT 0,
    resolution_method TEXT DEFAULT '',
    created_at REAL NOT NULL,
    UNIQUE(workspace_id, build_context_hash, caller_symbol_id, callee_symbol_id, call_line)
);

CREATE INDEX IF NOT EXISTS idx_toolchain_fingerprint ON toolchains(fingerprint);
CREATE INDEX IF NOT EXISTS idx_workspace_toolchains_ws ON workspace_toolchains(workspace_id);
CREATE INDEX IF NOT EXISTS idx_workspace_toolchains_ctx ON workspace_toolchains(build_context_hash);
CREATE INDEX IF NOT EXISTS idx_build_contexts_ws ON workspace_build_contexts(workspace_id);
CREATE INDEX IF NOT EXISTS idx_build_contexts_active ON workspace_build_contexts(workspace_id, is_active);
CREATE INDEX IF NOT EXISTS idx_resolved_edges_ws_ctx ON resolved_edges(workspace_id, build_context_hash);
CREATE INDEX IF NOT EXISTS idx_resolved_edges_caller ON resolved_edges(caller_symbol_id);
CREATE INDEX IF NOT EXISTS idx_resolved_edges_callee ON resolved_edges(callee_symbol_id);
"""

TABLES = ("toolchains", "workspace_toolchains", "workspace_build_contexts", "resolved_edges")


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


def wait_ready(timeout: float = 60.0) -> dict:
    deadline = time.time() + timeout
    attempts = 0
    last = ""
    while time.time() < deadline:
        attempts += 1
        try:
            proc = subprocess.run(
                [sys.executable, "cw.py", "task", "show", GAP_TASK],
                cwd=REPO, capture_output=True, text=True,
                encoding="utf-8", errors="replace", timeout=60)
            code, out = proc.returncode, (proc.stdout or "") + (proc.stderr or "")
        except subprocess.TimeoutExpired:
            code, out = 1, "timeout"
        last = out.strip().splitlines()[:3]
        if code == 0 and GAP_TASK in out:
            return {"ready": True, "attempts": attempts, "pid": daemon_pids()}
        time.sleep(1.0)
    return {"ready": False, "attempts": attempts, "pid": daemon_pids(), "last": last}


def toolchain_list_out() -> str:
    proc = subprocess.run(
        [sys.executable, "cw.py", "toolchain", "list"],
        cwd=REPO, capture_output=True, text=True,
        encoding="utf-8", errors="replace", timeout=60)
    return (proc.stdout or "") + (proc.stderr or "")


def migrate() -> dict:
    """A 侧只读 → B 侧幂等只增不删；返回每表 inserted/skipped 计数。"""
    src = sqlite3.connect("file:" + LEGACY + "?mode=ro", uri=True)
    src.execute("PRAGMA query_only=1")
    dst = sqlite3.connect(TOOLCHAIN_DB)
    dst.execute("PRAGMA busy_timeout=15000")
    dst.execute("PRAGMA journal_mode=WAL")
    dst.executescript(DDL)
    report = {}
    try:
        for table in TABLES:
            cols = [r[1] for r in src.execute(f"PRAGMA table_info({table})").fetchall()]
            rows = src.execute(f"SELECT {','.join(cols)} FROM {table}").fetchall()
            inserted = skipped = 0
            for row in rows:
                ph = ",".join("?" for _ in cols)
                cur = dst.execute(
                    f"INSERT OR IGNORE INTO {table} ({','.join(cols)}) VALUES ({ph})",
                    row)
                if cur.rowcount > 0:
                    inserted += 1
                else:
                    skipped += 1
            report[table] = {"source": len(rows), "inserted": inserted, "skipped": skipped}
        dst.commit()
        ok = dst.execute("PRAGMA integrity_check").fetchone()[0]
        report["integrity_check"] = ok
        if ok != "ok":
            raise RuntimeError(f"toolchain.db integrity_check: {ok}")
    finally:
        src.close()
        dst.close()
    return report


def backup_config() -> str:
    stamp = time.strftime("%Y%m%d_%H%M%S")
    dst = os.path.join(HOME, ".callwarden", "backups", "m2tc-" + stamp, "daemon.json")
    os.makedirs(os.path.dirname(dst), exist_ok=True)
    with open(CFG, "rb") as src, open(dst, "wb") as out:
        out.write(src.read())
    return dst


def write_config() -> tuple:
    with open(CFG, encoding="utf-8") as fh:
        cfg = json.load(fh)
    before = cfg.get("toolchain_db_path")
    if before == TOOLCHAIN_DB_PATH_CFG:
        return before, before, False
    cfg["toolchain_db_path"] = TOOLCHAIN_DB_PATH_CFG
    with open(CFG, "w", encoding="utf-8", newline="\n") as fh:
        fh.write(json.dumps(cfg, ensure_ascii=False, indent=2) + "\n")
    return before, TOOLCHAIN_DB_PATH_CFG, True


def main() -> int:
    started = time.time()
    summary = {
        "legacy_db": LEGACY,
        "legacy_sha256_before": sha256_file(LEGACY),
        "toolchain_db": TOOLCHAIN_DB,
        "toolchain_db_existed_before": os.path.exists(TOOLCHAIN_DB),
    }
    backup = backup_config()
    summary["config_backup"] = backup
    summary["config_sha256_before"] = sha256_file(CFG)
    old_pids = daemon_pids()
    summary["old_pids"] = old_pids
    try:
        summary["migrate"] = migrate()
        before_path, after_path, changed = write_config()
        summary["toolchain_db_path_before"] = before_path
        summary["toolchain_db_path_after"] = after_path
        summary["config_changed"] = changed
        summary["config_sha256_after"] = sha256_file(CFG)
        summary["stopped_pids"] = stop_daemon()
        start_daemon()
        ready = wait_ready()
        summary["ready"] = ready
        if not ready.get("ready"):
            raise RuntimeError(f"重启后任务库不可读: {ready}")
        listing = toolchain_list_out()
        summary["toolchain_list_has_probe_row"] = "s2-probe-gcc" in listing
        summary["legacy_sha256_after"] = sha256_file(LEGACY)
        summary["legacy_unchanged"] = (
            summary["legacy_sha256_after"] == summary["legacy_sha256_before"])
        if not summary["toolchain_list_has_probe_row"]:
            raise RuntimeError(f"toolchain list 未返回迁移行: {listing[:300]}")
        if not summary["legacy_unchanged"]:
            raise RuntimeError("callwarden.db sha256 在迁移后发生变化")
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


if __name__ == "__main__":
    sys.exit(main())
