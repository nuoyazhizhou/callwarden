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


if __name__ == "__main__":
    raise SystemExit(pytest.main([__file__, "-q"]))
