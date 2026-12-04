"""阶段 3 执行入口适配层收敛测试（tasks.md 18-remediation-A）。

校验目标（Req 1.3、1.5、15.5、15.9）：

1. **薄壳纯度**：`cli/graph_model_commands.py` 只做参数解析/RPC 透传/输出格式化，
   不得 import sqlite3/pathlib/subprocess 等，也不得在客户端做路径规范化；
2. **CLI → RPC 映射**：`cw graph-model migration.*` 六条命令映射到
   `graph_model.migration.*`，参数形状与 OP 分类正确（写类 PROTECTED_MUTATION）；
3. **daemon 接线一致**：Rust 方法常量、`dispatch.rs` 独立 match 臂与
   `PROTECTED_MUTATION_METHODS` 三处必须同时覆盖同一方法集（防漂移）。

所有用例离线：monkeypatch `call_daemon`，不触达运行中的 daemon。
"""
from __future__ import annotations

import ast
import os
import re

import pytest

from callwarden.cli import graph_model_commands as cli_gm
from callwarden.cli.dispatcher import DaemonUnavailableError

_REPO_ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
_MIGRATION_HANDLER = os.path.join(
    _REPO_ROOT, "rust_ext", "src", "daemon", "handlers", "graph_model_migration.rs"
)
_DISPATCH_RS = os.path.join(_REPO_ROOT, "rust_ext", "src", "daemon", "dispatch.rs")

# CLI 命令 → (RPC 方法, 期望参数, OP 分类)
_CLI_CASES = [
    (
        ["migration", "status", "--legacy", "L.db", "--graph", "G.db"],
        "graph_model.migration.status",
        {"legacy_path": "L.db", "graph_path": "G.db"},
        "READ_ONLY",
    ),
    (
        [
            "migration", "plan", "--legacy", "L.db", "--graph", "G.db",
            "--governance", "V.db", "--tolerance", "0.02",
        ],
        "graph_model.migration.plan",
        {
            "legacy_path": "L.db",
            "graph_path": "G.db",
            "governance_path": "V.db",
            "tolerance": 0.02,
        },
        "READ_ONLY",
    ),
    (
        ["migration", "execute", "--legacy", "L.db", "--graph", "G.db"],
        "graph_model.migration.execute",
        {"legacy_path": "L.db", "graph_path": "G.db"},
        "PROTECTED_MUTATION",
    ),
    (
        ["migration", "migrate", "--legacy", "L.db", "--graph", "G.db"],
        "graph_model.migration.execute",
        {"legacy_path": "L.db", "graph_path": "G.db"},
        "PROTECTED_MUTATION",
    ),
    (
        [
            "migration", "compare", "--legacy", "L.db", "--graph", "G.db",
            "--governance", "V.db",
        ],
        "graph_model.migration.compare",
        {"legacy_path": "L.db", "graph_path": "G.db", "governance_path": "V.db"},
        "READ_ONLY",
    ),
    (
        [
            "reindex-compare", "--legacy", "L.db", "--graph", "G.db",
            "--governance", "V.db",
        ],
        "graph_model.migration.compare",
        {"legacy_path": "L.db", "graph_path": "G.db", "governance_path": "V.db"},
        "READ_ONLY",
    ),
    (
        ["migration", "switch", "--config", "daemon.json", "--graph", "G.db"],
        "graph_model.migration.switch",
        {"config_path": "daemon.json", "graph_path": "G.db"},
        "PROTECTED_MUTATION",
    ),
    (
        ["migration", "rollback", "--config", "daemon.json"],
        "graph_model.migration.rollback",
        {"config_path": "daemon.json"},
        "PROTECTED_MUTATION",
    ),
]

_WRITE_METHODS = {
    "graph_model.migration.execute",
    "graph_model.migration.switch",
    "graph_model.migration.rollback",
}


def _read(path: str) -> str:
    with open(path, "r", encoding="utf-8") as fh:
        return fh.read()


def _imported_modules(path: str) -> set:
    """收集 Python 文件全部 import 的模块名（含相对 import 的末段）。"""
    tree = ast.parse(_read(path), filename=path)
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


def _rust_methods() -> set:
    """从 daemon 处理器常量提取 `graph_model.migration.*` 方法集。"""
    source = _read(_MIGRATION_HANDLER)
    block = source.split("pub const GRAPH_MODEL_MIGRATION_METHODS", 1)[1].split("];", 1)[0]
    return set(re.findall(r'"(graph_model\.migration\.[a-z_]+)"', block))


class TestClientPurity:
    """CLI 仍是薄适配：只允许参数解析/RPC 透传/格式化。"""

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
        assert "dispatcher" in modules

    def test_no_client_side_path_normalization(self):
        source = _read(os.path.join(_REPO_ROOT, "cli", "graph_model_commands.py"))
        for marker in ("resolve()", "realpath(", "canonicalize", "git rev-parse"):
            assert marker not in source, f"CLI 含客户端路径/git 处理: {marker}"


class TestCliMigrationAdapters:
    """六条 migration 命令（含别名/顶层快捷）→ RPC 方法/参数/OP 分类。"""

    @pytest.mark.parametrize("argv,method,params,op_class", _CLI_CASES)
    def test_command_maps_to_rpc(self, monkeypatch, argv, method, params, op_class):
        calls = []

        def fake_call(rpc_method, rpc_params, declared_op="READ_ONLY"):
            calls.append((rpc_method, dict(rpc_params), declared_op))
            return {}

        monkeypatch.setattr(cli_gm, "call_daemon", fake_call)
        assert cli_gm.run_graph_model_command(list(argv)) == 0
        assert calls == [(method, params, op_class)]

    def test_top_level_shortcut_reaches_migration_group(self, monkeypatch):
        calls = []

        def fake_call(rpc_method, rpc_params, declared_op="READ_ONLY"):
            calls.append((rpc_method, dict(rpc_params), declared_op))
            return {}

        monkeypatch.setattr(cli_gm, "call_daemon", fake_call)
        assert cli_gm.run_graph_model_command(
            ["migrate", "--legacy", "L.db", "--graph", "G.db"]
        ) == 0
        assert calls == [
            (
                "graph_model.migration.execute",
                {"legacy_path": "L.db", "graph_path": "G.db"},
                "PROTECTED_MUTATION",
            )
        ]

    def test_daemon_unavailable_fails_closed(self, monkeypatch):
        def boom(*_args, **_kwargs):
            raise DaemonUnavailableError("daemon down")

        monkeypatch.setattr(cli_gm, "call_daemon", boom)
        with pytest.raises(DaemonUnavailableError):
            cli_gm.run_graph_model_command(
                ["migration", "status", "--legacy", "L.db", "--graph", "G.db"]
            )


class TestDaemonWiringConsistency:
    """daemon 方法常量 / dispatch 臂 / Protected_Mutation 三处同集（防漂移）。"""

    def test_cli_and_daemon_method_sets_match(self):
        cli_methods = {method for _, method, _, _ in _CLI_CASES}
        assert _rust_methods() == cli_methods

    def test_every_method_has_its_own_dispatch_arm(self):
        source = _read(_DISPATCH_RS)
        for method in sorted(_rust_methods()):
            assert re.search(rf'"{re.escape(method)}"\s*=>', source), (
                f"dispatch.rs 缺少独立 match 臂: {method}"
            )

    def test_write_methods_are_protected_mutations(self):
        source = _read(_DISPATCH_RS)
        block = source.split("pub const PROTECTED_MUTATION_METHODS", 1)[1].split("];", 1)[0]
        registered = set(re.findall(r'"(graph_model\.migration\.[a-z_]+)"', block))
        assert registered == _WRITE_METHODS

    def test_handler_delegates_to_existing_services(self):
        """处理器必须复用 16.1/16.2/16.3 既有函数，不得内联算法。"""
        source = _read(_MIGRATION_HANDLER)
        for symbol in (
            "migrate_h_layer_from_paths",
            "compare_h_layer_counts",
            "compare_from_paths",
            "switch_stage3_config_file",
            "rollback_stage3_config_file",
        ):
            assert symbol in source, f"处理器未委托既有服务: {symbol}"
        # 只读旧库必须显式 READ_ONLY（不得隐式创建/写旧库）
        assert "SQLITE_OPEN_READ_ONLY" in source
