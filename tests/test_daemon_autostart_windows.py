"""daemon_autostart Windows 启动链：验证权威任务库注入（P2 复审项）。

第二轮独立复审指出：共享库测试只证明 Python DB 层共享，未覆盖 daemon autostart
注入链。本测试 mock `_start_daemon_windows` 的 subprocess.Popen，验证生产启动路径
确实通过环境变量 `CW_DAEMON_TASK_DB` 注入 Python 权威任务库（config.py:DB_PATH），
使 daemon 与 `cw task` CLI 共享同一套任务状态。
"""

import sys

import pytest

pytestmark = pytest.mark.skipif(
    sys.platform != "win32",
    reason="daemon_autostart Windows 分支注入链仅在 Windows 验证",
)


def test_start_daemon_windows_injects_authority_task_db(monkeypatch):
    """`_start_daemon_windows` 必须注入权威任务库，且注入值 == config.py:DB_PATH。"""
    from callwarden import config as cw_config
    from callwarden.server import daemon_autostart as da

    captured = {}

    monkeypatch.setattr(da, "_find_daemon_binary", lambda: r"C:\fake\cw-daemon.exe")

    class _FakeProc:
        pass

    def _fake_popen(cmd, **kwargs):
        captured["cmd"] = cmd
        captured["env"] = kwargs.get("env")
        return _FakeProc()

    monkeypatch.setattr(da.subprocess, "Popen", _fake_popen)

    # 单轨 HTTPS：`_start_daemon_windows()` 无参，且不得再传 `--socket`（daemon 自行监听）
    ok = da._start_daemon_windows()
    assert ok is True
    assert captured["cmd"] == [r"C:\fake\cw-daemon.exe"]
    assert not any(str(x).startswith("--socket") for x in captured["cmd"]), (
        "单轨 HTTPS 下不应再传 --socket/pipe 参数"
    )
    assert captured["env"] is not None, "Popen 未传递 child_env"
    assert captured["env"].get("CW_DAEMON_TASK_DB") == cw_config.DB_PATH, (
        f"daemon 启动未注入权威任务库：CW_DAEMON_TASK_DB={captured['env'].get('CW_DAEMON_TASK_DB')!r}，"
        f"期望 {cw_config.DB_PATH!r}"
    )


# ---------------------------------------------------------------------------
# C2/C3（daemon-liveness T-1795912295988-d2241a30 step#2 fix）
# ---------------------------------------------------------------------------


@pytest.fixture()
def broker_runtime_tmp(monkeypatch, tmp_path):
    """隔离中介/降级事件的 runtime 目录到 tmp_path（生产模块实例）。"""
    import callwarden.server.host_process_registry as hpr_prod
    monkeypatch.setattr(hpr_prod, "_RUNTIME_DIR", str(tmp_path))
    return tmp_path


def _raise_winerror(cmd, **kwargs):
    err = OSError("breakaway denied")
    err.winerror = 5
    raise err


def test_winerror_5_goes_to_broker_never_degrade(monkeypatch, broker_runtime_tmp):
    """C3/AC-02-1：winerror=5 走中介，不存在无 breakaway 的 Popen 降级回落。"""
    from callwarden.server import daemon_autostart as da

    popen_calls = []

    def _fake_popen_denied(cmd, **kwargs):
        popen_calls.append(kwargs.get("creationflags"))
        err = OSError("access denied")
        err.winerror = 5
        raise err

    broker_calls = []

    class _FakeBrokerProc:
        pid = 66666

    def _fake_broker(cmd, env):
        broker_calls.append((list(cmd), dict(env)))
        return _FakeBrokerProc()

    monkeypatch.setattr(da.subprocess, "Popen", _fake_popen_denied)
    monkeypatch.setattr(da, "_spawn_via_broker_win32", _fake_broker)

    cmd = [r"C:\fake\cw-daemon.exe", "--http-bind", "127.0.0.1:6374"]
    proc = da._popen_detached_win32(cmd, {"CW_DAEMON_TRANSPORT": "http"})

    assert proc.pid == 66666
    assert len(popen_calls) == 1, (
        f"winerror=5 只应有一次 breakaway Popen，绝无降级重试: {popen_calls}")
    assert popen_calls[0] & da.CREATE_BREAKAWAY_FROM_JOB
    assert len(broker_calls) == 1, "winerror=5 应改走中介启动"
    assert broker_calls[0][0] == cmd
    assert broker_calls[0][1] == {"CW_DAEMON_TRANSPORT": "http"}


def test_winerror_5_broker_unavailable_fails_closed(monkeypatch, broker_runtime_tmp):
    """C3/AC-02-1：中介不可用 → 结构化显式失败（fail-closed），不降级不连坐。"""
    from callwarden.server import daemon_autostart as da

    popen_calls = []

    def _fake_popen_denied(cmd, **kwargs):
        popen_calls.append(kwargs.get("creationflags"))
        err = OSError("access denied")
        err.winerror = 5
        raise err

    def _broker_down(cmd, env):
        raise OSError("WMI 与 schtasks 均不可用")

    monkeypatch.setattr(da.subprocess, "Popen", _fake_popen_denied)
    monkeypatch.setattr(da, "_spawn_via_broker_win32", _broker_down)

    with pytest.raises(OSError) as exc_info:
        da._popen_detached_win32([r"C:\fake\cw-daemon.exe"], {})
    msg = str(exc_info.value)
    assert "fail-closed" in msg or "中介" in msg, f"应结构化失败: {msg}"
    assert len(popen_calls) == 1, (
        f"中介失败后绝不应回落 Popen 降级: {popen_calls}")


def test_winerror_801_degrade_compat_with_event(monkeypatch, broker_runtime_tmp):
    """C3/AC-02-4：801（不在 job 中）保留降级重试 + C1 事件落盘 downgraded=True。"""
    import json

    from callwarden.server import daemon_autostart as da

    popen_calls = []

    class _FakeProc:
        pid = 54321

    def _fake_popen_denied_once(cmd, **kwargs):
        popen_calls.append(kwargs.get("creationflags"))
        if len(popen_calls) == 1:
            err = OSError("not in job")
            err.winerror = 801
            raise err
        return _FakeProc()

    monkeypatch.setattr(da.subprocess, "Popen", _fake_popen_denied_once)

    proc = da._popen_detached_win32([r"C:\fake\cw-daemon.exe"], {})
    assert proc.pid == 54321
    assert len(popen_calls) == 2, f"801 应降级重试两次 Popen: {popen_calls}"
    assert popen_calls[0] & da.CREATE_BREAKAWAY_FROM_JOB
    assert not (popen_calls[1] & da.CREATE_BREAKAWAY_FROM_JOB)

    events_path = broker_runtime_tmp / "degrade-events.jsonl"
    rec = json.loads(events_path.read_text(encoding="utf-8").strip())
    assert rec["winerror"] == 801
    assert rec["downgraded"] is True


def test_broker_wmi_success_returns_popen_like(monkeypatch, broker_runtime_tmp):
    """C2：WMI 中介成功 → 返回 Popen 兼容对象（至少含 .pid），PS 层 mock。"""
    import re

    from callwarden.server import daemon_autostart as da

    def fake_run_ps(script, timeout):
        # 模拟 PS 中介脚本：从脚本中取结果路径并写入成功结果
        m = re.search(r"\$resultPath = '([^']+)'", script)
        assert m, "脚本应包含结果路径"
        with open(m.group(1), "w", encoding="utf-8") as fh:
            fh.write("OK|42424|11111")

    monkeypatch.setattr(da, "_run_powershell_script", fake_run_ps)

    proc = da._spawn_via_broker_win32(
        [r"C:\fake\cw-daemon.exe", "--http-bind", "127.0.0.1:6374"],
        {"CW_DAEMON_TRANSPORT": "http"})
    assert proc.pid == 42424
    assert proc.method == "wmi"


def test_broker_falls_back_to_schtasks_when_wmi_fails(monkeypatch, broker_runtime_tmp):
    """C2：WMI 不可用 → 切 schtasks 备选；schtasks 成功即返回。"""
    import re

    from callwarden.server import daemon_autostart as da

    def wmi_down(cmd, env):
        raise OSError("WMI 被组策略禁用")

    def fake_run_ps(script, timeout):
        m = re.search(r"\$resultPath = '([^']+)'", script)
        assert m
        with open(m.group(1), "w", encoding="utf-8") as fh:
            fh.write("OK|42425|0")

    monkeypatch.setattr(da, "_spawn_via_wmi_win32", wmi_down)
    monkeypatch.setattr(da, "_run_powershell_script", fake_run_ps)

    proc = da._spawn_via_broker_win32([r"C:\fake\cw-daemon.exe"], {})
    assert proc.pid == 42425
    assert proc.method == "schtasks"


def test_broker_both_unavailable_raises_structured(monkeypatch, broker_runtime_tmp):
    """C2：WMI 与 schtasks 均不可用 → 结构化 OSError，绝不回落 Popen。"""
    from callwarden.server import daemon_autostart as da

    popen_calls = []
    monkeypatch.setattr(
        da.subprocess, "Popen",
        lambda cmd, **k: popen_calls.append(cmd) or (_ for _ in ()).throw(
            OSError("should not reach")))

    def wmi_down(cmd, env):
        raise OSError("wmi down")

    def sch_down(cmd, env):
        raise OSError("schtasks down")

    monkeypatch.setattr(da, "_spawn_via_wmi_win32", wmi_down)
    monkeypatch.setattr(da, "_spawn_via_schtasks_win32", sch_down)

    with pytest.raises(OSError) as exc_info:
        da._spawn_via_broker_win32([r"C:\fake\cw-daemon.exe"], {})
    msg = str(exc_info.value)
    assert "wmi down" in msg and "schtasks down" in msg, f"应携带两级错误: {msg}"
    assert popen_calls == [], "中介全失败绝不应回落 Popen"


def test_broker_ps_scripts_are_ascii_with_placeholders():
    """C2 设计约束：PS 模板纯 ASCII（stdin OEM 解码安全）+ 占位符齐备。"""
    from callwarden.server import daemon_autostart as da

    for template in (da._BROKER_WMI_PS_TEMPLATE, da._BROKER_SCHTASKS_PS_TEMPLATE):
        template.encode("ascii")  # 非 ASCII 字符会抛 UnicodeEncodeError
        assert "__SPEC_B64__" in template
        assert "__RESULT_PATH__" in template
    assert "Win32_Process" in da._BROKER_WMI_PS_TEMPLATE
    assert "schtasks" in da._BROKER_SCHTASKS_PS_TEMPLATE


def test_broker_spec_quotes_cmdline_and_filters_env():
    """C2：spec 构造——CRT 引号规则 + 非法 env 项过滤。"""
    from callwarden.server import daemon_autostart as da

    spec = da._build_broker_spec(
        [r"C:\Program Files\cw-daemon.exe", "--http-bind", "127.0.0.1:6374"],
        {"A": "B", "BAD": "x\ny", "EQ": None},
        r"C:\log\d.log")
    # 含空格路径按 CRT 规则加引号
    assert spec["cmdline"].startswith('"C:\\Program Files\\cw-daemon.exe"')
    assert spec["env_pairs"] == ["A=B"]  # 换行值/None 被过滤
    assert spec["image_name"] == "cw-daemon.exe"
    # cmd /c 包装含日志重定向
    assert ">>" in spec["schtasks_tr"]


def test_refresh_script_broker_and_logpath_wiring():
    """C5/AC-02-3：refresh 脚本静态断言——5 走中介不直接 throw；LogPath 真正接线。"""
    import os

    script_path = os.path.join(os.path.dirname(__file__), "..",
                               "scripts", "refresh_shared_runtime.ps1")
    with open(script_path, "r", encoding="utf-8-sig") as fh:
        src = fh.read()
    # winerror=5 分支改走 WMI 中介（不再直接 throw 吞掉部署）
    assert "Start-DaemonViaWmiBroker" in src, "缺少 WMI 中介函数"
    assert "elseif ($err -eq 5)" in src, "缺少 5 分支改走中介"
    # LogPath 接线：可继承句柄 + STARTF_USESTDHANDLES + std 句柄重定向
    assert "STARTF_USESTDHANDLES" in src or "0x100  # STARTF_USESTDHANDLES" in src, (
        "$LogPath 未接线（STARTF_USESTDHANDLES 缺失）")
    assert "hStdOutput" in src and "hStdError" in src, "$LogPath 未接线（std 句柄缺失）"
    assert "CreateFile" in src, "$LogPath 未接线（可继承句柄缺失）"
    # 中介路径日志重定向（cmd /c 包装）+ 显式失败语义
    assert "cmd.exe /c" in src, "中介路径缺 cmd /c 日志重定向包装"
    assert "fail-closed" in src, "中介失败应显式 fail-closed（不静默降级）"


def test_breakaway_fallback_set_only_801_regression_lock():
    """回归锁：降级集合只服务 801（ERROR_NOT_IN_JOB）。

    winerror=5 已由 C3 中介分支在 _popen_detached_win32 中前置拦截；若 5 被重新
    加入集合，会回到静默降级连坐路径，本测试须失败。
    """
    from server import daemon_autostart

    assert daemon_autostart._WIN32_BREAKAWAY_FALLBACK_ERRORS == frozenset({801})
