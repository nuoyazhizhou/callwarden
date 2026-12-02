"""CLI 启动注册块自动化回归测试（REQ-GOV-TESTDEBT-STEpless / R3-N1）。

覆盖 `cli/main.py::_run_subcommand_mode()` 启动注册块（约 1244-1288）：

1. daemon 权威解析语义：客户端只传 (name, root_path) 给 `workspace.register`，
   不传 workspace_id、不做本地字符串匹配 / 硬编码 fallback；daemon 侧 CR7 归一化
   + find_adoptable_instance 收编同 root 历史分裂行（R3 实证 1193 active /
   1194 archived），返回权威 workspace_id，客户端仅按该 id `set_active_workspace`。
2. 跳过写操作：只读命令 / enterprise|auto 的 task / write 命令不触发注册
   （R3 实证：干净 worktree 零新注册行）。
3. 异常链完整：locked -> exit 1；path_not_found/workspace_not_found/路径不存在/
   workspace -> exit 2；其余异常原样抛出。

覆盖范围声明：daemon 侧 1193/1194 的 active/archived 判定由 daemon CR7 单测 +
R3 手工验收实证覆盖；本测试用 monkeypatch 隔离 daemon RPC，验证客户端侧
「只传 root_path、不本地判定、采用 daemon 返回 id」的契约，不依赖真实 workspace 状态。
"""
import inspect
import sys

import pytest

import callwarden.cli.main as main_mod

ROOT_PATH = "C:/git_work/callwarden"


class _FakeDB:
    """RpcDBProxy 替身：只记录注册调用，不触达 daemon / SQLite。"""

    def __init__(self, workspace_root=None):
        self.workspace_root = workspace_root
        self.calls = []
        self.register_result = 1193  # daemon 权威解析结果（R3 实证 active 行）
        self.register_error = None
        self.closed = False

    def register_workspace(self, name, root_path=None, **kwargs):
        self.calls.append(("register", name, root_path, kwargs))
        if self.register_error is not None:
            raise self.register_error
        return self.register_result

    def set_active_workspace(self, ws_id):
        self.calls.append(("set_active", ws_id))

    def close(self):
        self.closed = True


def _patch_startup(monkeypatch, *, argv, db, daemon_mode="local", readonly=False):
    """把 `_run_subcommand_mode()` 的所有外部依赖替换为可控替身。"""
    monkeypatch.setattr(sys, "argv", ["cw.py"] + argv)
    monkeypatch.setattr(main_mod, "_check_auto_setup", lambda: None)
    monkeypatch.setattr(main_mod, "set_language", lambda lang: None)
    monkeypatch.setattr(main_mod, "RpcDBProxy", lambda workspace_root=None: db)
    monkeypatch.setattr(main_mod, "get_daemon_mode", lambda: daemon_mode)
    monkeypatch.setattr(main_mod, "get_default_workspace_name", lambda root: "callwarden")
    monkeypatch.setattr(main_mod, "_is_readonly_command", lambda cmd, sub: readonly)
    monkeypatch.setattr(main_mod, "_dispatch_subcommand", lambda sub, db_obj: True)
    monkeypatch.setattr(main_mod, "detect_project_root", lambda cwd: ROOT_PATH)
    monkeypatch.delenv("CALLWARDEN_WORKSPACE", raising=False)


def test_startup_registration_passes_only_root_path_to_daemon(monkeypatch):
    """成功路径：只把 (name, root_path) 交给 daemon，按返回 id 激活。"""
    db = _FakeDB()
    _patch_startup(monkeypatch, argv=["config", "paths"], db=db)

    main_mod._run_subcommand_mode()

    reg = [c for c in db.calls if c[0] == "register"]
    assert len(reg) == 1
    _, name, root_path, kwargs = reg[0]
    assert name == "callwarden"
    assert root_path == ROOT_PATH
    assert kwargs == {}, "不得传 workspace_id 等额外参数（无硬编码 fallback）"
    assert ("set_active", 1193) in db.calls
    assert db.closed is True


def test_startup_registration_uses_daemon_authoritative_id_for_split_workspaces(monkeypatch):
    """1193 active / 1194 archived 同 root 分裂：客户端不自行判定，采用 daemon 权威 id。

    客户端侧看不到 daemon 的 workspace 列表，断言重点是没有 list/get 调用、
    没有形态匹配，且 set_active 使用 daemon 返回的 1193（而非 archived 1194）。
    """
    db = _FakeDB()
    db.register_result = 1193
    _patch_startup(monkeypatch, argv=["config", "paths"], db=db)

    main_mod._run_subcommand_mode()

    assert all(c[0] in ("register", "set_active") for c in db.calls), (
        "客户端不得调用 list_workspaces/get_workspaces 自行判定 active/archived"
    )
    assert ("set_active", 1193) in db.calls
    assert ("set_active", 1194) not in db.calls
    src = inspect.getsource(main_mod._run_subcommand_mode)
    assert "root_path==" not in src, "不得按 root_path 形态字符串匹配 registry 行"


@pytest.mark.parametrize(
    "argv,daemon_mode,readonly",
    [
        (["config", "paths"], "local", True),       # 只读命令
        (["task", "list"], "enterprise", False),    # enterprise task 走 daemon
        (["task", "create"], "auto", False),        # auto task 走 daemon
        (["write", "grant"], "local", False),       # write 走治理 RPC
    ],
)
def test_startup_registration_skips_write_for_readonly_and_remote_commands(
    monkeypatch, argv, daemon_mode, readonly
):
    """只读 / remote task / write 命令跳过启动注册（干净 worktree 零新注册行）。"""
    db = _FakeDB()
    _patch_startup(
        monkeypatch, argv=argv, db=db, daemon_mode=daemon_mode, readonly=readonly
    )

    main_mod._run_subcommand_mode()

    assert not any(c[0] == "register" for c in db.calls)
    assert not any(c[0] == "set_active" for c in db.calls)
    assert db.closed is True


@pytest.mark.parametrize(
    "message,expected_code",
    [
        ("database is locked", 1),
        ("path_not_found", 2),
        ("workspace_not_found", 2),
        ("路径不存在", 2),
        ("workspace register failed", 2),
    ],
)
def test_startup_registration_error_chain(monkeypatch, message, expected_code):
    """异常链完整：locked -> 1，路径/workspace 类 -> 2。"""
    db = _FakeDB()
    db.register_error = RuntimeError(message)
    _patch_startup(monkeypatch, argv=["config", "paths"], db=db)

    with pytest.raises(SystemExit) as exc:
        main_mod._run_subcommand_mode()
    assert exc.value.code == expected_code
    assert db.closed is True


def test_startup_registration_unexpected_error_is_reraised(monkeypatch):
    """未知异常不得被静默吞掉（fail-closed）。"""
    db = _FakeDB()
    db.register_error = ValueError("boom")
    _patch_startup(monkeypatch, argv=["config", "paths"], db=db)

    with pytest.raises(ValueError, match="boom"):
        main_mod._run_subcommand_mode()
    assert db.closed is True


def test_startup_registration_no_client_side_fallback_in_source():
    """静态不变量：启动块无字符串匹配、无 workspace_id 硬编码、异常守卫完整。"""
    src = inspect.getsource(main_mod._run_subcommand_mode)
    assert "root_path==" not in src
    assert "db.register_workspace(ws_name, workspace_root)" in src
    assert "if not ws_id:" in src
    assert "raise RuntimeError" in src
    assert "db.set_active_workspace(ws_id)" in src
    assert "list_workspaces" not in src
    assert "get_workspaces" not in src
