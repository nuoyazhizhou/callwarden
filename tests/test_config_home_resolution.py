"""CG-D1K：Python `config.py` 的 home 根解析必须与 Rust/autostart/部署脚本一致。

覆盖 `config.py:_resolve_user_home()` 的优先级
`CALLWARDEN_HOME > USERPROFILE > HOME > HOMEDRIVE+HOMEPATH`，
以及由它派生的 `USER_HOME` / `CALLWARDEN_DIR` / `DB_PATH`。

`USER_HOME` / `DB_PATH` 是 import 期常量，进程内 monkeypatch 环境变量不会让它们
重新求值；因此这里用子进程做端到端探针，避免 `importlib.reload` 污染同进程其它
测试（conftest 的 `_isolate_db_path` 依赖模块属性）。
"""
import json
import os
import re
import subprocess
import sys
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parents[1]
HOME_ENV_KEYS = ("CALLWARDEN_HOME", "USERPROFILE", "HOME", "HOMEDRIVE", "HOMEPATH")
PROBE = (
    "import json\n"
    "from callwarden import config\n"
    "print(json.dumps({\n"
    "    'user_home': config.USER_HOME,\n"
    "    'callwarden_dir': config.CALLWARDEN_DIR,\n"
    "    'db_path': config.DB_PATH,\n"
    "}))\n"
)


def _run_probe(updates):
    """在干净 home 环境下导入 config，返回 (returncode, stdout, stderr)。"""
    env = os.environ.copy()
    for key in HOME_ENV_KEYS:
        env.pop(key, None)
    env.update(updates)
    proc = subprocess.run(
        [sys.executable, "-c", PROBE],
        cwd=str(ROOT),
        env=env,
        capture_output=True,
        text=True,
        encoding="utf-8",
    )
    return proc.returncode, proc.stdout, proc.stderr


def _probe_paths(updates):
    code, out, err = _run_probe(updates)
    assert code == 0, err
    payload = json.loads(out.strip().splitlines()[-1])
    # 三个常量必须由同一个 home 根派生，禁止各自独立解析。
    assert payload["callwarden_dir"] == os.path.join(
        payload["user_home"], ".callwarden")
    assert payload["db_path"] == os.path.join(
        payload["callwarden_dir"], "callwarden.db")
    return payload


def test_db_path_prefers_callwarden_home(tmp_path):
    """`CALLWARDEN_HOME` 优先于 USERPROFILE/HOME（四方一致的核心断言）。"""
    preferred = tmp_path / "preferred-home"
    other = tmp_path / "other-home"
    payload = _probe_paths({
        "CALLWARDEN_HOME": str(preferred),
        "USERPROFILE": str(other),
        "HOME": str(other),
    })
    assert payload["user_home"] == os.path.normpath(str(preferred))
    assert payload["db_path"] == os.path.join(
        str(preferred), ".callwarden", "callwarden.db")


def test_db_path_trims_callwarden_home(tmp_path):
    """`CALLWARDEN_HOME` 首尾空白必须 trim 后再用（与 Rust/autostart 同口径）。"""
    preferred = tmp_path / "trimmed-home"
    payload = _probe_paths({
        "CALLWARDEN_HOME": "  {0}  ".format(preferred),
        "USERPROFILE": str(tmp_path / "other-home"),
    })
    assert payload["user_home"] == os.path.normpath(str(preferred))


def test_blank_callwarden_home_falls_back_to_platform_home(tmp_path):
    """空白 `CALLWARDEN_HOME` 视为未设置，回退 USERPROFILE/HOME。"""
    fallback = tmp_path / "fallback-home"
    payload = _probe_paths({
        "CALLWARDEN_HOME": "   ",
        "USERPROFILE": str(fallback),
        "HOME": str(fallback),
    })
    assert payload["user_home"] == os.path.normpath(str(fallback))
    assert payload["db_path"] == os.path.join(
        str(fallback), ".callwarden", "callwarden.db")


@pytest.mark.skipif(
    sys.platform != "win32",
    reason="POSIX expanduser 会回退 pwd 数据库，主目录不可能全缺失",
)
def test_missing_all_home_env_fails_closed():
    """四个 home 来源全缺失时仍 fail-closed，拒绝落盘 CWD\\~。"""
    code, out, err = _run_probe({})
    assert code != 0
    assert "无法确定用户主目录" in err
    assert out.strip() == ""


@pytest.mark.skipif(
    sys.platform != "win32",
    reason="依赖 Windows expanduser 无法展开 '~' 的行为",
)
def test_abnormal_callwarden_home_fails_closed():
    """`CALLWARDEN_HOME='~'` 无法展开时必须报错，而不是写 CWD\\~。"""
    code, out, err = _run_probe({"CALLWARDEN_HOME": "~"})
    assert code != 0
    assert re.search(r"CALLWARDEN_HOME 取值异常", err)
    assert out.strip() == ""


def test_bridge_manifest_uses_callwarden_dir_not_platform_home(
        tmp_path, monkeypatch):
    """CG-D1L：bridge manifest 从 CALLWARDEN_DIR 读取，不再重读 USERPROFILE/HOME。"""
    from callwarden import config

    cw_dir = tmp_path / "callwarden-root" / ".callwarden"
    cw_dir.mkdir(parents=True)
    platform_home = tmp_path / "platform-home"
    token_file = tmp_path / "bridge.token"
    (cw_dir / "bridge.manifest.json").write_text(
        json.dumps({
            "authority": "windows-host",
            "transport": "windows-bridge",
            "endpoint": "tcp://127.0.0.1:47001",
            "token_file": str(token_file),
        }),
        encoding="utf-8",
    )
    # 平台 home 下放一份“错误” manifest，证明实现不再读取它。
    (platform_home / ".callwarden").mkdir(parents=True)
    (platform_home / ".callwarden" / "bridge.manifest.json").write_text(
        json.dumps({
            "authority": "windows-host",
            "transport": "windows-bridge",
            "endpoint": "tcp://127.0.0.1:1",
        }),
        encoding="utf-8",
    )
    monkeypatch.setattr(config, "CALLWARDEN_DIR", str(cw_dir))
    monkeypatch.delenv("CW_BRIDGE_MANIFEST", raising=False)
    monkeypatch.setenv("USERPROFILE", str(platform_home))
    monkeypatch.setenv("HOME", str(platform_home))

    payload = config._read_bridge_manifest()
    assert payload["endpoint"] == "tcp://127.0.0.1:47001"
    assert payload["token_file"] == str(token_file)


def test_bridge_token_uses_callwarden_dir_not_platform_home(
        tmp_path, monkeypatch):
    """CG-D1L：默认 bridge token 从 CALLWARDEN_DIR 读取（与 manifest 同源）。"""
    from callwarden import config

    cw_dir = tmp_path / "callwarden-root" / ".callwarden"
    cw_dir.mkdir(parents=True)
    (cw_dir / "bridge.token").write_text("  secret-token\n", encoding="utf-8")
    platform_home = tmp_path / "platform-home"
    (platform_home / ".callwarden").mkdir(parents=True)
    (platform_home / ".callwarden" / "bridge.token").write_text(
        "wrong-token", encoding="utf-8")
    monkeypatch.setattr(config, "CALLWARDEN_DIR", str(cw_dir))
    monkeypatch.delenv("CW_BRIDGE_TOKEN_FILE", raising=False)
    monkeypatch.delenv("CW_BRIDGE_MANIFEST", raising=False)
    monkeypatch.setenv("USERPROFILE", str(platform_home))
    monkeypatch.setenv("HOME", str(platform_home))

    assert config.get_bridge_token() == "secret-token"


def test_shadow_diagnostics_path_uses_callwarden_dir(tmp_path, monkeypatch):
    """CG-D1L：shadow diagnostics 落在 CALLWARDEN_DIR 下，home 为空也不退化为 CWD。"""
    from callwarden import config

    cw_dir = tmp_path / "callwarden-root" / ".callwarden"
    monkeypatch.setattr(config, "CALLWARDEN_DIR", str(cw_dir))
    monkeypatch.setenv("CW_PARSE_MODE", "shadow")

    assert config.ParseMode.shadow_diagnostics_path() == os.path.join(
        str(cw_dir), "shadow_diagnostics")


if __name__ == "__main__":
    raise SystemExit(pytest.main([__file__, "-q"]))
