"""Req 7.8 / tasks 13.6: 安装器 git 版本检查测试

验证：
1. parse_git_version 兼容 Windows 后缀 / 纯净版本号 / 边界版本 / 垃圾输出
2. MIN_GIT_VERSION == (2, 36)
3. get_git_version 在 git 正常 / 异常退出 / OSError 时的行为
4. check_git_version 三种结果：满足 / 过旧 / 缺失
"""
from unittest import mock

from callwarden.install import (
    MIN_GIT_VERSION,
    CallWardenInstaller,
    get_git_version,
    parse_git_version,
)


def test_min_git_version_is_2_36():
    """Req 7.8：最低 git 版本为 2.36。"""
    assert MIN_GIT_VERSION == (2, 36)


def test_parse_git_version_windows_suffix():
    """Windows 版 git 输出带 .windows.N 后缀。"""
    assert parse_git_version("git version 2.45.0.windows.1") == (2, 45)


def test_parse_git_version_plain():
    """Linux 常见三段版本号。"""
    assert parse_git_version("git version 2.36.1") == (2, 36)
    assert parse_git_version("git version 2.30.1\n") == (2, 30)


def test_parse_git_version_boundary():
    """2.36 是边界：2.36.0 满足、2.35 不满足。"""
    assert parse_git_version("git version 2.36.0") == (2, 36)
    assert parse_git_version("git version 2.35.99") == (2, 35)


def test_parse_git_version_garbage():
    """空输出 / 非 git 输出 / 缺版本号 / 非数字版本均不可解析。"""
    assert parse_git_version("") is None
    assert parse_git_version("  \n") is None
    assert parse_git_version("not git output") is None
    assert parse_git_version("git version") is None
    assert parse_git_version("git version abc") is None
    assert parse_git_version("version 2.36.0") is None


def test_get_git_version_success():
    with mock.patch("subprocess.run") as m:
        m.return_value = mock.Mock(returncode=0, stdout="git version 2.40.0\n")
        assert get_git_version() == (2, 40)


def test_get_git_version_nonzero_exit():
    with mock.patch("subprocess.run") as m:
        m.return_value = mock.Mock(returncode=1, stdout="")
        assert get_git_version() is None


def test_get_git_version_oserror():
    """git 未安装（FileNotFoundError 是 OSError 子类）返回 None。"""
    with mock.patch("subprocess.run", side_effect=FileNotFoundError("git")):
        assert get_git_version() is None


def test_check_git_version_ok(capsys):
    installer = CallWardenInstaller()
    with mock.patch("callwarden.install.get_git_version", return_value=(2, 45)):
        assert installer.check_git_version() is True
    assert "2.45" in capsys.readouterr().out


def test_check_git_version_too_old(capsys):
    installer = CallWardenInstaller()
    with mock.patch("callwarden.install.get_git_version", return_value=(2, 30)):
        assert installer.check_git_version() is False
    out = capsys.readouterr().out
    assert "WARN" in out
    assert "2.36" in out


def test_check_git_version_missing(capsys):
    installer = CallWardenInstaller()
    with mock.patch("callwarden.install.get_git_version", return_value=None):
        assert installer.check_git_version() is False
    out = capsys.readouterr().out
    assert "WARN" in out
    assert "E_GIT_PROBE_FAILED" in out
