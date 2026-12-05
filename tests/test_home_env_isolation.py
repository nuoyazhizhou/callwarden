"""CG-D1P：Python 消费方 home 隔离回归测试。

覆盖 `CALLWARDEN_HOME` / `config.CALLWARDEN_DIR` 在审计密钥、stage toggle 存储、
agent pid/log 与盲评实验配置目录上的落点，防止再次回落到裸 `expanduser("~")`。
"""

import json
import os
import subprocess
import sys
from pathlib import Path

import pytest

from callwarden import config


def test_audit_key_file_follows_callwarden_dir():
    """审计 HMAC 密钥必须落在 config.CALLWARDEN_DIR 下。"""
    from callwarden.db import db_audit_chain as ac

    assert ac._audit_key_file() == os.path.join(config.CALLWARDEN_DIR, "audit.key")


def test_stage_toggle_store_path_follows_callwarden_dir(tmp_path, monkeypatch):
    """daemon 配置存储默认路径必须跟随 CALLWARDEN_DIR。"""
    from callwarden.db.db_task_gate import TaskGateMixin

    isolated = str(tmp_path / "cw")
    monkeypatch.setattr(config, "CALLWARDEN_DIR", isolated)
    instance = object.__new__(TaskGateMixin)
    assert TaskGateMixin._stage_toggle_store_path(instance) == os.path.join(
        isolated, "daemon_config.db"
    )


def test_agent_pid_and_log_follow_callwarden_dir(tmp_path, monkeypatch):
    """cw-agent 的 pid/log 必须落在 CALLWARDEN_DIR（与 Rust cw_agent 同口径）。"""
    from callwarden.cli.main import _agent_log_file, _agent_pid_file

    isolated = str(tmp_path / "cw")
    monkeypatch.setattr(config, "CALLWARDEN_DIR", isolated)
    assert _agent_pid_file() == os.path.join(isolated, "agent.pid")
    assert _agent_log_file() == os.path.join(isolated, "agent.log")


@pytest.mark.parametrize(
    ("value", "expected"),
    [
        ("/tmp/run-root", "/tmp/run-root"),
        ("  /tmp/run-root  ", "/tmp/run-root"),
    ],
)
def test_blind_review_dir_honors_callwarden_home(monkeypatch, value, expected):
    """CALLWARDEN_HOME（trim 后非空）优先于平台主目录。"""
    from experiments import blind_review_protocol as bp

    monkeypatch.setenv("CALLWARDEN_HOME", value)
    assert bp._callwarden_dir() == os.path.join(expected, ".callwarden")


def test_blind_review_dir_ignores_blank_callwarden_home(monkeypatch):
    """空白 CALLWARDEN_HOME 视为未设置，回落平台主目录。"""
    from experiments import blind_review_protocol as bp

    monkeypatch.setenv("CALLWARDEN_HOME", "   ")
    assert bp._callwarden_dir() == os.path.join(os.path.expanduser("~"), ".callwarden")


def test_server_paths_honor_callwarden_home(tmp_path):
    """server 薄客户端（会话文件/runtime 根/codegraph 兜底库）跟随 CALLWARDEN_HOME。

    子进程探针保证在 import 前注入环境变量（CG-D1Q）。
    """
    run_root = tmp_path / "run-root"
    env = os.environ.copy()
    env["CALLWARDEN_HOME"] = str(run_root)
    env.pop("CW_DAEMON_CONFIG_DB", None)
    env.pop("CW_DAEMON_DATA_ROOT", None)
    repo_parent = str(Path(__file__).resolve().parents[1].parent)
    env["PYTHONPATH"] = os.pathsep.join(
        [repo_parent] + ([env["PYTHONPATH"]] if env.get("PYTHONPATH") else [])
    )
    code = "\n".join(
        [
            "import json",
            "from callwarden.config import CALLWARDEN_DIR",
            "from callwarden.server.agent_session import DEFAULT_AGENT_SESSION_FILE",
            "from callwarden.server.host_process_registry import _RUNTIME_DIR",
            "from callwarden.server.daemon_config import DaemonConfig",
            "print(json.dumps({",
            "    'dir': CALLWARDEN_DIR,",
            "    'session': DEFAULT_AGENT_SESSION_FILE,",
            "    'runtime': _RUNTIME_DIR,",
            "    'db': DaemonConfig({}).resolve_codegraph_db_path('ws-1'),",
            "}))",
        ]
    )
    completed = subprocess.run(
        [sys.executable, "-c", code],
        cwd=str(tmp_path),
        env=env,
        capture_output=True,
        text=True,
        check=True,
    )
    data = json.loads(completed.stdout.strip().splitlines()[-1])
    expected_dir = os.path.join(str(run_root), ".callwarden")
    assert data["dir"] == expected_dir
    assert data["session"] == os.path.join(expected_dir, "agent_session.json")
    assert data["runtime"] == os.path.join(expected_dir, "runtime")
    assert data["db"] == os.path.join(expected_dir, "callwarden.db")
