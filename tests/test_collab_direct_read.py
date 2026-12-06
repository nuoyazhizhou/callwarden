"""S5（退役态）：collab 只读工具本地直读层退役，统一经 daemon RPC。

历史背景：`tools_collab._collab_direct_read(db, method, params)` 曾直查本地
SQLite 实现 role_view.get / evidence.query / freshness.status /
gate.decision.query 四个只读接缝（P1 集成面 4.8-4.11）。

现状（20.6-C2，T-1796110768178-3a8e23cc）：本地直读层整体删除，4 个只读工具
统一经 `route_rpc`（`_route`）走 daemon 权威。本测试固定退役不变量：

1. tools_collab 不再暴露 `_collab_direct_read` / `_h_gate_decision` / `_bind_readonly_db`；
2. 模块源码不再持有 sqlite3 直连或 `conn.execute` 本地查询；
3. 4 个只读工具仍注册并全部经 `_route` 转发 daemon。

负矩阵（success / invalid / authority / unavailable / restart）随之迁移到
daemon 侧 RPC 测试，本文件只做静态退役门禁。
"""

from pathlib import Path

import callwarden.server.tools.tools_collab as tools_collab

ROOT = Path(__file__).resolve().parent.parent
SRC = ROOT / "server" / "tools" / "tools_collab.py"

_RETIRED_SYMBOLS = ("_collab_direct_read", "_h_gate_decision", "_bind_readonly_db")

_ROUTED_TOOLS = (
    "_route('get_role_view'",
    "_route('find_evidence'",
    "_route('get_freshness_status'",
    "_route('get_gate_decision'",
)


def test_direct_read_layer_retired():
    """本地直读层符号已删除（不再保留供追溯）。"""
    for name in _RETIRED_SYMBOLS:
        assert not hasattr(tools_collab, name), f"tools_collab 不得再有 {name}"


def test_no_local_sqlite_authority():
    """模块源码不得持有本地 SQLite 权威。"""
    src = SRC.read_text(encoding="utf-8")
    assert "import sqlite3" not in src
    assert "conn.execute" not in src


def test_readonly_tools_route_via_daemon():
    """4 个只读工具仍注册，且全部经 _route 走 daemon RPC。"""
    src = SRC.read_text(encoding="utf-8")
    for pattern in _ROUTED_TOOLS:
        assert pattern in src, f"只读工具未走 daemon RPC：{pattern}"
