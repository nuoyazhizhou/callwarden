"""阶段 2 治理库 bootstrap 适配层收敛测试（stage3-checkpoint-G5 整改）。

校验目标（Req 1.3、1.5、15.12、16.5、17.1、17.12）：

1. **薄壳纯度**：`cli/graph_model_commands.py` 仍只做参数解析/RPC 透传/输出格式化，
   不得在客户端做 schema 引导、路径规范化或 SQLite 访问；
2. **CLI → RPC 映射**：`cw graph-model migration governance.*` 三条命令映射到
   `graph_model.migration.governance.*`，参数形状与 OP 分类正确
   （仅 execute 为 PROTECTED_MUTATION）；
3. **确认门**：execute 必须强制 `--confirmed-by` / `--note`（Req 17.12），
   缺失时 argparse 直接拒绝；
4. **daemon 接线一致**：Rust 方法常量、`dispatch.rs` 独立 match 臂与
   `PROTECTED_MUTATION_METHODS` 三处必须同时覆盖同一方法集（防漂移）；
5. **处理器委托**：不得内联 split/合并/校验算法，必须复用 `migration::cli`
   既有编排函数。

所有用例离线：monkeypatch `call_daemon`，不触达运行中的 daemon。
"""
from __future__ import annotations

import ast
import os
import re

import pytest

from callwarden.cli import graph_model_commands as cli_gm
from callwarden.cli.dispatcher import DaemonUnavailableError

_REPO_ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
_GOVERNANCE_HANDLER = os.path.join(
    _REPO_ROOT, "rust_ext", "src", "daemon", "handlers", "governance_migration.rs"
)
_DISPATCH_RS = os.path.join(_REPO_ROOT, "rust_ext", "src", "daemon", "dispatch.rs")
_CLI_PY = os.path.join(_REPO_ROOT, "cli", "graph_model_commands.py")

# CLI 命令 → (RPC 方法, 期望参数, OP 分类)
_CLI_CASES = [
    (
        [
            "migration", "governance", "status",
            "--legacy", "L.db", "--governance", "V.db",
        ],
        "graph_model.migration.governance.status",
        {"legacy_path": "L.db", "governance_path": "V.db"},
        "READ_ONLY",
    ),
    (
        [
            "migration", "governance", "plan",
            "--legacy", "L.db", "--registry", "R.db",
            "--governance", "V.db", "--b2", "B.db",
        ],
        "graph_model.migration.governance.plan",
        {
            "legacy_path": "L.db",
            "governance_path": "V.db",
            "registry_path": "R.db",
            "b2_path": "B.db",
        },
        "READ_ONLY",
    ),
    (
        [
            "migration", "governance", "execute",
            "--legacy", "L.db", "--registry", "R.db",
            "--governance", "V.db",
            "--confirmed-by", "user", "--note", "按呈现计划执行",
        ],
        "graph_model.migration.governance.execute",
        {
            "legacy_path": "L.db",
            "governance_path": "V.db",
            "registry_path": "R.db",
            "confirmed_by": "user",
            "note": "按呈现计划执行",
        },
        "PROTECTED_MUTATION",
    ),
]

_WRITE_METHODS = {"graph_model.migration.governance.execute"}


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


def _rust_governance_methods() -> set:
    """从 daemon 处理器常量提取 `graph_model.migration.governance.*` 方法集。"""
    source = _read(_GOVERNANCE_HANDLER)
    block = source.split("pub const GOVERNANCE_MIGRATION_METHODS", 1)[1].split("];", 1)[0]
    return set(re.findall(r'"(graph_model\.migration\.governance\.[a-z_]+)"', block))


class TestClientPurity:
    """CLI 仍是薄适配：只允许参数解析/RPC 透传/格式化。"""

    def test_cli_module_imports_are_thin(self):
        modules = _imported_modules(_CLI_PY)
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

    def test_no_client_side_schema_bootstrap(self):
        source = _read(_CLI_PY)
        for marker in (
            "CREATE TABLE",
            "create_governance_schema",
            "split_governance",
            "resolve()",
            "realpath(",
        ):
            assert marker not in source, f"CLI 含客户端 schema/路径处理: {marker}"


class TestCliGovernanceAdapters:
    """三条 governance 命令 → RPC 方法/参数/OP 分类。"""

    @pytest.mark.parametrize("argv,method,params,op_class", _CLI_CASES)
    def test_command_maps_to_rpc(self, monkeypatch, argv, method, params, op_class):
        calls = []

        def fake_call(rpc_method, rpc_params, declared_op="READ_ONLY"):
            calls.append((rpc_method, dict(rpc_params), declared_op))
            return {}

        monkeypatch.setattr(cli_gm, "call_daemon", fake_call)
        assert cli_gm.run_graph_model_command(list(argv)) == 0
        assert calls == [(method, params, op_class)]

    @pytest.mark.parametrize(
        "argv",
        [
            [
                "migration", "governance", "execute",
                "--legacy", "L.db", "--registry", "R.db",
                "--governance", "V.db",
            ],
            [
                "migration", "governance", "execute",
                "--legacy", "L.db", "--registry", "R.db",
                "--governance", "V.db", "--note", "why",
            ],
            [
                "migration", "governance", "execute",
                "--legacy", "L.db", "--registry", "R.db",
                "--governance", "V.db", "--confirmed-by", "user",
            ],
        ],
    )
    def test_execute_requires_confirmation_fields(self, monkeypatch, argv):
        """Req 17.12 确认门：缺 confirmed-by 或 note 时 argparse 直接拒绝。"""
        called = []
        monkeypatch.setattr(
            cli_gm, "call_daemon", lambda *a, **k: called.append((a, k)) or {}
        )
        with pytest.raises(SystemExit):
            cli_gm.run_graph_model_command(list(argv))
        assert called == [], "参数不全不得触达 daemon RPC"

    def test_daemon_unavailable_fails_closed(self, monkeypatch):
        def boom(*_args, **_kwargs):
            raise DaemonUnavailableError("daemon down")

        monkeypatch.setattr(cli_gm, "call_daemon", boom)
        with pytest.raises(DaemonUnavailableError):
            cli_gm.run_graph_model_command(
                ["migration", "governance", "status", "--legacy", "L.db",
                 "--governance", "V.db"]
            )


class TestDaemonWiringConsistency:
    """daemon 方法常量 / dispatch 臂 / Protected_Mutation 三处同集（防漂移）。"""

    def test_cli_and_daemon_method_sets_match(self):
        cli_methods = {method for _, method, _, _ in _CLI_CASES}
        assert _rust_governance_methods() == cli_methods

    def test_every_method_has_its_own_dispatch_arm(self):
        source = _read(_DISPATCH_RS)
        for method in sorted(_rust_governance_methods()):
            assert re.search(rf'"{re.escape(method)}"\s*=>', source), (
                f"dispatch.rs 缺少独立 match 臂: {method}"
            )

    def test_only_execute_is_protected_mutation(self):
        source = _read(_DISPATCH_RS)
        block = source.split("pub const PROTECTED_MUTATION_METHODS", 1)[1].split("];", 1)[0]
        registered = set(
            re.findall(r'"(graph_model\.migration\.governance\.[a-z_]+)"', block)
        )
        assert registered == _WRITE_METHODS

    def test_handler_module_is_registered(self):
        mod_rs = os.path.join(_REPO_ROOT, "rust_ext", "src", "daemon", "handlers", "mod.rs")
        assert "pub mod governance_migration;" in _read(mod_rs)

    def test_handler_delegates_to_existing_services(self):
        """处理器必须复用阶段 2 既有编排函数，不得内联算法。"""
        source = _read(_GOVERNANCE_HANDLER)
        for symbol in (
            "collect_merge_inputs",
            "dedupe_legacy_workspaces",
            "render_merge_plan",
            "run_migrate_stage2_with_env",
        ):
            assert symbol in source, f"处理器未委托既有服务: {symbol}"
        # 只读治理库必须显式 READ_ONLY（不得隐式创建/写目标库）
        assert "SQLITE_OPEN_READ_ONLY" in source
        # 跳过 socket 停机探针必须在响应中可见（证据可追溯）
        assert "daemon_probe_skipped" in source
