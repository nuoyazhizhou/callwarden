"""ADR 图模型 MCP 薄适配（tasks.md 17.3 / design §5 组件 1/2）。

职责边界（Req 1.3、1.5）：每个工具只做 **参数透传 → daemon RPC 调用**，不含
路径规范化、去重、忽略规则等业务逻辑；业务全部在 daemon
`graph_model.*` RPC（tasks.md 17.1）。daemon 不可用时 `_route` fail-closed
抛 `DaemonUnavailableError`，不降级本地 SQLite。

工具面（9 个，与 RPC 一一对应）：

- `graph_model_repo_identify` → `graph_model.repo.identify`（只读）
- `graph_model_repo_list` → `graph_model.repo.list`（只读）
- `graph_model_workspace_register` → `graph_model.workspace.register`（写）
- `graph_model_workspace_resolve` → `graph_model.workspace.resolve`（只读）
- `graph_model_workspace_list` → `graph_model.workspace.list`（只读）
- `graph_model_project_create` → `graph_model.project.create`（写）
- `graph_model_project_list` → `graph_model.project.list`（只读）
- `graph_model_snapshot_build` → `graph_model.snapshot.build`（写）
- `graph_model_snapshot_refresh_overlay` → `graph_model.snapshot.refresh_overlay`（写）
"""

from typing import Any, Dict, Optional

from mcp.server.fastmcp import FastMCP

from ..daemon_client import route_rpc as _route

_READ = "READ_ONLY"
_WRITE = "PROTECTED_MUTATION"


def register(mcp: FastMCP) -> None:
    """把图模型工具注册到 FastMCP 实例（由 server/tools/__init__ 统一调用）。"""

    @mcp.tool()
    def graph_model_repo_identify(path: str) -> Dict[str, Any]:
        """识别路径所属 repo 身份（git/plain、identity_key、HEAD 等）。

        路径规范化由 daemon 完成（Req 5.3），本工具只透传。
        """
        return _route("graph_model.repo.identify", {"path": path}, _READ)

    @mcp.tool()
    def graph_model_repo_list(
        data_class: Optional[str] = None, limit: int = 200
    ) -> Dict[str, Any]:
        """列出已登记 repos，可按 data_class（production/test）过滤。"""
        params: Dict[str, Any] = {"limit": limit}
        if data_class:
            params["data_class"] = data_class
        return _route("graph_model.repo.list", params, _READ)

    @mcp.tool()
    def graph_model_workspace_register(
        root: str, allow_external: bool = False
    ) -> Dict[str, Any]:
        """注册或幂等刷新 workspace view（repo + workspace upsert 由 daemon 负责）。"""
        return _route(
            "graph_model.workspace.register",
            {"root": root, "allow_external": bool(allow_external)},
            _WRITE,
        )

    @mcp.tool()
    def graph_model_workspace_resolve(workspace_id: int) -> Dict[str, Any]:
        """解析 workspace 别名/tombstone，返回 resolved_id 与状态。"""
        return _route(
            "graph_model.workspace.resolve", {"workspace_id": workspace_id}, _READ
        )

    @mcp.tool()
    def graph_model_workspace_list(
        repo_id: Optional[int] = None,
        include_inactive: bool = False,
        limit: int = 200,
    ) -> Dict[str, Any]:
        """列出 workspace view，可按 repo 过滤并选择是否包含失效项。"""
        params: Dict[str, Any] = {
            "include_inactive": bool(include_inactive),
            "limit": limit,
        }
        if repo_id is not None:
            params["repo_id"] = repo_id
        return _route("graph_model.workspace.list", params, _READ)

    @mcp.tool()
    def graph_model_project_create(name: str) -> Dict[str, Any]:
        """按名称幂等创建 project（同 name 返回既有 project）。"""
        return _route("graph_model.project.create", {"name": name}, _WRITE)

    @mcp.tool()
    def graph_model_project_list() -> Dict[str, Any]:
        """列出全部 projects。"""
        return _route("graph_model.project.list", {}, _READ)

    @mcp.tool()
    def graph_model_snapshot_build(
        repo_root: str, repo_id: int, commit: str = "HEAD"
    ) -> Dict[str, Any]:
        """构建 repo snapshot 写入 graph.db（忽略规则与 blob 复用由 daemon 负责）。"""
        return _route(
            "graph_model.snapshot.build",
            {"repo_root": repo_root, "repo_id": repo_id, "commit": commit},
            _WRITE,
        )

    @mcp.tool()
    def graph_model_snapshot_refresh_overlay(
        root: str, workspace_id: int
    ) -> Dict[str, Any]:
        """刷新 workspace overlay（未提交/未跟踪改动视图）。"""
        return _route(
            "graph_model.snapshot.refresh_overlay",
            {"root": root, "workspace_id": workspace_id},
            _WRITE,
        )
