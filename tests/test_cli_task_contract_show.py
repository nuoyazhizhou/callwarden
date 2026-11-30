"""cw task contract-show 只读子命令回归。

覆盖：请求体只含 task_id（可选 revision）并路由到 task.contract_body.get；
--json 原样输出 daemon JSON；默认输出含 contract 摘要与正文；daemon 拒绝
（error dict）RC=1；daemon 不可达时 fallback 抛 DaemonUnavailableError，
且绝不读取 SQLite。通过 mock route_task_read 驱动 _handle_task。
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


BODY_RESULT = {
    "task_id": "T-CS-1",
    "contract_id": "TC-T-CS-1",
    "revision": 2,
    "contract_hash": "sha256:abc",
    "created_by": "test-author-agent",
    "created_at": 1796039000.5,
    "envelope": {"objective": {"text": "只读正文"}, "identity_policy": "legacy_identity_v1"},
}


def _stub_route(monkeypatch, result, calls):
    def _fake_route(method, params, fallback=None, *a, **k):
        calls.append((method, params))
        return result

    monkeypatch.setattr(cli_main, "route_task_read", _fake_route)


def _run(argv, monkeypatch, result, calls=None):
    calls = [] if calls is None else calls
    _stub_route(monkeypatch, result, calls)
    cli_main._handle_task(argv, None)
    return calls


def test_contract_show_routes_task_id_only_by_default(monkeypatch):
    calls = _run(["contract-show", "T-CS-1"], monkeypatch, BODY_RESULT)
    assert calls == [("task.contract_body.get", {"task_id": "T-CS-1"})]


def test_contract_show_passes_revision_as_int(monkeypatch):
    calls = _run(["contract-show", "T-CS-1", "--revision", "2"], monkeypatch, BODY_RESULT)
    assert calls == [("task.contract_body.get", {"task_id": "T-CS-1", "revision": 2})]


def test_contract_show_json_prints_raw_daemon_body(monkeypatch, capsys):
    _run(["contract-show", "T-CS-1", "--json"], monkeypatch, BODY_RESULT)
    out = json.loads(capsys.readouterr().out)
    assert out == BODY_RESULT


def test_contract_show_default_output_prints_envelope(monkeypatch, capsys):
    _run(["contract-show", "T-CS-1"], monkeypatch, BODY_RESULT)
    out = capsys.readouterr().out
    assert "TC-T-CS-1" in out
    assert "r2" in out
    assert "只读正文" in out


def test_contract_show_error_dict_exits_1(monkeypatch):
    with pytest.raises(SystemExit) as excinfo:
        _run(["contract-show", "T-CS-1"], monkeypatch, {"error": "task_contract_not_found"})
    assert excinfo.value.code == 1


def test_contract_show_daemon_unavailable_fallback_raises(monkeypatch):
    """daemon 不可达：fallback 抛 DaemonUnavailableError，不回落到本地/SQLite 读取。"""

    def _route_with_fallback(method, params, fallback=None, *a, **k):
        assert fallback is not None
        return fallback()

    monkeypatch.setattr(cli_main, "route_task_read", _route_with_fallback)
    with pytest.raises(cli_main.DaemonUnavailableError):
        cli_main._handle_task(["contract-show", "T-CS-1"], None)


def test_contract_show_rejects_non_integer_revision(monkeypatch):
    _stub_route(monkeypatch, BODY_RESULT, [])
    with pytest.raises(SystemExit) as excinfo:
        cli_main._handle_task(["contract-show", "T-CS-1", "--revision", "abc"], None)
    assert excinfo.value.code == 2


def test_contract_show_default_output_prints_author_and_time(monkeypatch, capsys):
    _run(["contract-show", "T-CS-1"], monkeypatch, BODY_RESULT)
    out = capsys.readouterr().out
    assert "created_by: test-author-agent" in out
    assert "created_at: 1796039000.5" in out


def test_contract_show_missing_author_fields_print_dash(monkeypatch, capsys):
    legacy = {k: v for k, v in BODY_RESULT.items() if k not in ("created_by", "created_at")}
    _run(["contract-show", "T-CS-1"], monkeypatch, legacy)
    out = capsys.readouterr().out
    assert "created_by: -" in out
    assert "created_at: -" in out


def test_contract_show_json_keeps_author_fields(monkeypatch, capsys):
    _run(["contract-show", "T-CS-1", "--json"], monkeypatch, BODY_RESULT)
    out = json.loads(capsys.readouterr().out)
    assert out["created_by"] == "test-author-agent"
    assert out["created_at"] == 1796039000.5
    assert out["contract_hash"] == "sha256:abc"


def test_governance_projection_prints_task_contract_author(monkeypatch, capsys):
    projection = {
        "task_id": "T-CS-1",
        "lifecycle_status": "review",
        "workflow_status": "adjudication_pending",
        "task_contract": {
            "contract_id": "TC-T-CS-1",
            "revision": 2,
            "hash": "sha256:abc",
            "created_by": "test-author-agent",
            "created_at": 1796039000.5,
        },
    }
    _run(["governance-projection", "T-CS-1"], monkeypatch, projection)
    out = capsys.readouterr().out
    assert "TC-T-CS-1 r2" in out
    assert "created_by: test-author-agent" in out
    assert "created_at: 1796039000.5" in out
