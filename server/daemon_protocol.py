"""Enterprise daemon 的有界 UDS JSON RPC 协议。

20.4 起 Rust PyO3 短路（帧编解码/响应解析）已全部移除，
本模块只保留纯 Python 实现；rollback_config 分支与
callwarden_core 导入一并拆除。生产传输已切换 HTTP daemon 客户端，
本模块保留 ``DaemonRemoteError`` 等异常类型与纯 Python 帧实现
（供迁移测试与本地回退使用，随 20.6/20.8 收敛）。
"""

from __future__ import annotations

import json
import socket
import struct
from typing import Any, Dict


HEADER = struct.Struct("!I")
DEFAULT_MAX_MESSAGE_BYTES = 8 * 1024 * 1024
DEFAULT_MAX_FDS = 1


class ProtocolError(RuntimeError):
    """IPC 帧或 JSON 请求不合法。"""

class DaemonRemoteError(RuntimeError):
    """daemon 返回的结构化远端错误。"""

    def __init__(self, code: str, message: str):
        super().__init__(f"{code}: {message}")
        self.code = code
        self.message = message


def _recv_exact(sock: socket.socket, size: int) -> bytes:
    chunks = bytearray()
    while len(chunks) < size:
        chunk = sock.recv(size - len(chunks))
        if not chunk:
            raise ProtocolError("连接在消息接收完成前关闭")
        chunks.extend(chunk)
    return bytes(chunks)


def send_message(sock: socket.socket, message: Dict[str, Any],
                 max_bytes: int = DEFAULT_MAX_MESSAGE_BYTES) -> None:
    """发送单个长度分帧 JSON 对象（纯 Python 实现，20.4 起 Rust 短路已移除）。"""
    if not isinstance(message, dict):
        raise ProtocolError("消息必须是 JSON object")
    payload = json.dumps(
        message, ensure_ascii=False, separators=(",", ":")
    ).encode("utf-8")
    if len(payload) > max_bytes:
        raise ProtocolError(f"消息超过限制: {len(payload)} > {max_bytes}")
    sock.sendall(HEADER.pack(len(payload)) + payload)


def recv_message(sock: socket.socket,
                 max_bytes: int = DEFAULT_MAX_MESSAGE_BYTES) -> Dict[str, Any]:
    """接收单个长度分帧 JSON 对象（纯 Python 实现，20.4 起 Rust 短路已移除）。"""
    header_bytes = _recv_exact(sock, HEADER.size)
    (size,) = HEADER.unpack(header_bytes)
    if size <= 0 or size > max_bytes:
        raise ProtocolError(f"非法消息长度: {size}")
    payload = _recv_exact(sock, size)
    try:
        message = json.loads(payload.decode("utf-8"))
    except (UnicodeDecodeError, json.JSONDecodeError) as exc:
        raise ProtocolError(f"JSON 解码失败: {exc}") from exc
    if not isinstance(message, dict):
        raise ProtocolError("消息必须是 JSON object")
    return message


def parse_response(response: Dict[str, Any]) -> Any:
    """解析 RPC 响应，远端错误转换为异常（纯 Python 实现，20.4 起 Rust 短路已移除）。"""
    if response.get("ok") is True:
        return response.get("result")
    error = response.get("error") or {}
    raise DaemonRemoteError(
        str(error.get("code", "daemon_error")),
        str(error.get("message", "unknown daemon error")),
    )
