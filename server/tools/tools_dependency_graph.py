"""P2 依赖图与环检测工具（Req 9.1-9.10）

拆分自 server/mcp_server.py（5138-5328 行区间），由 register(mcp) 注册。

H4B-E（T-1786590214634-9e740cdc-h4b-unsupported-error）：governance/unsupported/error cutover
- dispatch.rs 无任何 p2.* RPC 分支（DaemonStateExt 默认 method_not_found）。
  本模块 10 个工具曾存在 `_call_daemon_rpc("p2.xxx", ...)` 伪路由，指向不存在的
  RPC——HTTP 模式必抛 method_not_found，违反 fail-closed 契约，已全部移除。
- 本模块工具在 HTTP 模式下 fail-closed：经 _http_unsupported() 返回结构化
  unsupported 错误，不直连本地 SQLite（不构造 CodeGraphDB，无 SQLite fallback）；
  非 HTTP（legacy）模式保持本地 get_db() 执行，公开方法语义不变。
"""

# P2: 依赖图与环检测工具（Req 9.1-9.10, 13.7-13.8）

from typing import Any, Dict, List, Optional

from .._mcp_common import get_db  # noqa: F401 —— re-export facade：测试与 legacy HTTP 路径经本模块访问（lint 第三批曾误删）

from mcp.server.fastmcp import FastMCP


from ..daemon_client import route_rpc as _route

from ...i18n import t


def register(mcp: FastMCP) -> None:
    @mcp.tool()
    def import_envelope_dependencies(
        workspace_id: int,
        task_id: str,
        contract_id: str,
        contract_revision: int,
        dependencies: list,
    ) -> dict:
        """从 Envelope 导入四类依赖声明（Req 9.1）。

        依赖类型：requires_existing / requires_artifact /
        provides_interface / requires_interface。

        Args:
            workspace_id: 工作区 ID
            task_id: 声明依赖的任务 ID
            contract_id: 契约 ID
            contract_revision: 契约 revision
            dependencies: 依赖列表，每项含 dependency_type/target_ref/target_task_id/is_informational

        Returns:
            {"imported": int, "skipped": int, "errors": list}
        """
        _res = _route('task.job_submit', {**{"workspace_id": workspace_id, "task_id": task_id, "contract_id": contract_id, "contract_revision": contract_revision, "dependencies": dependencies}, "job_type": "envelope_deps", "sync": True}, 'PROTECTED_MUTATION')
        return _res.get("result") if isinstance(_res, dict) and "result" in _res else _res

    @mcp.tool()
    def record_artifact_identity(
        workspace_id: int,
        task_id: str,
        contract_id: str,
        contract_revision: int,
        artifact_id: str,
        artifact_type: str,
        artifact_ref: str,
        artifact_hash: str = "",
        workspace_snapshot_id: str = "",
    ) -> dict:
        """记录 artifact identity（provider 产出 artifact 时调用，Req 9.3）。

        FIX(全量测试深度轮,2026-09-30):daemon admin.record_artifact_identity 契约
        要求 artifact_id(require_str_param),此前工具壳未声明/未转发,daemon 报
        "缺少字段: artifact_id"。补 artifact_id 参数并转发。

        Args:
            artifact_id: artifact 唯一标识
            artifact_type: file/symbol/resource
            artifact_ref: 文件路径或符号限定名
            artifact_hash: artifact 内容摘要（sha256:...），非空时 freshness=fresh
            workspace_snapshot_id: 产出时绑定的工作区快照

        Returns:
            记录结果（artifact_id / produced_at 等）
        """
        return _route('admin.record_artifact_identity', {"workspace_id": workspace_id, "task_id": task_id, "contract_id": contract_id, "contract_revision": contract_revision, "artifact_id": artifact_id, "artifact_type": artifact_type, "artifact_ref": artifact_ref, "artifact_hash": artifact_hash, "workspace_snapshot_id": workspace_snapshot_id}, 'GOVERNANCE_WRITE')

    @mcp.tool()
    def get_artifact_freshness(
        workspace_id: int,
        task_id: str,
        artifact_ref: str = "",
    ) -> Optional[dict]:
        """查询 artifact freshness 状态（Req 9.3，Gate 判定用）。

        Returns:
            {"artifact_id", "freshness_status", "artifact_hash", "produced_at"} 或 None
        """
        return _route('get_artifact_freshness', {"workspace_id": workspace_id, "task_id": task_id, "artifact_ref": artifact_ref}, 'READ_ONLY')

    @mcp.tool()
    def publish_interface(
        workspace_id: int,
        task_id: str,
        contract_id: str,
        contract_revision: int,
        interface_name: str,
        version: str,
        interface_hash: str = "",
    ) -> dict:
        """发布 interface identity（provider 声明 provides_interface，Req 9.4）。

        Returns:
            发布结果（ok / interface_id / interface_name / version）
        """
        return _route('admin.publish_interface', {"workspace_id": workspace_id, "task_id": task_id, "contract_id": contract_id, "contract_revision": contract_revision, "interface_name": interface_name, "version": version, "interface_hash": interface_hash}, 'PROTECTED_MUTATION')

    @mcp.tool()
    def get_interface_providers(
        workspace_id: int,
        interface_name: str,
        version: str = "",
    ) -> list:
        """查询匹配的 interface provider 列表（Req 9.5, 9.9）。

        Returns:
            provider 列表，每项含 interface_id/provider_task_id/version/hash
        """
        return _route('get_interface_providers', {"workspace_id": workspace_id, "interface_name": interface_name, "version": version}, 'READ_ONLY')

    @mcp.tool()
    def select_interface_provider(
        workspace_id: int,
        consumer_task_id: str,
        contract_id: str,
        contract_revision: int,
        interface_name: str,
        selected_provider_task_id: str,
    ) -> dict:
        """记录 Planner 的显式 provider 选择（Req 9.9）。

        Returns:
            {"success": bool, "error": str}
        """
        return _route('admin.select_interface_provider', {"workspace_id": workspace_id, "consumer_task_id": consumer_task_id, "contract_id": contract_id, "contract_revision": contract_revision, "interface_name": interface_name, "selected_provider_task_id": selected_provider_task_id}, 'PROTECTED_MUTATION')

    @mcp.tool()
    def build_hard_dependency_edges(
        workspace_id: int,
        contract_id: str,
        contract_revision: int,
    ) -> dict:
        """为指定契约 revision 构建硬依赖图边（Req 9.6）。

        边方向 provider→consumer，去重后用于环检测。

        Returns:
            {"edges_built": int, "edges_skipped": int}
        """
        _res = _route('task.job_submit', {**{"workspace_id": workspace_id, "contract_id": contract_id, "contract_revision": contract_revision}, "job_type": "hard_dep_edges", "sync": True}, 'PROTECTED_MUTATION')
        return _res.get("result") if isinstance(_res, dict) and "result" in _res else _res

    @mcp.tool()
    def detect_dependency_cycle(workspace_id: int) -> dict:
        """检测【契约硬依赖图】中的环，返回最小 cycle path（Req 9.7）。

        作用对象是**契约/模块之间的硬依赖关系**（task_dependencies 硬依赖边），
        参数是 workspace_id。若要检测**函数之间的调用环**，请用 detect_call_cycles
        （参数是 max_depth）。只做无环校验和诊断，不提供自动排程/assignment/抢占
        （Req 9.10）。

        Returns:
            {"has_cycle": bool, "cycle_path": list}
        """
        return _route('detect_cycle', {"workspace_id": workspace_id}, 'READ_ONLY')

    @mcp.tool()
    def validate_revision_dependencies(
        workspace_id: int,
        contract_id: str,
        contract_revision: int,
    ) -> dict:
        """验证指定 Revision 的依赖完整性（Req 9.7, 9.9）。

        验证内容：硬依赖图无环 + 多 provider 有显式选择。
        revision 有环时原子拒绝。

        Returns:
            {"valid": bool, "errors": list, "cycle_path": list}
        """
        return _route('validate_revision_dependencies', {"workspace_id": workspace_id, "contract_id": contract_id, "contract_revision": contract_revision}, 'READ_ONLY')

    @mcp.tool()
    def get_dependency_edges(
        workspace_id: int,
        task_id: str = "",
    ) -> list:
        """查询硬依赖图边（Req 9.6，诊断用）。

        Args:
            task_id: 可选，按任务 ID 过滤（provider 或 consumer 匹配）

        Returns:
            依赖边列表，每项含 provider_task_id/consumer_task_id/edge_type/source_type/is_hard
        """
        return _route('get_dependency_edges', {"workspace_id": workspace_id, "task_id": task_id}, 'READ_ONLY')


# 依赖图组只读白名单：P0-COMPAT-v3 起清空，空常量保留供退役断言
# 引用（tests/test_mcp_compat_tools_*_http_rpc.py 断言 == {}）。
# 退役 handler、_bind_readonly_db、_P2_COMPAT_SCOPE 与 compat_registry
# 旧 import 已于 T-1796110768178-3a8e23cc（20.6-C2 本地模式退役）删除。
_P2_READ_ONLY_METHODS: Dict[str, Any] = {}


def _p2_detect_cycle_on_edges(graph: Dict[str, List[str]]) -> Dict[str, Any]:
    """在内存边集合上做环检测（复刻 db 层 detect_cycle 的 DFS 三色 + BFS 语义）。"""
    if not graph:
        return {"has_cycle": False, "cycle_path": [], "checked_nodes": 0}

    WHITE, GRAY, BLACK = 0, 1, 2
    color: Dict[str, int] = {}
    has_cycle = False
    cycle_start_node = None

    def dfs_has_cycle(node: str) -> bool:
        nonlocal has_cycle, cycle_start_node
        color[node] = GRAY
        for neighbor in graph.get(node, []):
            if color.get(neighbor, WHITE) == GRAY:
                has_cycle = True
                cycle_start_node = neighbor
                return True
            if color.get(neighbor, WHITE) == WHITE:
                if dfs_has_cycle(neighbor):
                    return True
        color[node] = BLACK
        return False

    for node in graph:
        if color.get(node, WHITE) == WHITE:
            if dfs_has_cycle(node):
                break

    if not has_cycle or cycle_start_node is None:
        return {"has_cycle": False, "cycle_path": [], "checked_nodes": len(graph)}
    cycle_path = _p2_find_shortest_cycle(graph, cycle_start_node)
    return {"has_cycle": True, "cycle_path": cycle_path, "checked_nodes": len(graph)}


def _p2_find_cycle_dfs(graph: Dict[str, List[str]], start: str) -> List[str]:
    """DFS 找从 start 出发的 cycle path（复刻 db 层 _find_cycle_dfs）。"""
    path: List[str] = []
    visited = set()

    def dfs(node: str) -> List[str]:
        path.append(node)
        visited.add(node)
        for neighbor in graph.get(node, []):
            if neighbor == start and len(path) >= 1:
                return path + [start]
            if neighbor not in visited:
                result = dfs(neighbor)
                if result:
                    return result
        path.pop()
        return []

    return dfs(start)


def _p2_find_shortest_cycle(graph: Dict[str, List[str]], start: str) -> List[str]:
    """BFS 找从 start 出发回到 start 的最短 cycle path（复刻 db 层 _find_shortest_cycle）。"""
    from collections import deque

    queue = deque()
    queue.append((start, [start]))
    visited = {start}
    while queue:
        node, path = queue.popleft()
        for neighbor in graph.get(node, []):
            if neighbor == start and len(path) >= 1:
                return path + [start]
            if neighbor not in visited:
                visited.add(neighbor)
                queue.append((neighbor, path + [neighbor]))
    # BFS 未找到：回退 DFS 找任意 cycle path（与 db 层一致）
    return _p2_find_cycle_dfs(graph, start)
