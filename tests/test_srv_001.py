"""SRV-001：server mcp common Python authority → Rust daemon 收敛测试。

fixture 矩阵（task SRV-001 step[2] check_items）：
- success：daemon 返回权威任务库路径；
- invalid：daemon 返回缺 db_path 的响应（graceful，不回退 SQLite）；
- authority：daemon 拒绝（DaemonUnavailableError）；
- unavailable：daemon 不可用（DaemonUnavailableError，fail-closed）；
- restart：首次不可用后恢复。

不变量断言：`_get_db_path_for_daemon` 只经 daemon RPC 取路径；`get_db` 本地
单例门面已随 20.6-C4 物理删除（模块内无任何本地 SQLite authority 出口）。
"""

import pytest

from callwarden.server import _mcp_common
from callwarden.server.daemon_client import DaemonUnavailableError


def _patch_rpc(monkeypatch, fn):
    monkeypatch.setattr(_mcp_common, "_call_daemon_rpc", fn)


def test_success_returns_db_path(monkeypatch):
    _patch_rpc(
        monkeypatch,
        lambda method, params=None: {"db_path": "/home/u/.callwarden/callwarden.db"},
    )
    assert (
        _mcp_common._get_db_path_for_daemon() == "/home/u/.callwarden/callwarden.db"
    )


def test_success_echoes_workspace_instance_id(monkeypatch):
    _patch_rpc(
        monkeypatch,
        lambda method, params=None: {
            "db_path": "/home/u/.callwarden/callwarden.db",
            "workspace_instance_id": "ws-abc",
        },
    )
    assert _mcp_common._get_db_path_for_daemon() == "/home/u/.callwarden/callwarden.db"


def test_invalid_response_no_db_path_is_graceful(monkeypatch):
    # daemon 返回缺 db_path 字段的响应：graceful 返回空串，不抛、不回退 SQLite。
    _patch_rpc(monkeypatch, lambda method, params=None: {"unexpected": True})
    assert _mcp_common._get_db_path_for_daemon() == ""


def test_authority_denied_raises(monkeypatch):
    def boom(method, params=None):
        raise DaemonUnavailableError("daemon 拒绝（authority denied）")

    _patch_rpc(monkeypatch, boom)
    with pytest.raises(DaemonUnavailableError):
        _mcp_common._get_db_path_for_daemon()


def test_daemon_unavailable_raises(monkeypatch):
    def boom(method, params=None):
        raise DaemonUnavailableError("daemon 不可用")

    _patch_rpc(monkeypatch, boom)
    with pytest.raises(DaemonUnavailableError):
        _mcp_common._get_db_path_for_daemon()


def test_restart_recovers(monkeypatch):
    states = {"n": 0}

    def flaky(method, params=None):
        states["n"] += 1
        if states["n"] == 1:
            raise DaemonUnavailableError("daemon 重启中")
        return {"db_path": "/home/u/.callwarden/callwarden.db"}

    _patch_rpc(monkeypatch, flaky)
    with pytest.raises(DaemonUnavailableError):
        _mcp_common._get_db_path_for_daemon()
    assert _mcp_common._get_db_path_for_daemon() == "/home/u/.callwarden/callwarden.db"


def test_no_get_db_called_after_migration(monkeypatch):
    # 20.6-C4（T-1796110768178-3a8e23cc）：`get_db` 本地单例门面已物理删除，
    # 模块层不存在任何本地 SQLite authority 出口（比"不被调用"更强的结构保证）。
    assert not hasattr(_mcp_common, "get_db")
    assert not hasattr(_mcp_common, "_db_instance")
    _patch_rpc(
        monkeypatch,
        lambda method, params=None: {"db_path": "/x/callwarden.db"},
    )
    assert _mcp_common._get_db_path_for_daemon() == "/x/callwarden.db"
