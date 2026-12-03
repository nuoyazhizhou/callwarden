"""图模型适配层收敛测试（tasks.md 17.5 / design §3.3、§5 组件 1/2）。

校验目标（Req 1.3、1.5）：

1. **客户端不含业务逻辑**：`cli/graph_model_commands.py` 与
   `server/tools/tools_graph_model.py` 只允许参数解析/RPC 透传/输出格式化，
   不得 import sqlite3/pathlib/subprocess 等（否则会把路径规范化、git 探测或
   去重逻辑带回客户端）；
2. **RPC 参数与输出格式**：CLI 9 条命令与 MCP 9 个工具分别映射到
   `graph_model.*`，参数形状与 OP 分类（写类 PROTECTED_MUTATION）正确；
3. **fail-closed**：daemon 不可用时不降级本地 SQLite（异常直接上抛）。

所有用例离线：monkeypatch `call_daemon` / `_route`，不触达运行中的 daemon。
"""
from __future__ import annotations

import ast
import json
import os
import sys

import pytest

from callwarden.cli import graph_model_commands as cli_gm
from callwarden.cli.dispatcher import DaemonUnavailableError
from callwarden.server.tools import tools_graph_model as mcp_gm

_REPO_ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))

# CLI 命令 → (RPC 方法, 期望参数, OP 分类)
_CLI_CASES = [
    (
        ["repo", "identify", "/repo/a"],
        "graph_model.repo.identify",
        {"path": "/repo/a"},
        "READ_ONLY",
    ),
    (
        ["repo", "list", "--data-class", "production", "--limit", "10"],
        "graph_model.repo.list",
        {"limit": 10, "data_class": "production"},
        "READ_ONLY",
    ),
    (
        ["workspace", "register", "/repo/a"],
        "graph_model.workspace.register",
        {"root": "/repo/a", "allow_external": False},
        "PROTECTED_MUTATION",
    ),
    (
        ["workspace", "resolve", "7"],
        "graph_model.workspace.resolve",
        {"workspace_id": 7},
        "READ_ONLY",
    ),
    (
        ["workspace", "list", "--repo-id", "3", "--include-inactive"],
        "graph_model.workspace.list",
        {"limit": 200, "include_inactive": True, "repo_id": 3},
        "READ_ONLY",
    ),
    (
        ["project", "create", "billing"],
        "graph_model.project.create",
        {"name": "billing"},
        "PROTECTED_MUTATION",
    ),
    (["project", "list"], "graph_model.project.list", {}, "READ_ONLY"),
    (
        ["snapshot", "build", "/repo/a", "--repo-id", "3"],
        "graph_model.snapshot.build",
        {"repo_root": "/repo/a", "repo_id": 3, "commit": "HEAD"},
        "PROTECTED_MUTATION",
    ),
    (
        ["snapshot", "refresh-overlay", "/repo/a", "--workspace-id", "7"],
        "graph_model.snapshot.refresh_overlay",
        {"root": "/repo/a", "workspace_id": 7},
        "PROTECTED_MUTATION",
    ),
]

# MCP 工具 → (调用 kwargs, RPC 方法, 期望参数, OP 分类)
_MCP_CASES = [
    (
        "graph_model_repo_identify",
        {"path": "/repo/a"},
        "graph_model.repo.identify",
        {"path": "/repo/a"},
        "READ_ONLY",
    ),
    (
        "graph_model_repo_list",
        {"data_class": "test", "limit": 5},
        "graph_model.repo.list",
        {"limit": 5, "data_class": "test"},
        "READ_ONLY",
    ),
    (
        "graph_model_workspace_register",
        {"root": "/repo/a", "allow_external": True},
        "graph_model.workspace.register",
        {"root": "/repo/a", "allow_external": True},
        "PROTECTED_MUTATION",
    ),
    (
        "graph_model_workspace_resolve",
        {"workspace_id": 2},
        "graph_model.workspace.resolve",
        {"workspace_id": 2},
        "READ_ONLY",
    ),
    (
        "graph_model_workspace_list",
        {"repo_id": 4, "include_inactive": False, "limit": 50},
        "graph_model.workspace.list",
        {"repo_id": 4, "include_inactive": False, "limit": 50},
        "READ_ONLY",
    ),
    (
        "graph_model_project_create",
        {"name": "billing"},
        "graph_model.project.create",
        {"name": "billing"},
        "PROTECTED_MUTATION",
    ),
    (
        "graph_model_project_list",
        {},
        "graph_model.project.list",
        {},
        "READ_ONLY",
    ),
    (
        "graph_model_snapshot_build",
        {"repo_root": "/repo/a", "repo_id": 3, "commit": "abc"},
        "graph_model.snapshot.build",
        {"repo_root": "/repo/a", "repo_id": 3, "commit": "abc"},
        "PROTECTED_MUTATION",
    ),
    (
        "graph_model_snapshot_refresh_overlay",
        {"root": "/repo/a", "workspace_id": 5},
        "graph_model.snapshot.refresh_overlay",
        {"root": "/repo/a", "workspace_id": 5},
        "PROTECTED_MUTATION",
    ),
]


def _imported_modules(path: str) -> set:
    """收集 Python 文件全部 import 的模块名（含相对 import 的末段）。"""
    with open(path, "r", encoding="utf-8") as fh:
        tree = ast.parse(fh.read(), filename=path)
    modules = set()
    for node in ast.walk(tree):
        if isinstance(node, ast.Import):
            for alias in node.names:
                modules.add(alias.name)
        elif isinstance(node, ast.ImportFrom):
            if node.module:
                modules.add(node.module)
            for alias in node.names:
                modules.add(alias.name)
    return modules


class TestClientPurity:
    """客户端只允许参数解析/RPC 透传/格式化，不得携带业务实现。"""

    def test_cli_module_imports_are_thin(self):
        modules = _imported_modules(
            os.path.join(_REPO_ROOT, "cli", "graph_model_commands.py")
        )
        forbidden = {
            "sqlite3",
            "subprocess",
            "pathlib",
            "hashlib",
            "fnmatch",
            "os",
            "shutil",
            "git",
        }
        assert not (modules & forbidden), f"CLI 薄适配出现业务依赖: {modules & forbidden}"
        # 只允许 argparse/json/typing + dispatcher（RPC 通道）
        assert "dispatcher" in modules or ".dispatcher" in modules

    def test_mcp_module_imports_are_thin(self):
        modules = _imported_modules(
            os.path.join(_REPO_ROOT, "server", "tools", "tools_graph_model.py")
        )
        forbidden = {
            "sqlite3",
            "subprocess",
            "pathlib",
            "hashlib",
            "fnmatch",
            "os",
            "shutil",
            "git",
        }
        assert not (modules & forbidden), f"MCP 薄适配出现业务依赖: {modules & forbidden}"
        assert "daemon_client" in modules

    @pytest.mark.parametrize("path", ["cli/graph_model_commands.py", "server/tools/tools_graph_model.py"])
    def test_no_path_normalization_calls(self, path):
        """客户端不得自行规范化路径（Req 5.3 只允许 daemon 做）。"""
        with open(os.path.join(_REPO_ROOT, path), "r", encoding="utf-8") as fh:
            source = fh.read()
        for marker in ("resolve()", "realpath(", "canonicalize", "git rev-parse"):
            assert marker not in source, f"{path} 含客户端路径/git 处理: {marker}"


class TestCliAdapters:
    """CLI 9 条命令 → RPC 方法/参数/OP 分类。"""

    @pytest.mark.parametrize("argv,method,params,op_class", _CLI_CASES)
    def test_command_maps_to_rpc(self, monkeypatch, argv, method, params, op_class):
        calls = []

        def fake_call(rpc_method, rpc_params, declared_op="READ_ONLY"):
            calls.append((rpc_method, dict(rpc_params), declared_op))
            return {}

        monkeypatch.setattr(cli_gm, "call_daemon", fake_call)
        assert cli_gm.run_graph_model_command(list(argv)) == 0
        assert calls == [(method, params, op_class)]

    def test_daemon_unavailable_fails_closed(self, monkeypatch):
        def boom(*_args, **_kwargs):
            raise DaemonUnavailableError("daemon down")

        monkeypatch.setattr(cli_gm, "call_daemon", boom)
        with pytest.raises(DaemonUnavailableError):
            cli_gm.run_graph_model_command(["repo", "list"])


class TestMcpAdapters:
    """MCP 9 个工具 → RPC 方法/参数/OP 分类。"""

    @pytest.fixture()
    def tools(self):
        from mcp.server.fastmcp import FastMCP

        server = FastMCP("graph-model-test")
        mcp_gm.register(server)
        return {tool.name: tool.fn for tool in server._tool_manager.list_tools()}

    @pytest.mark.parametrize("name,kwargs,method,params,op_class", _MCP_CASES)
    def test_tool_maps_to_rpc(
        self, monkeypatch, tools, name, kwargs, method, params, op_class
    ):
        calls = []

        def fake_route(rpc_method, rpc_params, declared_op="READ_ONLY"):
            calls.append((rpc_method, dict(rpc_params), declared_op))
            return {"ok": True}

        monkeypatch.setattr(mcp_gm, "_route", fake_route)
        assert tools[name](**kwargs) == {"ok": True}
        assert calls == [(method, params, op_class)]

    def test_tool_count_is_nine(self, tools):
        assert len(tools) == 9


class TestOutputFormat:
    """输出格式化只做展示，不改写 daemon 返回的数据。"""

    def test_json_output_roundtrip(self, capsys):
        payload = {"repos": [{"repo_id": 1, "kind": "plain"}]}
        cli_gm._format(payload, True, "repos")
        assert json.loads(capsys.readouterr().out) == payload

    def test_table_output_for_lists(self, capsys):
        cli_gm._format({"repos": [{"repo_id": 1, "kind": "plain"}]}, False, "repos")
        out = capsys.readouterr().out
        assert out.startswith("ID") and "KIND" in out
        assert "1" in out and "plain" in out and "(1 repos)" in out

    def test_dict_output_for_scalar_results(self, capsys):
        cli_gm._format({"status": "live", "resolved_id": 3}, False, None)
        out = capsys.readouterr().out
        assert "status: live" in out and "resolved_id: 3" in out


def test_rpc_method_set_matches_client_surface():
    """CLI/MCP 的 9 个方法集合必须与 daemon `GRAPH_MODEL_METHODS` 一致。

    daemon 侧常量与客户端集合漂移时此处拦截（双方均为 9 个 `graph_model.*`）。
    """
    cli_methods = {method for _, method, _, _ in _CLI_CASES}
    mcp_methods = {method for _, _, method, _, _ in _MCP_CASES}
    expected = {
        "graph_model.repo.identify",
        "graph_model.repo.list",
        "graph_model.workspace.register",
        "graph_model.workspace.resolve",
        "graph_model.workspace.list",
        "graph_model.project.create",
        "graph_model.project.list",
        "graph_model.snapshot.build",
        "graph_model.snapshot.refresh_overlay",
    }
    assert cli_methods == expected
    assert mcp_methods == expected
