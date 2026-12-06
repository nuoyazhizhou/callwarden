"""MCP 服务器公共依赖（daemon client 与受限配置读取），供 mcp_server.py 与 server/tools/* 复用

T03（cw-rust-client-convergence）：Python 层收敛为纯 client 薄壳。
- 业务查询/写入全部经 daemon RPC（route_rpc），无本地 CodeGraphDB 门面。
- `_call_daemon_rpc` 增强 fail-closed：daemon 不可用抛 DaemonUnavailableError，
  绝不回退本地 SQLite/CodeGraphDB。

20.6-C4（T-1796110768178-3a8e23cc）：`get_db()` 本地 DB 单例门面已删除
（全仓零调用，仅测试 patch 断言使用）；db/ 按路线 B 保留为仅测试支持层，
生产侧零 db 导入由 `tests/convergence/test_db_retire_prod_purity.py` 锁定。
"""
from __future__ import annotations

import os
from typing import Any, Dict, Optional

from ..i18n import t


def _get_daemon_client():
    """获取 DaemonClient 单例（Phase 4.8: 高频查询走 daemon client）。

    延迟导入避免循环依赖。
    """
    from callwarden.server.daemon_client import get_daemon_client
    return get_daemon_client()


def _call_daemon_rpc(method: str, params: Optional[Dict[str, Any]] = None) -> Any:
    """通过 daemon client 发起 RPC 调用（T03：统一 fail-closed）。

    任何模式下 daemon 不可用都抛 DaemonUnavailableError，绝不回退本地
    SQLite/CodeGraphDB（设计 §8.3 fail-closed 语义）。
    """
    from callwarden.server.daemon_client import get_daemon_client, DaemonUnavailableError
    from callwarden.config import E_HTTP_DAEMON_UNAVAILABLE
    client = get_daemon_client()
    try:
        if getattr(client, "is_http_client", False) and hasattr(
            client, "call_with_autostart"
        ):
            # HTTP 单轨：运行期调用走自愈（stale/missing manifest 映射为
            # daemon 不可用 → ensure/spawn_http_daemon），避免 MCP server
            # 长驻进程中缓存死端口后报 E_HTTP_DAEMON_UNAVAILABLE 直接退出。
            return client.call_with_autostart(method, params or {})
        call = getattr(client, "call", None) or getattr(client, "_rpc", None).call
        return call(method, params or {})
    except DaemonUnavailableError:
        raise
    except Exception as exc:
        raise DaemonUnavailableError(
            t(
                "mcp.messages.daemon_rpc_failed",
                code=E_HTTP_DAEMON_UNAVAILABLE,
                method=method,
                error=str(exc),
            )
        ) from exc


def _resolve_mcp_project_root() -> str:
    """解析本 MCP server 实例所属的**项目根**（多项目共用 daemon 时的归属锚点）。

    优先级：
    1. ``CALLWARDEN_WORKSPACE`` 环境变量（项目级 MCP 配置由 install-agent 写入，
       宿主 cwd 不可靠时仍能锚定项目）；
    2. 从进程 cwd 向上探测项目根（cursor/trae 等项目级启动的常见形态）；
    3. ``config.PROJECT_ROOT``——仅作为零配置单项目用户的最后兜底。

    本函数只负责"我是哪个项目"，不解析 workspace 数字 ID；ID 一律由
    ``resolve_workspace_pair_from_daemon`` 以该根为输入向 daemon 权威解析。
    """
    from callwarden.config import PROJECT_ROOT, detect_project_root

    env_root = os.environ.get("CALLWARDEN_WORKSPACE", "").strip()
    if env_root:
        return os.path.abspath(env_root)
    detected = detect_project_root(os.getcwd())
    if detected:
        return os.path.abspath(detected)
    return os.path.abspath(PROJECT_ROOT)


def _get_db_path_for_daemon() -> str:
    """经 daemon RPC 获取权威任务库路径（SRV-001：Python authority → Rust daemon）。

    收敛架构下 Python 不再本地计算 SQLite 路径；改经 daemon RPC
    `mcp.common.get_db_path_for_daemon` 取 daemon 权威任务库路径（fail-closed）。

    任何模式下 daemon 不可用都抛 DaemonUnavailableError，绝不回退本地
    SQLite/CodeGraphDB（设计 §8.3 fail-closed 语义）。
    """
    result = _call_daemon_rpc("mcp.common.get_db_path_for_daemon", {})
    if isinstance(result, dict):
        return result.get("db_path", "")
    return result or ""
