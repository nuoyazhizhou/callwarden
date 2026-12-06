"""SRV-007 迁移验收（退役态）：daemon protocol rollback authority 全量归 Rust。

覆盖 task `T-1787323461012-d8597160`（SRV-007）。

历史背景：SRV-007 曾把 Python
`server/daemon_protocol.py::_is_rust_protocol_rolled_back` 从本地 SQLite 探测改为
daemon RPC 薄客户端，并以内存态 FakeProtocolDaemon 验证
success / invalid / authority / unavailable / restart 负矩阵，同时引入
`_ROLLBACK_QUERY_STATE` in-flight 重入守卫（协议自依赖环防护）。

现状（任务 20.4，提交 25f2575）：daemon_protocol.py 的 rollback 探测与
callwarden_core 短路层整体拆除，模块只保留纯 Python 帧传输原语与异常类型。
SRV-007 的 Python 侧负矩阵因此不再有被测主体，改为固定退役不变量：

1. Python 侧不得再出现 rollback 探测符号，也不得依赖 sqlite3 / DB_PATH；
2. Rust daemon `daemon_protocol_handlers.rs` 保留
   `mcp.daemon_protocol.is_rust_protocol_rolled_back` 权威实现；
3. 传输原语（send_message / recv_message / parse_response）仍在，供迁移测试使用。
"""

from pathlib import Path

import callwarden.server.daemon_protocol as dp

ROOT = Path(__file__).resolve().parent.parent
PROTOCOL_PY = ROOT / "server" / "daemon_protocol.py"
RUST_HANDLERS = ROOT / "rust_ext" / "src" / "daemon" / "daemon_protocol_handlers.rs"


def test_python_rollback_probe_retired():
    """`_is_rust_protocol_rolled_back` 已退役，Python 侧无本地 DB 探测。"""
    assert not hasattr(dp, "_is_rust_protocol_rolled_back")
    assert not hasattr(dp, "_ROLLBACK_QUERY_STATE")

    src = PROTOCOL_PY.read_text(encoding="utf-8")
    assert "sqlite3" not in src, "daemon_protocol.py 不得再持有本地 SQLite 探测"
    assert "DB_PATH" not in src, "daemon_protocol.py 不得再依赖 callwarden.config.DB_PATH"
    assert "import callwarden_core" not in src


def test_rust_owns_rollback_probe():
    """Rust daemon 保留 rollback 探测权威（mcp.daemon_protocol.*）。"""
    src = RUST_HANDLERS.read_text(encoding="utf-8")
    assert "handle_is_rust_protocol_rolled_back" in src
    assert "mcp.daemon_protocol.is_rust_protocol_rolled_back" in src


def test_transport_primitives_kept():
    """纯 Python 帧传输原语保留（迁移测试与 UDS 回退仍依赖）。"""
    for name in ("send_message", "recv_message", "parse_response"):
        assert hasattr(dp, name), f"daemon_protocol 缺传输原语 {name}"
    assert hasattr(dp, "DaemonRemoteError")
