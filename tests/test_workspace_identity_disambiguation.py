"""T-1795509949652-43b41898：registry 同根多注册的解析层消歧（行为级回归）。

覆盖验收：
A1 同一 root 的多种写法（`C://` / `c://` / `C:/` / 反斜杠 / 尾斜杠）分组后，
   只选中唯一有 authority capture（task-DB 侧有权威）的实例；
A2 无 capture 的 active 陈旧行不得成为候选，全部候选为零时 fail-closed；
A3 多个 capture 候选同时存在时不任选其一，继续 fail-closed；
A4 `_norm_root` 与 Rust `normalize_identity_root` 同语义（分隔符/尾斜杠/verbatim
   前缀；Windows 上全路径小写）；
A5 CLI 启动期 workspace 激活不再 first-match 扫描 registry 行，改由 daemon
   `workspace.register` 返回权威 workspace_id。

说明：本文件只验证解析层读取规则，不改写任何历史注册行。
"""

import sys
from pathlib import Path

import pytest

from callwarden.server.daemon_client import (
    DaemonUnavailableError,
    _norm_root,
    resolve_workspace_pair_from_daemon,
)
from callwarden.server.daemon_protocol import DaemonRemoteError

WIN_ONLY = pytest.mark.skipif(
    sys.platform != "win32",
    reason="Windows 盘符/大小写绑定语义仅 Windows 成立",
)


class _FakeClient:
    """可控的假 daemon RPC client（记录调用顺序）。"""

    def __init__(self, workspace_rows, statuses):
        self.workspace_rows = workspace_rows
        self.statuses = statuses
        self.calls = []

    def call(self, method, params):
        self.calls.append((method, params))
        if method == "workspace.list":
            return self.workspace_rows
        if method == "workspace.status":
            result = self.statuses[params["workspace_instance_id"]]
            if isinstance(result, Exception):
                raise result
            return result
        raise AssertionError(f"unexpected method: {method}")


def _row(root, instance_id, status="active"):
    return {
        "client_view_root": root,
        "workspace_instance_id": instance_id,
        "status": status,
    }


def _authority(registry_id, instance_id, task_db_id=None, has_capture=None):
    """构造 `workspace.status` 的权威元组（task_db_id=None 表示零 capture）。"""
    return {
        "registry_workspace_id": registry_id,
        "registry_instance_id": instance_id,
        "task_db_workspace_id": task_db_id,
        "task_db_instance_id": instance_id if task_db_id is not None else None,
        "has_authority_capture": (
            task_db_id is not None if has_capture is None else has_capture
        ),
    }


def _install(monkeypatch, client):
    monkeypatch.setattr(
        "callwarden.server.daemon_client._get_rpc_client_for_route", lambda: client)


# ----------------------------------------------------------------------
# A1 / A2：同根多写法 + 仅 1 条有 capture
# ----------------------------------------------------------------------

@WIN_ONLY
def test_same_root_many_spellings_selects_capture_backed_instance(monkeypatch):
    """5 条同根 active（138/142/149/207/208），仅 208 有 capture → 稳定选中 208。"""
    rows = [
        _row("C:\\git_work\\callwarden", "inst-138"),
        _row("C:/Git_Work/CallWarden", "inst-142"),
        _row("\\\\?\\C:\\git_work\\callwarden", "inst-149"),
        _row("C:\\git_work\\callwarden\\", "inst-207"),
        # `//` 重复斜杠不与 `/` 归并（与 Rust normalize_identity_root 同语义）：
        # 该行是真实的非候选写法，不得被误当成同一 root 的候选。
        _row("C://git_work//callwarden", "inst-double-slash"),
        _row("c:/git_work/callwarden/", "inst-208"),
    ]
    statuses = {
        "inst-138": _authority(138, "inst-138"),
        "inst-142": _authority(142, "inst-142"),
        "inst-149": _authority(149, "inst-149"),
        "inst-207": _authority(207, "inst-207"),
        "inst-208": _authority(208, "inst-208", task_db_id=1102),
    }
    fake = _FakeClient(rows, statuses)
    _install(monkeypatch, fake)

    pair = resolve_workspace_pair_from_daemon(r"C:\git_work\callwarden")

    assert pair == {"workspace_id": 1102, "workspace_instance_id": "inst-208"}
    probed = [
        params["workspace_instance_id"]
        for method, params in fake.calls
        if method == "workspace.status"
    ]
    assert len(probed) == 5, \
        "同 root 的 5 种等价写法都要被逐行校验，不得 first-match 短路"
    assert "inst-double-slash" not in probed, (
        "`//` 重复斜杠不与 `/` 归并——Rust/Python 两侧均不折叠，此处锁定同语义")


@WIN_ONLY
def test_only_zero_capture_rows_fails_closed_with_clear_reason(monkeypatch):
    """全部候选都是 active 但零 capture → matches=0，fail-closed 并给出明确原因。"""
    rows = [
        _row("C:/git_work/callwarden", "inst-138"),
        _row("c://git_work//callwarden", "inst-142"),
    ]
    statuses = {
        "inst-138": _authority(138, "inst-138"),
        "inst-142": _authority(142, "inst-142"),
    }
    _install(monkeypatch, _FakeClient(rows, statuses))

    with pytest.raises(DaemonUnavailableError) as excinfo:
        resolve_workspace_pair_from_daemon(r"C:\git_work\callwarden")
    assert "matches=0" in str(excinfo.value)


@WIN_ONLY
def test_status_unavailable_row_is_skipped(monkeypatch):
    """单行 workspace.status 失败（业务拒绝/陈旧行）只跳过该行，不让整体崩。"""
    rows = [
        _row("C:/git_work/callwarden", "inst-stale"),
        _row("c:/git_work/callwarden", "inst-ok"),
    ]
    statuses = {
        "inst-stale": DaemonRemoteError("E_WORKSPACE_NOT_FOUND", "stale"),
        "inst-ok": _authority(208, "inst-ok", task_db_id=1102),
    }
    _install(monkeypatch, _FakeClient(rows, statuses))

    pair = resolve_workspace_pair_from_daemon(r"C:\git_work\callwarden")
    assert pair["workspace_instance_id"] == "inst-ok"


@WIN_ONLY
def test_explicit_zero_capture_flag_excludes_row(monkeypatch):
    """daemon 显式报告 has_authority_capture=False 时，即便 task-DB 字段看似齐全也排除。"""
    rows = [_row("C:/git_work/callwarden", "inst-stale")]
    statuses = {
        "inst-stale": _authority(138, "inst-stale", task_db_id=1102,
                                 has_capture=False),
    }
    _install(monkeypatch, _FakeClient(rows, statuses))

    with pytest.raises(DaemonUnavailableError) as excinfo:
        resolve_workspace_pair_from_daemon(r"C:\git_work\callwarden")
    assert "matches=0" in str(excinfo.value)


# ----------------------------------------------------------------------
# A3：多候选歧义继续 fail-closed
# ----------------------------------------------------------------------

@WIN_ONLY
def test_two_capture_backed_candidates_fails_closed(monkeypatch):
    rows = [
        _row("C:/git_work/callwarden", "inst-a"),
        _row("c:/git_work/callwarden", "inst-b"),
    ]
    statuses = {
        "inst-a": _authority(138, "inst-a", task_db_id=1102),
        "inst-b": _authority(142, "inst-b", task_db_id=1103),
    }
    _install(monkeypatch, _FakeClient(rows, statuses))

    with pytest.raises(DaemonUnavailableError) as excinfo:
        resolve_workspace_pair_from_daemon(r"C:\git_work\callwarden")
    assert "matches=2" in str(excinfo.value)


# ----------------------------------------------------------------------
# A4：_norm_root 与 Rust normalize_identity_root 同语义
# ----------------------------------------------------------------------

def test_norm_root_separators_trailing_slash_and_verbatim():
    assert _norm_root("/tmp/x/") == "/tmp/x"
    assert _norm_root("/") == "/"
    assert _norm_root("  /tmp/x  ") == "/tmp/x"
    # verbatim 前缀与写法差异必须收敛到同一 key
    assert _norm_root("\\\\?\\C:\\Foo\\Bar") == _norm_root("C:/Foo/Bar")
    assert _norm_root("\\??\\C:\\Foo\\Bar") == _norm_root("C:/Foo/Bar")
    # 与 Rust normalize_identity_root 一致：重复斜杠不折叠（禁止单侧自创规则）
    assert _norm_root("C://a//b") != _norm_root("C:/a/b")


@WIN_ONLY
def test_norm_root_windows_case_folding_matches_rust():
    """Rust normalize_identity_root 在 Windows 小写全路径，Python 必须一致。"""
    assert _norm_root("C:\\Git_Work\\CallWarden") == "c:/git_work/callwarden"
    assert _norm_root("C:/Git_Work/CallWarden/") == "c:/git_work/callwarden"


# ----------------------------------------------------------------------
# A5：CLI 启动期不再 first-match registry 行
# ----------------------------------------------------------------------

def test_cli_startup_activation_has_no_first_match_scan():
    """启动期 workspace 激活块必须走 daemon register_workspace，且不含 break 短路。"""
    src = (Path(__file__).resolve().parents[1] / "cli" / "main.py").read_text(
        encoding="utf-8")
    start = src.index("if workspace_root and not skip_workspace_write:")
    end = src.index("except Exception as e:", start)
    block = src[start:end]
    assert "register_workspace" in block, "启动期必须经 daemon register 解析权威 workspace"
    assert "break" not in block, "启动期不得 first-match 短路"
    assert "list_workspaces" not in block, "启动期不得客户端遍历 registry 行自选"
