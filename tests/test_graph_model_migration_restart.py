"""阶段 3 配置切换运行时生效：受控重启编排收敛测试（stage3-checkpoint-G6 整改）。

校验目标（Req 15.8、15.9）：

1. **启动链路带 `--config`**：`server/daemon_autostart.py` 与
   `scripts/refresh_shared_runtime.ps1` 的 daemon 启动命令必须包含
   `--config <data_root>/daemon.json`，否则切换写文件对运行中进程永久无效；
2. **配置自举可重复**：`cw_daemon.rs` 必须在 `--config` 文件缺失时生成默认
   配置（否则统一带 `--config` 会让服务无法启动），且解析失败 fail-closed；
3. **受控重启编排**：`switch --restart` 依次执行 切换 → 重启 → 生效校验；
   任一步失败必须 rollback 并再次重启（Req 15.9），且回退失败要显式留痕；
4. **生效校验语义**：配置内 `codegraph_db_path_template` 与目标 graph 路径
   等价（Windows 分隔符/大小写不敏感）才算生效。

所有用例离线：mock `call_daemon` / `_restart_daemon`，不起真实 daemon。
"""
from __future__ import annotations

import argparse
import json
import os
import sys

import pytest

from callwarden.cli import graph_model_commands as cli_gm

_REPO_ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
_AUTOSTART_PY = os.path.join(_REPO_ROOT, "server", "daemon_autostart.py")
_DEPLOY_PS1 = os.path.join(_REPO_ROOT, "scripts", "refresh_shared_runtime.ps1")
_DAEMON_RS = os.path.join(_REPO_ROOT, "rust_ext", "src", "bin", "cw_daemon.rs")


def _read(path: str) -> str:
    with open(path, "r", encoding="utf-8") as fh:
        return fh.read()


def _switch_args(config_path: str, graph_path: str, timeout: float = 5.0) -> argparse.Namespace:
    return argparse.Namespace(
        group="migration",
        action="switch",
        config_path=config_path,
        graph_path=graph_path,
        restart=True,
        restart_timeout=timeout,
        json=True,
    )


class TestStartupCarriesConfig:
    """启动链路必须显式传 --config（G-6 根因）。"""

    def test_autostart_spawn_command_includes_config(self):
        source = _read(_AUTOSTART_PY)
        assert '"--config"' in source, "daemon_autostart 启动命令缺少 --config"
        assert "_daemon_config_json_path" in source
        assert 'os.path.join(base, "daemon.json")' in source

    def test_deploy_script_includes_config(self):
        source = _read(_DEPLOY_PS1)
        assert "--config" in source, "部署脚本启动命令缺少 --config"
        assert "Get-DaemonConfigPath" in source
        assert "daemon.json" in source

    def test_daemon_self_bootstraps_missing_config(self):
        source = _read(_DAEMON_RS)
        assert "fn load_or_init_daemon_config" in source
        assert source.count("super::load_or_init_daemon_config(cfg_path)") == 2, (
            "unix/windows 两平台 load_config 都必须走自举函数"
        )


class TestVerifyEffectiveConfig:
    """生效校验：配置字段与目标路径必须等价。"""

    def test_accepts_equivalent_path(self, tmp_path):
        cfg = tmp_path / "daemon.json"
        cfg.write_text(
            json.dumps({"codegraph_db_path_template": "C:/data/graph.db"}),
            encoding="utf-8",
        )
        cli_gm._verify_effective_config(str(cfg), "C:\\data\\graph.db")

    def test_rejects_mismatch(self, tmp_path):
        cfg = tmp_path / "daemon.json"
        cfg.write_text(
            json.dumps({"codegraph_db_path_template": "C:/data/legacy.db"}),
            encoding="utf-8",
        )
        with pytest.raises(RuntimeError, match="E_STAGE_SWITCH_NOT_EFFECTIVE"):
            cli_gm._verify_effective_config(str(cfg), "C:/data/graph.db")

    def test_unreadable_config_is_fail_closed(self, tmp_path):
        cfg = tmp_path / "daemon.json"
        cfg.write_text("{ not-json", encoding="utf-8")
        with pytest.raises(RuntimeError, match="E_STAGE_SWITCH_CONFIG_UNREADABLE"):
            cli_gm._verify_effective_config(str(cfg), "C:/data/graph.db")

    @pytest.mark.skipif(sys.platform != "win32", reason="仅 Windows 忽略大小写")
    def test_windows_case_insensitive(self, tmp_path):
        cfg = tmp_path / "daemon.json"
        cfg.write_text(
            json.dumps({"codegraph_db_path_template": "C:/Data/Graph.db"}),
            encoding="utf-8",
        )
        cli_gm._verify_effective_config(str(cfg), "c:/data/graph.db")


class TestSwitchRestartOrchestration:
    """切换 → 重启 → 校验 → 失败回退。"""

    def test_happy_path_returns_zero(self, monkeypatch, capsys):
        calls = []

        def fake_call(method, params, op_class="READ_ONLY"):
            calls.append((method, params, op_class))
            return {"config_path": params.get("config_path")}

        monkeypatch.setattr(cli_gm, "call_daemon", fake_call)
        monkeypatch.setattr(cli_gm, "_restart_daemon", lambda timeout: calls.append(("restart", timeout)))
        monkeypatch.setattr(cli_gm, "_verify_effective_config", lambda cfg, graph: None)

        rc = cli_gm._run_switch_with_restart(_switch_args("cfg.json", "graph.db"))

        assert rc == 0
        assert calls[0][0] == "graph_model.migration.switch"
        assert calls[0][2] == "PROTECTED_MUTATION"
        assert ("restart", 5.0) in calls
        payload = json.loads(capsys.readouterr().out)
        assert payload["ok"] is True and payload["verified"] is True

    def test_verify_failure_triggers_rollback_and_restart(self, monkeypatch, capsys):
        calls = []

        def fake_call(method, params, op_class="READ_ONLY"):
            calls.append((method, op_class))
            return {}

        monkeypatch.setattr(cli_gm, "call_daemon", fake_call)
        monkeypatch.setattr(cli_gm, "_restart_daemon", lambda timeout: calls.append(("restart",)))

        def boom(_cfg, _graph):
            raise RuntimeError("E_STAGE_SWITCH_NOT_EFFECTIVE")

        monkeypatch.setattr(cli_gm, "_verify_effective_config", boom)

        rc = cli_gm._run_switch_with_restart(_switch_args("cfg.json", "graph.db"))

        assert rc == 1
        methods = [c[0] for c in calls]
        assert "graph_model.migration.rollback" in methods
        # 回退后必须再次重启（两次 restart）
        assert methods.count("restart") == 2
        rollback = [c for c in calls if c[0] == "graph_model.migration.rollback"]
        assert rollback[0][1] == "PROTECTED_MUTATION"
        payload = json.loads(capsys.readouterr().out)
        assert payload["ok"] is False
        assert payload["rolled_back"] is True
        assert payload["stage"] == "verify"

    def test_rollback_failure_is_reported_not_hidden(self, monkeypatch, capsys):
        def fake_call(method, params, op_class="READ_ONLY"):
            if method == "graph_model.migration.rollback":
                raise RuntimeError("E_STAGE_SWITCH_NOT_SWITCHED")
            return {}

        monkeypatch.setattr(cli_gm, "call_daemon", fake_call)
        monkeypatch.setattr(cli_gm, "_restart_daemon", lambda timeout: None)

        def boom(_cfg, _graph):
            raise RuntimeError("E_DAEMON_START_FAILED")

        monkeypatch.setattr(cli_gm, "_verify_effective_config", boom)

        rc = cli_gm._run_switch_with_restart(_switch_args("cfg.json", "graph.db"))

        assert rc == 1
        payload = json.loads(capsys.readouterr().out)
        assert payload["rolled_back"] is False
        assert any("E_STAGE_SWITCH_NOT_SWITCHED" in e for e in payload["rollback_errors"])

    def test_switch_rpc_failure_does_not_restart(self, monkeypatch):
        restarts = []
        monkeypatch.setattr(
            cli_gm,
            "call_daemon",
            lambda *a, **k: (_ for _ in ()).throw(RuntimeError("E_STAGE_SWITCH_TARGET_MISSING")),
        )
        monkeypatch.setattr(cli_gm, "_restart_daemon", lambda timeout: restarts.append(timeout))

        with pytest.raises(RuntimeError, match="E_STAGE_SWITCH_TARGET_MISSING"):
            cli_gm._run_switch_with_restart(_switch_args("cfg.json", "graph.db"))
        assert restarts == [], "切换未成功时不得重启 daemon"


class TestRestartDaemon:
    """受控重启：stop/start 非 0 必须转成可识别的异常码。"""

    def test_stop_failure_raises(self, monkeypatch):
        from callwarden.cli import daemon_commands

        monkeypatch.setattr(daemon_commands, "run_daemon_command", lambda argv: 1)
        with pytest.raises(RuntimeError, match="E_DAEMON_STOP_FAILED"):
            cli_gm._restart_daemon(3.0)

    def test_start_failure_raises(self, monkeypatch):
        from callwarden.cli import daemon_commands

        codes = iter([0, 1])
        monkeypatch.setattr(daemon_commands, "run_daemon_command", lambda argv: next(codes))
        with pytest.raises(RuntimeError, match="E_DAEMON_START_FAILED"):
            cli_gm._restart_daemon(3.0)

    def test_success_runs_stop_then_start_with_wait(self, monkeypatch):
        from callwarden.cli import daemon_commands

        seen = []

        def fake(argv):
            seen.append(list(argv))
            return 0

        monkeypatch.setattr(daemon_commands, "run_daemon_command", fake)
        cli_gm._restart_daemon(7.5)
        assert seen[0] == ["stop"]
        assert seen[1][0] == "start" and "--wait" in seen[1]
        assert seen[1][seen[1].index("--wait") + 1] == "7.5"


class TestCliSurface:
    """switch 的 --restart 是可选开关，默认路径仍是纯 RPC 透传。"""

    def test_switch_without_restart_is_pure_rpc(self, monkeypatch):
        calls = []
        monkeypatch.setattr(
            cli_gm, "call_daemon",
            lambda method, params, op_class="READ_ONLY": calls.append((method, op_class)) or {},
        )
        rc = cli_gm.run_graph_model_command(
            ["migration", "switch", "--config", "cfg.json", "--graph", "graph.db", "--json"]
        )
        assert rc == 0
        assert calls == [("graph_model.migration.switch", "PROTECTED_MUTATION")]

    def test_switch_with_restart_dispatches_orchestrator(self, monkeypatch):
        seen = []
        monkeypatch.setattr(
            cli_gm, "_run_switch_with_restart",
            lambda args: seen.append((args.config_path, args.graph_path)) or 0,
        )
        rc = cli_gm.run_graph_model_command(
            ["migration", "switch", "--config", "cfg.json", "--graph", "graph.db",
             "--restart", "--json"]
        )
        assert rc == 0
        assert seen == [("cfg.json", "graph.db")]
