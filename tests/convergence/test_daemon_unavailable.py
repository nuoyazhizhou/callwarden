"""daemon 不可用行为（Req 1.4 / tasks.md 21.4）。

不变量：daemon 不可达时 Python 侧只报告 `DaemonUnavailableError`、以非零码退出，
且**不得打开任何数据库文件**（禁止回退本地 SQLite / Python 影子 daemon）。

覆盖三层：

1. RPC 层：显式 endpoint 不可用时抛 `DaemonUnavailableError`；
2. CLI 层（真实子进程）：`cw graph-model repo list` 在无 daemon / 无 mTLS 证书的
   隔离 `CALLWARDEN_HOME` 下退出码非零，stderr 出现 `DaemonUnavailableError`，
   且 home 下没有任何 `*.db`（含 governance/registry/task 库）；
3. 命令层（进程内）：RPC 抛 `DaemonUnavailableError` 时命令函数原样上抛，
   期间 `sqlite3.connect` 一次都不被调用。
"""

from __future__ import annotations

import os
import subprocess
import sys
from pathlib import Path

import pytest

from callwarden.server.daemon_client import DaemonUnavailableError


REPO_ROOT = Path(__file__).resolve().parents[2]


def _clean_env(home: Path) -> dict:
    """构造隔离环境：不继承端点/证书/daemon 相关变量。"""
    env = dict(os.environ)
    for key in list(env):
        if key.startswith(("CW_", "CALLWARDEN_")):
            env.pop(key, None)
    env.update({
        "CALLWARDEN_HOME": str(home),
        "CALLWARDEN_SKIP_AUTO_SETUP": "1",
        "CW_DAEMON_HTTP_ENDPOINT": "https://127.0.0.1:9",
        "CW_DAEMON_BIN": str(home / "no_such_cw_daemon"),
        "CW_DAEMON_AUTOSTART_WINDOW": "0",
        "CW_DAEMON_PROBE_RETRY_WINDOW": "0",
        "PYTHONIOENCODING": "utf-8",
    })
    return env


def test_rpc_client_reports_daemon_unavailable():
    """RPC 层：endpoint 不可用时必须是 DaemonUnavailableError，不是本地降级。"""
    from callwarden.server.daemon_client import HttpDaemonRpcClient
    from callwarden.config import get_http_authority_id

    client = HttpDaemonRpcClient(
        endpoint="https://127.0.0.1:9",
        authority_id=get_http_authority_id(),
    )
    with pytest.raises(DaemonUnavailableError):
        client.call("query.search", {"query": "alpha", "limit": 1})


def test_cli_exits_nonzero_without_opening_any_db(tmp_path):
    """CLI 层：真实子进程非零退出、报告 DaemonUnavailableError、无 *.db 落盘。"""
    home = tmp_path / "home"
    home.mkdir()
    proc = subprocess.run(
        [sys.executable, str(REPO_ROOT / "cw.py"), "graph-model", "repo", "list", "--json"],
        cwd=str(REPO_ROOT),
        env=_clean_env(home),
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
        timeout=120,
    )
    combined = (proc.stdout or "") + (proc.stderr or "")
    assert proc.returncode != 0, f"daemon 不可用时必须非零退出，实际 rc=0\n{combined}"
    assert "DaemonUnavailableError" in combined, (
        f"stderr 未报告 DaemonUnavailableError：\n{combined}"
    )
    db_files = sorted(str(p.relative_to(home)) for p in home.rglob("*.db"))
    assert db_files == [], f"daemon 不可用时不得打开/创建数据库文件：{db_files}"


def test_command_propagates_without_sqlite(monkeypatch):
    """命令层：RPC 失败原样上抛，期间不触碰 sqlite3.connect。"""
    import sqlite3

    from callwarden.cli import graph_model_commands as gmc

    def _boom(*_args, **_kwargs):
        raise DaemonUnavailableError("E_HTTP_DAEMON_UNAVAILABLE: connection refused")

    def _no_sqlite(*_args, **_kwargs):
        raise AssertionError("daemon 不可用时禁止打开 SQLite")

    monkeypatch.setattr(gmc, "call_daemon", _boom)
    monkeypatch.setattr(sqlite3, "connect", _no_sqlite)

    with pytest.raises(DaemonUnavailableError):
        gmc.run_graph_model_command(["repo", "list"])
