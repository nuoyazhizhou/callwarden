"""daemon_autostart Windows 启动链：验证权威任务库注入（P2 复审项）。

第二轮独立复审指出：共享库测试只证明 Python DB 层共享，未覆盖 daemon autostart
注入链。本测试 mock `_start_daemon_windows` 的 subprocess.Popen，验证生产启动路径
通过环境变量 `CW_DAEMON_TASK_DB` 注入 Python 权威任务库（config.py:DB_PATH），
使 daemon 与 `cw task` CLI 共享同一套任务状态。

阶段 3 缺陷修复（T-1796368918742-9733db08）后语义收窄为「配置未显式声明
`task_db_path` 时才注入」：配置是 daemon 的权威来源，无条件的 env 注入会把
`task_db_path` 的切换（如改指治理库）永久压掉。两类分支均由本文件覆盖。
"""

import json
import sys

import pytest

pytestmark = pytest.mark.skipif(
    sys.platform != "win32",
    reason="daemon_autostart Windows 分支注入链仅在 Windows 验证",
)


def _write_daemon_config(tmp_path, payload) -> str:
    """写一份隔离的 daemon 配置，返回其路径（经 CW_DAEMON_CONFIG 注入）。"""
    cfg_path = tmp_path / "daemon.json"
    cfg_path.write_text(json.dumps(payload), encoding="utf-8")
    return str(cfg_path)


def _capture_popen(monkeypatch):
    """拦截 `_start_daemon_windows` 的 Popen，返回 captured 字典。"""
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
    return captured


def test_start_daemon_windows_injects_authority_task_db(monkeypatch, tmp_path):
    """配置未声明 task_db_path 时，注入值必须 == config.py:DB_PATH。"""
    from callwarden import config as cw_config
    from callwarden.server import daemon_autostart as da

    cfg_path = _write_daemon_config(tmp_path, {"socket_path": "C:\\fake\\daemon.sock"})
    monkeypatch.setenv("CW_DAEMON_CONFIG", cfg_path)
    monkeypatch.delenv("CW_DAEMON_TASK_DB", raising=False)
    captured = _capture_popen(monkeypatch)

    # 单轨 HTTPS：不得再传 `--socket`（daemon 自行监听）
    ok = da._start_daemon_windows()
    assert ok is True
    assert captured["cmd"] == [r"C:\fake\cw-daemon.exe"]
    assert not any(str(x).startswith("--socket") for x in captured["cmd"]), (
        "单轨 HTTPS 下不应再传 --socket/pipe 参数"
    )
    assert captured["env"] is not None, "Popen 未传递 child_env"
    assert captured["env"].get("CW_DAEMON_TASK_DB") == cw_config.DB_PATH, (
        f"配置未声明 task_db_path 时未注入权威任务库："
        f"CW_DAEMON_TASK_DB={captured['env'].get('CW_DAEMON_TASK_DB')!r}，"
        f"期望 {cw_config.DB_PATH!r}"
    )


def test_start_daemon_windows_respects_config_declared_task_db(monkeypatch, tmp_path):
    """配置已显式声明 task_db_path 时，注入值必须是配置值（不得是历史默认值）。"""
    from callwarden import config as cw_config
    from callwarden.server import daemon_autostart as da

    declared = str(tmp_path / "governance.db")
    cfg_path = _write_daemon_config(tmp_path, {"task_db_path": declared})
    monkeypatch.setenv("CW_DAEMON_CONFIG", cfg_path)
    monkeypatch.delenv("CW_DAEMON_TASK_DB", raising=False)
    captured = _capture_popen(monkeypatch)

    assert da._start_daemon_windows() is True
    assert captured["env"] is not None
    assert captured["env"].get("CW_DAEMON_TASK_DB") == declared, (
        "配置已声明 task_db_path 时仍注入历史默认值，会使配置切换被 env 永久压过"
    )
    assert captured["env"].get("CW_DAEMON_TASK_DB") != cw_config.DB_PATH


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


def test_breakaway_fallback_errors_narrowed_to_801():
    """F-3（T-1795947803585-13de2d74）：降级集只服务 801；5 必须由中介分支拦截。

    回归锁：若有人把 5 重新加入集合，winerror=5 会在 C3 中介分支之后再次命中
    降级分支，复活「无 breakaway 的 Popen 降级」连坐路径。
    """
    from callwarden.server import daemon_autostart as da

    assert da._WIN32_BREAKAWAY_FALLBACK_ERRORS == frozenset({801}), (
        "降级集合只能是 {801}；5 属于 C3 中介 fail-closed 路径，不得静默降级"
    )
    assert 5 not in da._WIN32_BREAKAWAY_FALLBACK_ERRORS
    assert 801 in da._WIN32_BREAKAWAY_FALLBACK_ERRORS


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
    """C5/AC-02-3：refresh 脚本静态断言——5 走中介不直接 throw；WMI 直启接线锁定。

    stale 修正（REQ-PYTEST-BASELINE step#3，2026-12-02）：daemon 演进后 WMI 中介
    已改为直接派生二进制本体（84625be：真实部署实证 cmd.exe /c 多层引号嵌套
    导致 daemon 未被派生、无启动日志，evidence 20261201-013951）。$LogPath 在
    WMI 路径保留签名但不参与启动（WMI 无法传句柄），诊断改由 Endpoint RPC 与
    manifest 承担。本测试从「锁旧 shell 包装 + 日志重定向接线」改为「锁新直启
    接线 + 旧多层嵌套反回归」，语义不弱化。
    """
    import os

    script_path = os.path.join(os.path.dirname(__file__), "..",
                               "scripts", "refresh_shared_runtime.ps1")
    with open(script_path, "r", encoding="utf-8-sig") as fh:
        src = fh.read()
    # winerror=5 分支改走 WMI 中介（不再直接 throw 吞掉部署）
    assert "Start-DaemonViaWmiBroker" in src, "缺少 WMI 中介函数"
    assert "elseif ($err -eq 5)" in src, "缺少 5 分支改走中介"
    # CreateProcess 路径的 $LogPath 接线：可继承句柄 + STARTF_USESTDHANDLES + std 句柄重定向
    assert "STARTF_USESTDHANDLES" in src or "0x100  # STARTF_USESTDHANDLES" in src, (
        "$LogPath 未接线（STARTF_USESTDHANDLES 缺失）")
    assert "hStdOutput" in src and "hStdError" in src, "$LogPath 未接线（std 句柄缺失）"
    assert "CreateFile" in src, "$LogPath 未接线（可继承句柄缺失）"
    # WMI 中介直启接线（84625be 策略）：二进制本体直派，无 shell、无引号嵌套
    assert "([wmiclass]'Win32_Process').Create($CmdLine" in src, (
        "WMI 中介缺直启接线（Win32_Process.Create($CmdLine)）")
    # 旧多层嵌套反回归：cmd.exe /c "$inner" 包装与 >> "$LogPath" 重定向不得回归
    # （真实部署实证：包装层导致 daemon 未派生、无日志、ping 恒 E_HTTP_MANIFEST_STALE）
    assert 'cmd.exe /c `"$inner`"' not in src, (
        "WMI 中介不得回归 cmd.exe /c \"$inner\" shell 包装（多层引号嵌套已实证破坏部署）")
    assert '>> `"$LogPath`" 2>&1' not in src, (
        "WMI 中介不得回归 >> \"$LogPath\" 重定向（WMI 无法传句柄）")
    # 显式失败语义：WMI 直启失败必须 fail-closed 抛错，不静默降级
    assert "fail-closed" in src, "中介失败应显式 fail-closed（不静默降级）"


def test_breakaway_fallback_set_only_801_regression_lock():
    """回归锁：降级集合只服务 801（ERROR_NOT_IN_JOB）。

    winerror=5 已由 C3 中介分支在 _popen_detached_win32 中前置拦截；若 5 被重新
    加入集合，会回到静默降级连坐路径，本测试须失败。
    """
    from server import daemon_autostart

    assert daemon_autostart._WIN32_BREAKAWAY_FALLBACK_ERRORS == frozenset({801})


# ---------------------------------------------------------------------------
# F-4（T-1795947804163-364dfa60）：cmd 包装多层引号边界矩阵
# ---------------------------------------------------------------------------
#
# 已知残余风险（终审备查，不属本矩阵回归锁）：cmd.exe 对双引号字符串内的
# `%VAR%` 仍做环境变量展开；本仓库 daemon 路径/日志路径不含 `%字面量%` 形态，
# 且 WMI 中介 spec 走 base64 注入、env 过滤换行，故判风险低。若未来路径可能
# 含 `%...%`，必须单独立项处理，不能靠 `_quote_win32_arg`（它是 CRT 规则，
# 不负责 cmd.exe 元字符）。

_QUOTE_MATRIX = [
    # 无特殊字符
    r"C:\daemon\cw-daemon.exe",
    # 空格
    r"C:\Program Files\cw-daemon.exe",
    r"C:\Program Files (x86)\call warden\cw-daemon.exe",
    # cmd 元字符（CRT 层不加引号，交给外层 cmd 包装处理）
    r"C:\tools\a&b\cw-daemon.exe",
    r"C:\tools\a^b\cw-daemon.exe",
    r"C:\tools\100%\cw-daemon.exe",
    # 中文路径
    r"C:\工具\守护进程\cw-daemon.exe",
    # 尾随反斜杠（1 个 / 2 个）
    "C:\\tools\\trailing\\",
    "C:\\tools\\trailing\\\\",
    # 空参数
    "",
]


def test_quote_win32_arg_escapes_embedded_quote():
    """内嵌引号必须整体加引号并转义为 `\\"`（CRT 规则）。

    不能与 `subprocess.list2cmdline` 对照：后者对「只含引号、无空格」的参数
    不加外层引号（已知实现缺口），而本仓库的 C3 实现会加，属刻意更强契约。
    """
    from callwarden.server import daemon_autostart as da

    assert da._quote_win32_arg('C:\\tools\\quote"inside\\cw-daemon.exe') == (
        '"C:\\tools\\quote\\"inside\\cw-daemon.exe"'
    )


def test_quote_win32_arg_matches_crt_reference_matrix():
    """`_quote_win32_arg` 必须与 CRT 规则（stdlib list2cmdline）逐字节一致。"""
    import subprocess

    from callwarden.server import daemon_autostart as da

    for arg in _QUOTE_MATRIX:
        expected = subprocess.list2cmdline([arg])
        actual = da._quote_win32_arg(arg)
        assert actual == expected, (
            f"CRT 引号规则不一致 arg={arg!r}: got {actual!r}, expected {expected!r}")


def test_quote_win32_arg_leaves_cmd_metachars_unquoted():
    """`& ^ %` 与中文不触发 CRT 引号（无空格/引号），由外层 cmd 包装负责。"""
    from callwarden.server import daemon_autostart as da

    for arg in (r"C:\tools\a&b\x.exe", r"C:\tools\a^b\x.exe",
                r"C:\tools\100%\x.exe", r"C:\工具\守护\x.exe"):
        assert da._quote_win32_arg(arg) == arg


def test_broker_spec_wrapper_quotes_special_log_paths():
    """`schtasks_tr` 的 cmd.exe /c 包装必须把含空格/元字符/中文/尾斜杠的日志路径加引号。"""
    from callwarden.server import daemon_autostart as da

    cmd = [r"C:\Program Files\cw-daemon.exe"]
    for log_path in (
        r"C:\logs dir\带 空格 & % 的 daemon.log",
        "C:\\logs dir\\trailing\\\\",
        r"C:\logs\plain.log",
    ):
        tr = da._build_broker_spec(cmd, {}, log_path)["schtasks_tr"]
        assert tr.startswith('cmd.exe /c "'), tr
        assert tr.endswith('2>&1"'), tr
        quoted_log = da._quote_win32_arg(log_path)
        assert quoted_log in tr, f"日志路径未按 CRT 规则加引号: {tr!r}"
        # 外层引号只允许由包装自身提供：内部引号必须成对（偶数）
        assert tr.count('"') % 2 == 0, f"包装引号未成对: {tr!r}"


def test_broker_env_pairs_reject_multiline_values():
    """env 过滤：换行/回车值必须被剔除（base64 注入前的注入面收窄）。"""
    from callwarden.server import daemon_autostart as da

    pairs = da._broker_env_pairs({
        "OK": "1",
        "CRLF": "a\r\nb",
        "LF": "a\nb",
        "BADKEY\n": "x",
        "NONE": None,
    })
    assert pairs == ["OK=1"], pairs


def test_ps_single_quoted_roundtrip():
    """`_ps_single_quoted` 单引号翻倍后可无损还原。"""
    from callwarden.server import daemon_autostart as da

    for value in (r"C:\plain\path.txt", r"C:\it's here\a.log",
                  "含 中文 ' 引号' 的路径", ""):
        quoted = da._ps_single_quoted(value)
        assert quoted.startswith("'") and quoted.endswith("'")
        inner = quoted[1:-1]
        assert inner.replace("''", "'") == value, f"PS 单引号转义不可逆: {value!r}"


# ---------------------------------------------------------------------------
# F-4 step#0（T-1795947804163-364dfa60）：Windows 路径边界用例矩阵
# ---------------------------------------------------------------------------
#
# daemon-liveness 终审 F-4（低，备查项）转执行。本矩阵穷举 Windows 路径常见
# 边界类别，对「Python 侧包装构造」逐例断言（不启动真实 cmd.exe / PowerShell，
# 运行时展开语义不在本 step 范围）：
#   (1) CRT 引用 `_quote_win32_arg`
#   (2) PowerShell 单引号字面量 `_ps_single_quoted`
#   (3) WMI 中介 spec `_build_broker_spec` 的 cmdline / schtasks_tr
#
# 类别覆盖：无特殊字符 / 空格 / & / ^ / % / 中文 / 尾随反斜杠(1、2 个) /
# 内嵌引号 / 空串。

_F4_PATH_MATRIX = [
    ("plain",           r"C:\daemon\cw-daemon.exe"),
    ("space",           r"C:\Program Files\call warden\cw-daemon.exe"),
    ("amp",             r"C:\tools\a&b\cw-daemon.exe"),
    ("caret",           r"C:\tools\a^b\cw-daemon.exe"),
    ("percent",         r"C:\tools\100%\cw-daemon.exe"),
    ("cjk",             r"C:\工具\守护进程\cw-daemon.exe"),
    ("trailing_slash_1", "C:\\tools\\trailing\\"),
    ("trailing_slash_2", "C:\\tools\\trailing\\\\"),
    ("embedded_quote",  'C:\\q\\a"b\\cw-daemon.exe'),
    ("empty",           ""),
]

_F4_PATH_IDS = [kind for kind, _ in _F4_PATH_MATRIX]


@pytest.mark.parametrize("kind,path", _F4_PATH_MATRIX, ids=_F4_PATH_IDS)
def test_f4_ps_single_quoted_boundary_matrix(kind, path):
    """PS 单引号字面量：所有边界路径经单引号翻倍后可无损还原。"""
    from callwarden.server import daemon_autostart as da

    quoted = da._ps_single_quoted(path)
    assert quoted.startswith("'") and quoted.endswith("'"), (
        f"[{kind}] 未包裹单引号: {path!r} -> {quoted!r}")
    assert quoted[1:-1].replace("''", "'") == path, (
        f"[{kind}] PS 单引号转义不可逆: {path!r} -> {quoted!r}")


@pytest.mark.parametrize("kind,path", _F4_PATH_MATRIX, ids=_F4_PATH_IDS)
def test_f4_quote_win32_arg_boundary_matrix(kind, path):
    """CRT 引用：无内嵌引号与 stdlib list2cmdline 逐字节一致；内嵌引号按 CRT 转义。"""
    import re
    import subprocess

    from callwarden.server import daemon_autostart as da

    actual = da._quote_win32_arg(path)
    if '"' not in path:
        assert actual == subprocess.list2cmdline([path]), (
            f"[{kind}] CRT 规则不一致: {path!r} -> {actual!r}")
    else:
        # 内嵌引号路径必被整体加引号；`\"` 为 CRT 转义，还原后应等于原路径。
        assert actual.startswith('"') and actual.endswith('"'), (
            f"[{kind}] 内嵌引号未整体加引号: {actual!r}")
        restored = re.sub(r'\\([\\"])', r'\1', actual[1:-1])
        assert restored == path, (
            f"[{kind}] CRT 内嵌引号转义不可逆: {path!r} -> {actual!r}")


@pytest.mark.parametrize("kind,path", _F4_PATH_MATRIX, ids=_F4_PATH_IDS)
def test_f4_broker_cmdline_boundary_matrix(kind, path):
    """中介 spec.cmdline：每例均等于逐参数 CRT 引用后以空格拼接（含内嵌引号 exe）。"""
    from callwarden.server import daemon_autostart as da

    spec = da._build_broker_spec([path], {}, "")
    assert spec["cmdline"] == da._quote_win32_arg(path), (
        f"[{kind}] cmdline 未按 CRT 规则引用 exe 路径: {spec['cmdline']!r}")
    assert spec["cmdline"] == " ".join(da._quote_win32_arg(a) for a in [path]), (
        f"[{kind}] cmdline 拼接规则不一致")


# 日志路径不含空串：空日志路径走无重定向分支，不在本矩阵覆盖范围。
_F4_LOG_MATRIX = [item for item in _F4_PATH_MATRIX if item[0] != "empty"]
_F4_LOG_IDS = [kind for kind, _ in _F4_LOG_MATRIX]


@pytest.mark.parametrize("kind,log_path", _F4_LOG_MATRIX, ids=_F4_LOG_IDS)
def test_f4_broker_schtasks_tr_log_path_boundary_matrix(kind, log_path):
    """schtasks_tr 的 cmd.exe /c 包装：每例日志路径都按 CRT 规则引用且结构完整。"""
    from callwarden.server import daemon_autostart as da

    exe = r"C:\Program Files\cw-daemon.exe"
    tr = da._build_broker_spec([exe], {}, log_path)["schtasks_tr"]
    assert tr.startswith('cmd.exe /c "'), f"[{kind}] 缺 cmd.exe /c 包装: {tr!r}"
    assert tr.endswith('2>&1"'), f"[{kind}] 缺重定向收尾: {tr!r}"
    assert da._quote_win32_arg(log_path) in tr, (
        f"[{kind}] 日志路径未按 CRT 规则引用: {tr!r}")
    if '"' not in log_path:
        # 无内嵌引号时，外层引号只允许由包装自身提供，内部引号必须成对。
        assert tr.count('"') % 2 == 0, f"[{kind}] 包装引号未成对: {tr!r}"
    else:
        # 内嵌引号日志路径：CRT 引用产生 `\"` 转义形态；cmd.exe 对该形态的
        # 运行时解析语义（引号奇偶）未在本 step 验证，故只断言转义形态存在。
        assert '\\"' in tr, f"[{kind}] 内嵌引号未按 CRT 转义: {tr!r}"
