"""H4C-1: compat worker 批量 read-only 基建扩展测试。

**stale 依据（B 桶 · INT-001 compat 面清零）**：默认 registry 清零后，
「批量 read_only 方法在生产 registry 中可取用」的旧断言失效；改为验证
`register_read_only_batch` 批量注册门，真实进程门退化为 method_not_found 断言。

**T-20.6（删除 Python 本地直连模式）**：`route_worker_call` 已随 local fallback
整删（daemon 单轨），其四态路由测试类（TestRouteWorkerCall）与 mock_route_env
fixture 一并移除；compat worker 的真实进程门由 TestRealDaemonCompatWorkerBatch
以隔离 daemon 覆盖（旧 compat RPC 名必 method_not_found）。

覆盖（派发单 T-1786713075422 要点 1/4）：
- registry 批量 read_only 注册（register_read_only_batch + 模块级
  register_compat_routes 同步 RUST_COMPAT_ROUTE + 两端对齐门覆盖批量）；
- 真实进程门 TestRealDaemonCompatWorkerBatch：隔离 daemon + 生产
  HttpDaemonRpcClient，覆盖 worker 批量执行成功、超时、worker 缺失
  fail-closed（不得 skip）。

归类依据：http-daemon-mvp-compatibility-contract.md §3.3 worker 契约；
Rust 侧 http_server.rs COMPAT_ROUTE_WHITELIST 与 Python 侧
compat_registry.py RUST_COMPAT_ROUTE 由 validate_against_rust_route 对齐。
"""

from __future__ import annotations

import json
import os
import sqlite3
import subprocess
import sys
import time
from pathlib import Path

import pytest

_REPO_ROOT = Path(__file__).resolve().parent.parent
if str(_REPO_ROOT) not in sys.path:
    sys.path.insert(0, str(_REPO_ROOT))

from server import compat_registry as reg  # noqa: E402
from _w3_harness import inject_isolated_mtls_env, restore_w3_env  # noqa: E402
from callwarden.server.daemon_client import (  # noqa: E402
    HttpDaemonRpcClient,
)
from callwarden.server.daemon_protocol import DaemonRemoteError  # noqa: E402

# 白名单内方法名（历史 compat 名）与白名单外方法名。
# INT-001（T-1787322971676-e9aae4d4）：默认 registry 已清零（server/
# compat_registry.py:174-220 返回空 CompatRegistry()，RUST_COMPAT_ROUTE={}），
# stats_top_files 已迁 rust_native，不再是 python_compat 方法。
# TestRealDaemonCompatWorkerBatch 以旧 compat RPC 名调用真实 daemon，验证
# 退役门（必 method_not_found，不回退本地 SQLite）。
WHITELISTED_METHOD = "stats_top_files"
WHITELISTED_METHOD2 = "stats_top_files"


# ============================================================
# 1. registry 批量 read_only 注册（要点 1）
# ============================================================


def _handler(ctx):
    return {"ok": True}


class TestRegistryReadOnlyBatch:
    """register_read_only_batch 批量注册 read_only 方法（fail-closed 校验不变）。"""

    def test_batch_registers_multiple_read_only_methods(self):
        r = reg.CompatRegistry()
        r.register_read_only_batch(
            {"sym_a": _handler, "sym_b": _handler},
            reg.SCOPE_WORKSPACE,
            "符号 read_only 白名单",
        )
        for m in ("sym_a", "sym_b"):
            assert r.is_compat_method(m)
            assert r.operation_class(m) == reg.READ_ONLY
            assert r.workspace_scope(m) == reg.SCOPE_WORKSPACE
        assert len(r) == 2

    def test_batch_empty_raises(self):
        r = reg.CompatRegistry()
        with pytest.raises(ValueError):
            r.register_read_only_batch({}, reg.SCOPE_WORKSPACE, "d")

    def test_batch_invalid_scope_raises(self):
        r = reg.CompatRegistry()
        with pytest.raises(ValueError):
            r.register_read_only_batch(
                {"sym_a": _handler}, reg.SCOPE_NONE, "d"
            )
        with pytest.raises(ValueError):
            r.register_read_only_batch(
                {"sym_a": _handler}, "bogus_scope", "d"
            )

    def test_batch_conflicts_with_existing_method_raises(self):
        r = reg.CompatRegistry()
        r.register_read_only_batch(
            {"sym_a": _handler}, reg.SCOPE_WORKSPACE, "d"
        )
        with pytest.raises(ValueError):
            r.register_read_only_batch(
                {"sym_a": _handler, "sym_b": _handler},
                reg.SCOPE_SNAPSHOT,
                "d",
            )


class TestRegisterCompatRoutes:
    """模块级 register_compat_routes 同步 RUST_COMPAT_ROUTE（两端对齐门覆盖批量）。"""

    def test_batch_syncs_rust_route_and_aligned(self, monkeypatch):
        # 隔离全局状态：默认 registry 与 RUST_COMPAT_ROUTE 换新，避免污染
        # 既有测试（test_default_registry_has_two_methods 等）。
        monkeypatch.setattr(reg, "_DEFAULT_REGISTRY", reg.CompatRegistry())
        monkeypatch.setattr(reg, "RUST_COMPAT_ROUTE", {})
        reg.register_compat_routes(
            {"sym_a": _handler, "sym_b": _handler},
            reg.SCOPE_WORKSPACE,
            "符号 read_only 白名单",
        )
        # RUST_COMPAT_ROUTE 已同步为 read_only
        assert reg.RUST_COMPAT_ROUTE["sym_a"] == reg.READ_ONLY
        assert reg.RUST_COMPAT_ROUTE["sym_b"] == reg.READ_ONLY
        # compat_route 镜像语义：批量注册后返回 read_only
        assert reg.compat_route("sym_a") == reg.READ_ONLY
        # 两端对齐门：registry 与 RUST_COMPAT_ROUTE 完全一致
        result = reg.validate_against_rust_route()
        assert result["aligned"] is True
        assert result["missing"] == []
        assert result["extra"] == []
        assert result["mismatch"] == {}

    def test_batch_unknown_method_still_none(self, monkeypatch):
        # fail-closed 语义不变：未注册方法 compat_route 返回 None
        monkeypatch.setattr(reg, "_DEFAULT_REGISTRY", reg.CompatRegistry())
        monkeypatch.setattr(reg, "RUST_COMPAT_ROUTE", {})
        reg.register_compat_routes({"sym_a": _handler}, reg.SCOPE_WORKSPACE, "d")
        assert reg.compat_route("sym_a") == reg.READ_ONLY
        assert reg.compat_route("no_such_method") is None

    def test_batch_with_existing_whitelist_method_raises(self, monkeypatch):
        # 批量注册方法名与默认 registry 冲突 → 复用 register 的重复校验。
        # INT-001 后默认 registry 已清零（server/compat_registry.py:174-220），
        # 需先注入同名方法制造冲突；重复校验见 compat_registry.py:96-97。
        monkeypatch.setattr(reg, "RUST_COMPAT_ROUTE", {})
        existing = reg.CompatRegistry()
        existing.register(
            WHITELISTED_METHOD, reg.READ_ONLY, reg.SCOPE_WORKSPACE, "d", _handler
        )
        monkeypatch.setattr(reg, "_DEFAULT_REGISTRY", existing)
        with pytest.raises(ValueError):
            reg.register_compat_routes(
                {WHITELISTED_METHOD: _handler},
                reg.SCOPE_WORKSPACE,
                "d",
            )


# ============================================================
# 3. 真实进程门（要点 4）：隔离 daemon + 生产 HttpDaemonRpcClient
# ============================================================

# 与 test_http_compat_worker.py 一致的 worker 种子库 schema（仅覆盖 worker 查询列）
MINIMAL_SCHEMA = """
CREATE TABLE IF NOT EXISTS file_instances (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    workspace_id INTEGER NOT NULL,
    rel_path TEXT NOT NULL,
    status TEXT DEFAULT 'pending'
);
CREATE TABLE IF NOT EXISTS symbols (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    file_instance_id INTEGER NOT NULL,
    name TEXT NOT NULL,
    kind TEXT NOT NULL,
    qualified_name TEXT DEFAULT '',
    start_line INTEGER NOT NULL,
    end_line INTEGER NOT NULL,
    has_comment INTEGER DEFAULT 0
);
"""

SAMPLE_ROWS = [
    # (workspace_id, rel_path, name, kind, qualified_name, start_line, end_line, has_comment)
    (1, "src/app.py", "run", "function", "app.run", 1, 5, 0),
    (1, "src/app.py", "helper", "function", "app.helper", 10, 15, 1),
    (1, "src/util.py", "parse", "function", "util.parse", 20, 30, 0),
    (1, "src/util.py", "Token", "class", "util.Token", 40, 60, 0),
    (2, "other/main.py", "main", "function", "main.main", 1, 9, 0),
]


def _seed_worker_db(home_dir: Path) -> str:
    """在隔离 USERPROFILE 下建 worker 可读的用户级种子库，返回 db 路径。"""
    db_file = home_dir / ".callwarden" / "callwarden.db"
    db_file.parent.mkdir(parents=True, exist_ok=True)
    conn = sqlite3.connect(str(db_file))
    try:
        conn.executescript(MINIMAL_SCHEMA)
        for (ws, rel, name, kind, qn, sl, el, hc) in SAMPLE_ROWS:
            conn.execute(
                "INSERT INTO file_instances (workspace_id, rel_path, status) VALUES (?, ?, 'parsed')",
                (ws, rel),
            )
            fi_id = conn.execute(
                "SELECT id FROM file_instances WHERE workspace_id=? AND rel_path=?",
                (ws, rel),
            ).fetchone()[0]
            conn.execute(
                """INSERT INTO symbols
                   (file_instance_id, name, kind, qualified_name, start_line, end_line, has_comment)
                   VALUES (?, ?, ?, ?, ?, ?, ?)""",
                (fi_id, name, kind, qn, sl, el, hc),
            )
        conn.commit()
    finally:
        conn.close()
    return str(db_file)


def _find_daemon_binary():
    """定位 current-HEAD 构建的 cw-daemon 二进制（与 H4B-C 真实进程门同源）。"""
    candidates = [
        os.path.join("rust_ext", "target", "debug", "cw-daemon.exe"),
        os.path.join("rust_ext", "target", "debug", "cw-daemon"),
        os.environ.get("CW_DAEMON_BIN", ""),
        os.path.join("runtime", "current", "cw-daemon.exe"),
    ]
    for c in candidates:
        if c and os.path.isfile(c):
            return os.path.abspath(c)
    return None


def _wait_manifest(data_root, proc, timeout=10.0):
    """等待隔离 daemon 发布 authority-scoped manifest（仅接受 pid 匹配当前进程）。

    H6 修复（9d6ca63，2026-08-15）后 manifest 固定写 `USERPROFILE/.callwarden/`
    （http_manifest_dir），隔离 daemon 的 USERPROFILE = data_root/userhome，
    故轮询 data_root/userhome/.callwarden；data_root 根目录不再有 manifest。
    """
    manifest_dir = os.path.join(data_root, "userhome", ".callwarden")
    deadline = time.time() + timeout
    while time.time() < deadline:
        if proc.poll() is not None:
            return None
        if os.path.isdir(manifest_dir):
            for f in os.listdir(manifest_dir):
                if f.startswith("http-daemon.") and f.endswith(".manifest.json"):
                    p = os.path.join(manifest_dir, f)
                    try:
                        m = json.loads(open(p, encoding="utf-8").read())
                    except (OSError, ValueError):
                        continue
                    if m.get("pid") == proc.pid:
                        return m
        time.sleep(0.2)
    return None


def _terminate(proc):
    """终止 daemon 进程（terminate 优先，兜底 kill），并还原 mTLS 身份 env。"""
    try:
        proc.terminate()
        proc.wait(timeout=5)
    except Exception:
        try:
            proc.kill()
        except Exception:
            pass
    restore_w3_env()


def _spawn_isolated_daemon(bin_path, data_root, http_bind, worker_script=None):
    """启动隔离 daemon（临时 task DB / registry / 管道 / USERPROFILE）。

    与 H4B-C _spawn_isolated_daemon 的差异：
    - USERPROFILE 重定向到隔离目录（daemon 与 worker 都按 config 解析
      ~/.callwarden/callwarden.db → 隔离种子库，不触碰真实用户数据库）；
    - 可注入 CW_COMPAT_WORKER_SCRIPT 指向缺失脚本，模拟 worker 缺失。
    """
    env = os.environ.copy()
    env["CW_DAEMON_DATA_ROOT"] = data_root
    env["CW_DAEMON_TASK_DB"] = os.path.join(data_root, "task.db")
    env["CW_DAEMON_REGISTRY_DB"] = os.path.join(data_root, "registry.db")
    env["CW_DAEMON_SOCKET"] = os.path.join(data_root, "pipe")
    env["CALLWARDEN_SKIP_AUTO_SETUP"] = "1"
    # 部署版 test_client_guard 对齐（db12813 只修 acceptance 版，本批收口内联 spawn）：
    # daemon env 剥 pytest 标记（服务不是测试客户端）+ 隔离根写 data_class=test。
    for _test_marker in ("PYTEST_CURRENT_TEST", "CW_TEST_MODE"):
        env.pop(_test_marker, None)
    with open(os.path.join(data_root, "data_root.json"), "w", encoding="utf-8") as _f:
        json.dump(
            {
                "data_class": "test",
                "created_by": "inline-spawn-guard-alignment",
                "created_at": int(time.time()),
            },
            _f,
        )
    # compat worker 使用与 daemon 同版本的 Python 解释器
    env["CW_COMPAT_PYTHON"] = sys.executable
    if worker_script is not None:
        env["CW_COMPAT_WORKER_SCRIPT"] = worker_script
    home_dir = Path(data_root) / "userhome"
    home_dir.mkdir(parents=True, exist_ok=True)
    env["USERPROFILE"] = str(home_dir)
    proc = subprocess.Popen(
        [bin_path, "--http-bind=" + http_bind],
        env=env,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
    )
    return proc


def _expect_daemon_remote_error(client, method, params, expected_code):
    """断言调用抛出指定结构化 E_COMPAT_* 错误（worker 侧 fail-closed 证据）。"""
    with pytest.raises(DaemonRemoteError) as ei:
        client.call(method, params)
    assert ei.value.code == expected_code, (
        f"{method} 应返回 {expected_code}，实际 {ei.value.code}: {ei.value.message}"
    )


class TestRealDaemonCompatWorkerBatch:
    """真实进程门：隔离 daemon + 生产 HttpDaemonRpcClient 验证 compat 面退役。

    INT-001（T-1787322971676-e9aae4d4）/ P0-COMPAT-v3 / MCP-001 后 python_compat
    worker 面已清零（server/compat_registry.py:174-220 空 registry，
    RUST_COMPAT_ROUTE={}）；stats_top_files 迁移为 rust_native（RPC 名
    query.stats_top_files，dispatch.rs:2883）。原 H4C-1「worker 批量成功 / 超时 /
    worker 缺失」三态门随之退役——compat RPC 名（stats_top_files）在真实 daemon 上
    已无路由，必返回 method_not_found（fail-closed，绝不回退本地 SQLite）。
    本类改为退役回归门，守住「former compat 方法名不再可达」这一契约。
    """

    @pytest.fixture
    def daemon_bin(self):
        bin_path = _find_daemon_binary()
        if bin_path is None:
            pytest.fail("cw-daemon 二进制不可用（H4C-1 真实进程门不得 skip：需先 cargo build --bin cw-daemon）")
        return bin_path

    def _spawn_with_client(self, daemon_bin, tmp_path, worker_script=None):
        data_root = str(tmp_path / "data")
        os.makedirs(data_root, exist_ok=True)
        _seed_worker_db(Path(data_root) / "userhome")
        proc = _spawn_isolated_daemon(
            daemon_bin, data_root, "127.0.0.1:0", worker_script=worker_script
        )
        manifest = _wait_manifest(data_root, proc)
        if manifest is None:
            _terminate(proc)
            pytest.fail("隔离 daemon 未发布 manifest")
        # ADR-002 单轨 mTLS：客户端须持与隔离 daemon 同源 CA 的身份证书，
        # 否则 HttpDaemonRpcClient 会在装配 SSL 上下文时 fail-closed。
        inject_isolated_mtls_env(data_root)
        client = HttpDaemonRpcClient(
            endpoint=manifest["endpoint"],
            verify_health=False,
            timeout=5.0,
        )
        return proc, client

    def test_retired_compat_method_fails_closed(self, daemon_bin, tmp_path):
        """退役门：former compat 白名单方法名（stats_top_files）不再可达。

        INT-001 后 stats_top_files 仅为 rust_native RPC（query.stats_top_files），
        以旧 compat RPC 名调用必 method_not_found（fail-closed，不回退本地 SQLite）。
        """
        proc, client = self._spawn_with_client(daemon_bin, tmp_path)
        try:
            for method in (WHITELISTED_METHOD, WHITELISTED_METHOD2):
                with pytest.raises(DaemonRemoteError) as ei:
                    client.call(
                        method,
                        {"workspace_id": 1, "limit": 100, "deadline_ms": 10000},
                    )
                assert ei.value.code == "method_not_found", (
                    f"{method} 已迁移 rust_native，compat RPC 名不应再可达: {ei.value}"
                )
        finally:
            _terminate(proc)

    def test_retired_compat_method_ignores_deadline(self, daemon_bin, tmp_path):
        """退役门：deadline_ms=1 不再触发 worker 超时（compat 路径已不存在）。

        原 H4C-1 用例断言 E_COMPAT_WORKER_TIMEOUT；compat 面清零后 daemon 不再
        spawn worker，直接 method_not_found（未进入执行阶段）。
        """
        proc, client = self._spawn_with_client(daemon_bin, tmp_path)
        try:
            with pytest.raises(DaemonRemoteError) as ei:
                client.call(
                    WHITELISTED_METHOD,
                    {"workspace_id": 1, "limit": 10, "deadline_ms": 1},
                )
            assert ei.value.code == "method_not_found", ei.value
        finally:
            _terminate(proc)

    def test_retired_compat_method_ignores_missing_worker_script(
        self, daemon_bin, tmp_path
    ):
        """退役门：CW_COMPAT_WORKER_SCRIPT 指向缺失脚本不再影响结果。

        原 H4C-1 用例断言 E_COMPAT_WORKER_UNAVAILABLE；compat 面清零后 daemon
        不 spawn worker，故 worker 脚本缺失亦只返回 method_not_found。
        """
        missing_script = str(tmp_path / "no_such_worker.py")
        proc, client = self._spawn_with_client(
            daemon_bin, tmp_path, worker_script=missing_script
        )
        try:
            with pytest.raises(DaemonRemoteError) as ei:
                client.call(
                    WHITELISTED_METHOD,
                    {"workspace_id": 1, "limit": 10, "deadline_ms": 10000},
                )
            assert ei.value.code == "method_not_found", ei.value
        finally:
            _terminate(proc)
