"""contract-revise identity_policy CLI 预检回归（REQ-REVISE-IDENTITY-POLICY / AC-4）。

口径（.design/contract-revise-identity-gate/ac-map.md AC-4）：
- Given 缺槽位 envelope，When `cw task contract-revise`（直接调用分支逻辑），
  Then 在 route_task_write 前以 RC=2 输出 E_CONTRACT_IDENTITY_POLICY_MISSING
  且 daemon RPC 未被调用；
- Given 含可解析槽位 envelope（identity_policy 字符串或 identity_policies
  单元素数组，值为 legacy_identity_v1 / role_worker_v1），Then 预检放行，
  route_task_write 恰好被调用一次。

权威判定仍在 daemon（防御纵深：daemon 拒绝而 CLI 放行允许，反向不允许）；
本文件以 stub route_task_write 计数验证「RPC 未被调用」。
"""
from __future__ import annotations

import json
import sys
from pathlib import Path

import pytest

PROJECT_ROOT = Path(__file__).resolve().parents[1]
PACKAGE_PARENT = PROJECT_ROOT.parent
if str(PACKAGE_PARENT) not in sys.path:
    sys.path.insert(0, str(PACKAGE_PARENT))

from callwarden.cli import main as cli_main  # noqa: E402 —— sys.path 注入须先于 import

_REVISE_BASE = [
    "contract-revise", "T-RIP-CLI",
    "--expected-previous-hash", "sha256:prev",
    "--workspace-id", "1",
    "--workspace-instance-id", "ws-inst-test",
    "--request-id", "req-rip-cli",
    "--evidence-path", "ev/path", "--evidence-hash", "ev-hash",
    "--lease-token", "tok", "--fencing-counter", "1",
    "--agent-id", "agent-x", "--agent-instance-id", "inst-x",
    "--session-id", "sess-x", "--model-id", "model-x",
    "--role", "adjudicator",
]


def _write_envelope(tmp_path, envelope) -> str:
    path = tmp_path / "envelope.json"
    path.write_text(json.dumps(envelope, ensure_ascii=False), encoding="utf-8")
    return str(path)


def _stub_route(monkeypatch, calls):
    def _fake_route(method, params, local_fallback):
        calls.append(method)
        return {"ok": True, "task_id": params.get("task_id", ""),
                "contract_id": "c-x", "previous_revision": 1, "revision": 2,
                "contract_hash": "sha256:next", "request_id": "req-rip-cli"}

    monkeypatch.setattr(cli_main, "route_task_write", _fake_route)


def _run(capsys, argv):
    with pytest.raises(SystemExit) as excinfo:
        cli_main._handle_task(argv, None)
    return excinfo.value.code


def _out(capsys) -> str:
    captured = capsys.readouterr()
    return captured.out + "\n" + captured.err


def test_missing_slot_rejected_before_rpc(tmp_path, monkeypatch, capsys):
    """缺 identity_policy 槽位 → RC=2 + E_CONTRACT_IDENTITY_POLICY_MISSING，RPC 未调用。"""
    calls: list = []
    _stub_route(monkeypatch, calls)
    envelope_path = _write_envelope(tmp_path, {
        "contract_id": "c-t", "revision": 2, "supersedes_revision": 1,
        "supersedes_contract_hash": "sha256:prev", "profile": "code_change",
    })
    code = _run(capsys, _REVISE_BASE + ["--envelope-path", envelope_path])
    assert code == 2
    assert "E_CONTRACT_IDENTITY_POLICY_MISSING" in _out(capsys)
    assert calls == [], "预检必须在 route_task_write 之前拦截（daemon RPC 未被调用）"


def test_blank_policy_value_rejected_before_rpc(tmp_path, monkeypatch, capsys):
    """identity_policy 为空字符串（非法值）→ RC=2 同码，RPC 未调用。"""
    calls: list = []
    _stub_route(monkeypatch, calls)
    envelope_path = _write_envelope(tmp_path, {
        "contract_id": "c-t", "revision": 2, "supersedes_revision": 1,
        "supersedes_contract_hash": "sha256:prev", "profile": "code_change",
        "identity_policy": "   ",
    })
    code = _run(capsys, _REVISE_BASE + ["--envelope-path", envelope_path])
    assert code == 2
    assert "E_CONTRACT_IDENTITY_POLICY_MISSING" in _out(capsys)
    assert calls == []


def test_non_string_policy_value_rejected_before_rpc(tmp_path, monkeypatch, capsys):
    """identity_policy 为非字符串（非法值）→ RC=2 同码，RPC 未调用。"""
    calls: list = []
    _stub_route(monkeypatch, calls)
    envelope_path = _write_envelope(tmp_path, {
        "contract_id": "c-t", "revision": 2, "supersedes_revision": 1,
        "supersedes_contract_hash": "sha256:prev", "profile": "code_change",
        "identity_policy": 7,
    })
    code = _run(capsys, _REVISE_BASE + ["--envelope-path", envelope_path])
    assert code == 2
    assert "E_CONTRACT_IDENTITY_POLICY_MISSING" in _out(capsys)
    assert calls == []


def test_multiple_policy_slots_rejected_before_rpc(tmp_path, monkeypatch, capsys):
    """同时声明两个槽位（multiple policy fail-closed）→ RC=2 同码，RPC 未调用。"""
    calls: list = []
    _stub_route(monkeypatch, calls)
    envelope_path = _write_envelope(tmp_path, {
        "contract_id": "c-t", "revision": 2, "supersedes_revision": 1,
        "supersedes_contract_hash": "sha256:prev", "profile": "code_change",
        "identity_policy": "legacy_identity_v1",
        "identity_policies": ["legacy_identity_v1"],
    })
    code = _run(capsys, _REVISE_BASE + ["--envelope-path", envelope_path])
    assert code == 2
    assert "E_CONTRACT_IDENTITY_POLICY_MISSING" in _out(capsys)
    assert calls == []


def test_legacy_slot_passes_preflight(tmp_path, monkeypatch, capsys):
    """显式 legacy_identity_v1 槽位 → 预检放行，route_task_write 恰好一次。"""
    calls: list = []
    _stub_route(monkeypatch, calls)
    envelope_path = _write_envelope(tmp_path, {
        "contract_id": "c-t", "revision": 2, "supersedes_revision": 1,
        "supersedes_contract_hash": "sha256:prev", "profile": "code_change",
        "identity_policy": "legacy_identity_v1",
    })
    result = cli_main._handle_task(
        _REVISE_BASE + ["--envelope-path", envelope_path], None)
    assert result is True
    assert calls == ["task.contract_revise"]


def test_role_worker_slot_passes_preflight(tmp_path, monkeypatch, capsys):
    """显式 role_worker_v1 槽位 → 预检放行（凭据门禁由 daemon 强制）。"""
    calls: list = []
    _stub_route(monkeypatch, calls)
    envelope_path = _write_envelope(tmp_path, {
        "contract_id": "c-t", "revision": 2, "supersedes_revision": 1,
        "supersedes_contract_hash": "sha256:prev", "profile": "code_change",
        "identity_policy": "role_worker_v1",
    })
    result = cli_main._handle_task(
        _REVISE_BASE + ["--envelope-path", envelope_path], None)
    assert result is True
    assert calls == ["task.contract_revise"]


def test_identity_policies_array_slot_passes_preflight(tmp_path, monkeypatch, capsys):
    """identity_policies 单元素数组槽位（与 daemon 同语义）→ 预检放行。"""
    calls: list = []
    _stub_route(monkeypatch, calls)
    envelope_path = _write_envelope(tmp_path, {
        "contract_id": "c-t", "revision": 2, "supersedes_revision": 1,
        "supersedes_contract_hash": "sha256:prev", "profile": "code_change",
        "identity_policies": ["legacy_identity_v1"],
    })
    result = cli_main._handle_task(
        _REVISE_BASE + ["--envelope-path", envelope_path], None)
    assert result is True
    assert calls == ["task.contract_revise"]
