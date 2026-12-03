r"""W1-1（T-1786808777378-bbcbf059）workspace 读面 HTTP native 修复单测。

背景：项目已默认 HTTP transport（CW_DAEMON_TRANSPORT=http，H6）。MCP 工具
HTTP 分支应经 `HttpDaemonRpcClient` 便捷方法调用，由便捷方法经
`_ensure_remote_snapshot(db_path)` 注入权威 `workspace_instance_id` 后
`self.call("workspace.*", params)`。参考 M2 系列模式：
`query_issues`/`query_tests`（先 _ensure_remote_snapshot，再注入
workspace_instance_id，最后 call）。

修复前缺陷（tools_workspace.py get_active_workspace HTTP 分支）：
调 `_call_daemon_rpc("workspace.activate", {})` 缺 workspace_instance_id
→ Rust `handle_workspace_activate`（workspace.rs）`require_str_param(params,
"workspace_instance_id")` 强制 → 返回 invalid_params。

Rust 侧路由（禁止改动，零 Rust 改动）：
- workspace.list：无参，按 peer uid 返回 daemon_workspaces 行数组
  （workspace_id/workspace_instance_id/snapshot_id/owner_uid/
  git_remote_url/git_head_commit_sha/client_view_root/host_real_root/
  toolchain_fingerprint/registered_at/last_active_at/status）
- workspace.status：强制 workspace_instance_id（owned ACL：
  owner_uid 匹配 + 非 archived，越权/不存在 → workspace_not_found）
- workspace.register：强制 client_view_root

覆盖矩阵（对齐统一验收标准 6 问）：
- HTTP 注入：workspace_status 便捷方法自动 register（+ 按需 publish）后
  注入权威 instance_id 调 workspace.status（无 db_path 跳过 publish）
- 复用：重复调用不重复 register
- 越界参数：register 响应缺 workspace_instance_id → DaemonUnavailableError
  （fail-closed，不静默成功）
- 工具层 HTTP 分支：get_active_workspace 调用便捷方法并传
  db_path=_get_db_path_for_daemon()；兼容映射（client_view_root→root_path、
  name=basename 兜底、host_real_root 保留）；list_workspaces 走 workspace.list
  并做逐行兼容映射
- 进程级 round-trip：生产 daemon 占用默认 HTTP 端口/权威 manifest 时
  设计性 skip（避免污染生产 registry 与覆盖 ~/.callwarden 权威 manifest，
  对齐 test_query_issues_rpc.py 管道占用 skip 模式）；否则启动隔离 daemon
  验证 register→status 命中 / status 缺参 invalid_params / 不存在
  instance_id → workspace_not_found。

前置条件（进程级部分，与 test_query_issues_rpc.py 一致）：
1. Windows 平台
2. 已构建**含隔离管道名修复的** `cw-daemon`（`_w3_harness.find_daemon_binary()`
   按 mtime 取最新构建并打印路径/sha256）：`cargo build --release
   --no-default-features --manifest-path rust_ext/Cargo.toml --bin cw-daemon`
3. 隔离 daemon 经 USERPROFILE=data_root/userhome 重定向 manifest/单实例锁，
   并以 `\\\\.\\pipe\\callwarden-iso-<data_root hash>` 独立管道名启动，可与
   常驻生产 daemon 并存，不占用默认 HTTP 端口/权威 manifest。
"""

import hashlib
import json
import os
import subprocess
import sys
import time

import pytest

from callwarden.server.daemon_protocol import DaemonRemoteError

_REPO_ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))

# 二进制解析收敛到 `_w3_harness.find_daemon_binary()`（C-18）：多候选按 mtime
# 取**最新**构建并显式打印路径/sha256，禁止硬编码 release 路径静默使用陈旧
# 构建。实测根因：release 构建停在 10-27，早于「隔离 daemon 按 data_root 派生
# Windows 管道名」修复（fdd6bb4，10-31），仍固定在 `\\.\pipe\callwarden-<sid>`
# 与常驻 daemon 冲突 → CreateNamedPipe error 5 → daemon 发布 manifest 后立即
# 退出，客户端全部 E_HTTP_DAEMON_UNAVAILABLE。debug/current 构建含该修复。
try:
    from _w3_harness import find_daemon_binary as _find_daemon_binary
    _DAEMON_BIN = _find_daemon_binary()
except Exception:  # pragma: no cover - 仅在 harness 不可导入时回退
    _DAEMON_BIN = None
if _DAEMON_BIN is None:  # pragma: no cover - 非仓库根 CWD 的回退解析
    _cands = [p for p in (
        os.path.join(_REPO_ROOT, "rust_ext", "target", d, "cw-daemon.exe")
        for d in ("release", "debug")) if os.path.exists(p)]
    _DAEMON_BIN = max(_cands, key=os.path.getmtime) if _cands else None

pytestmark = pytest.mark.skipif(
    sys.platform != "win32",
    reason="进程级 workspace round-trip 需要 Windows + loopback HTTP daemon",
)

requires_binaries = pytest.mark.skipif(
    _DAEMON_BIN is None,
    reason="未找到 cw-daemon 构建（需先 cargo build --bin cw-daemon）",
)


# ----------------------------------------------------------------------
# HTTP 便捷方法注入 harness（禁真实 daemon，仅 mock call）
# ----------------------------------------------------------------------

class _WorkspaceStatusHarness:
    """workspace_status 便捷方法注入 harness（对齐 test_query_issues_rpc.py
    _HttpInjectionHarness 模式）。"""

    @staticmethod
    def _make_client(monkeypatch, register_ok=True):
        from callwarden.server.daemon_client import HttpDaemonRpcClient
        client = HttpDaemonRpcClient.__new__(HttpDaemonRpcClient)
        client._remote_workspace_id = None
        client._remote_snapshot_ready = False
        client._project_root = None
        calls = []

        def fake_call(method, params, request_id=None):
            calls.append((method, params))
            if method == "workspace.register":
                if not register_ok:
                    return {"workspace_id": 1}  # 缺少 workspace_instance_id
                return {"workspace_id": 1, "workspace_instance_id": "inst-w1"}
            if method == "snapshot.publish":
                return {"ok": True, "snapshot_id": "snap-w1"}
            if method == "workspace.status":
                return {
                    "workspace_id": 1,
                    "workspace_instance_id": "inst-w1",
                    "client_view_root": os.getcwd(),
                    "host_real_root": os.getcwd(),
                    "status": "active",
                }
            raise AssertionError(f"意外 method: {method}")

        monkeypatch.setattr(client, "call", fake_call)
        return client, calls


class TestHttpWorkspaceStatusInjection:
    """W1-1：HttpDaemonRpcClient.workspace_status 便捷方法自动注入权威
    workspace_instance_id（Rust handle_workspace_status 强制 require，
    缺注入返回 invalid_params——即 MCP get_active_workspace HTTP 分支
    修复前调 workspace.activate {} 的缺陷）。"""

    def test_http_workspace_status_registers_and_injects_instance_id(self, monkeypatch):
        client, calls = _WorkspaceStatusHarness._make_client(monkeypatch)
        db_path = os.path.join(os.getcwd(), "snap.db")

        result = client.workspace_status(db_path=db_path)

        methods = [m for m, _ in calls]
        assert methods == ["workspace.register", "snapshot.publish", "workspace.status"], \
            f"调用序应为 register→publish→workspace.status，实际 {methods}"
        # register：client_view_root 默认取 `callwarden.config.PROJECT_ROOT`
        # （MCP 宿主 cwd 可能是 runtime 日志目录，server/daemon_client.py:
        # 2258-2264 明确禁止以 cwd 作 workspace authority），不是 os.getcwd()。
        # stale 修正：PROJECT_ROOT 经包解析得 `c:\git_work\callwarden`（小写盘符，
        # 来自 PYTHONPATH），与本机 os.getcwd() 的 `C:\...` 大小写不同 →
        # 断言改为 normcase 比较，避免依赖大小写。
        from callwarden.config import PROJECT_ROOT
        assert os.path.normcase(calls[0][1]["client_view_root"]) == \
            os.path.normcase(PROJECT_ROOT)
        # stale 修正：db_path 非空时 _ensure_remote_snapshot 经
        # _workspace_snapshot_metadata（server/daemon_client.py:2114-2116,
        # 1091-1113）附加 git_remote_url/git_head_commit_sha，register params
        # 不再等于仅 client_view_root 的单键 dict（旧断言陈旧）。
        # C-03（REQ-02）新增 git_main_root（worktree 主仓绝对路径），
        # _workspace_snapshot_metadata 可能一并注入，须纳入允许键集合
        # （源码有意扩展，测试对齐源码而非弱化断言）。
        assert set(calls[0][1]) <= {
            # stale 修正（ws-identity C-02）：daemon_client 现附加
            # git_main_root（worktree 场景主仓绝对路径），register params
            # 合法键集需同步放行。
            "client_view_root", "git_remote_url", "git_head_commit_sha",
            "git_main_root",
        }
        # publish：注入权威 instance_id + 透传 db_path（abspath 规范化）
        assert calls[1][1]["workspace_instance_id"] == "inst-w1"
        assert calls[1][1]["db_path"] == os.path.abspath(db_path)
        # workspace.status：注入权威 instance_id —— 本修复的核心断言
        assert calls[2][1] == {"workspace_instance_id": "inst-w1"}
        assert result["workspace_instance_id"] == "inst-w1"
        assert result["status"] == "active"

    def test_http_workspace_status_without_db_path_skips_publish(self, monkeypatch):
        client, calls = _WorkspaceStatusHarness._make_client(monkeypatch)

        result = client.workspace_status()

        methods = [m for m, _ in calls]
        assert methods == ["workspace.register", "workspace.status"], \
            f"无 db_path 时不应 publish，实际 {methods}"
        assert calls[-1][1] == {"workspace_instance_id": "inst-w1"}
        assert result["status"] == "active"

    def test_http_workspace_status_reuses_registered_workspace(self, monkeypatch):
        client, calls = _WorkspaceStatusHarness._make_client(monkeypatch)
        db_path = os.path.join(os.getcwd(), "snap.db")

        client.workspace_status(db_path=db_path)
        client.workspace_status(db_path=db_path)

        methods = [m for m, _ in calls]
        assert methods.count("workspace.register") == 1, "重复调用不得重复 register"
        assert methods.count("snapshot.publish") == 1, "重复调用不得重复 publish"
        assert methods.count("workspace.status") == 2
        assert calls[-1][1]["workspace_instance_id"] == "inst-w1"

    def test_http_workspace_status_register_missing_instance_id_raises(self, monkeypatch):
        from callwarden.server.daemon_client import DaemonUnavailableError
        client, _calls = _WorkspaceStatusHarness._make_client(monkeypatch, register_ok=False)
        with pytest.raises(DaemonUnavailableError):
            client.workspace_status(db_path=os.path.join(os.getcwd(), "snap.db"))


# ----------------------------------------------------------------------
# 工具层 HTTP 分支单测（mock HttpDaemonRpcClient + _get_db_path_for_daemon）
# ----------------------------------------------------------------------

class TestToolsWorkspaceHttpBranches:
    """tools_workspace.py 读面工具薄壳路由单测（陈旧期望已重写）。

    stale 依据：T03 收敛后工具层已全部改为一行式
    `_route(<rpc method>, {...}, <op_class>)`
    （server/tools/tools_workspace.py:89 list_workspaces、
    :161 get_active_workspace）。HTTP/local 分支、client_view_root→root_path
    兼容映射、以及 client.workspace_status/_call_daemon_rpc/get_db 便捷调用
    全部下沉到 server/daemon_client.py::route_rpc（L3878-3992）。因此旧断言
    mock 的 tools_workspace.get_db / _call_daemon_rpc / client.workspace_status
    已无调用点（陈旧）；现改为断言薄壳透传的路由契约。
    """

    def _register_tools(self):
        from unittest.mock import MagicMock
        from callwarden.server.tools import tools_workspace
        mcp = MagicMock()
        registrations = {}

        def tool_capture(name=None):
            def decorator(fn):
                registrations[fn.__name__] = fn
                return fn
            return decorator

        mcp.tool = tool_capture
        tools_workspace.register(mcp)
        return registrations

    def test_get_active_workspace_routes_workspace_status(self, monkeypatch):
        """get_active_workspace 薄壳：透传 workspace.status + READ_ONLY，原样回包。"""
        from callwarden.server.tools import tools_workspace
        seen = {}

        def fake_route(rpc_method, params, op_class="READ_ONLY"):
            seen["method"] = rpc_method
            seen["params"] = dict(params)
            seen["op_class"] = op_class
            return {"registry_instance_id": "inst-1", "status": "active"}

        monkeypatch.setattr(tools_workspace, "_route", fake_route)
        tools = self._register_tools()
        result = tools["get_active_workspace"]()

        assert seen == {
            "method": "workspace.status",
            "params": {},
            "op_class": "READ_ONLY",
        }, f"薄壳路由契约不符，实际 {seen}"
        # 薄壳原样透传 daemon 回包（映射下沉 route_rpc/daemon）
        assert result == {"registry_instance_id": "inst-1", "status": "active"}

    def test_list_workspaces_routes_workspace_list(self, monkeypatch):
        """list_workspaces 薄壳：透传 workspace.list + READ_ONLY，原样回包。"""
        from callwarden.server.tools import tools_workspace
        seen = {}

        def fake_route(rpc_method, params, op_class="READ_ONLY"):
            seen["method"] = rpc_method
            seen["params"] = dict(params)
            seen["op_class"] = op_class
            return []

        monkeypatch.setattr(tools_workspace, "_route", fake_route)
        tools = self._register_tools()

        assert tools["list_workspaces"]() == []
        assert seen == {
            "method": "workspace.list",
            "params": {},
            "op_class": "READ_ONLY",
        }, f"薄壳路由契约不符，实际 {seen}"


# ----------------------------------------------------------------------
# 进程级 round-trip（USERPROFILE 重定向隔离，生产 daemon 并行运行时仍可执行）
# ----------------------------------------------------------------------

def _spawn_isolated_daemon(bin_path, data_root, http_bind):
    """启动隔离 daemon（临时 task DB / registry / 独立命名管道），启用 HTTP transport。

    stale 修正（本轮实测复现）：仅重定向 USERPROFILE 不足以保证共存——Windows
    上 daemon 的 named pipe server 以 `FILE_FLAG_FIRST_PIPE_INSTANCE` 绑定
    （rust_ext/src/daemon/transport_windows.rs:217-238），管道名若非显式覆盖即
    固定为 `\\\\.\\pipe\\callwarden-<SID>`；常驻生产 daemon 已占用该名 →
    CreateNamedPipe error 5 → HTTP manifest 已发布但 daemon 立即退出 →
    客户端 WinError 10054。故须像 `_w3_harness.spawn_isolated_daemon` 一样：
    1. USERPROFILE 重定向到 data_root/userhome（manifest/单实例锁隔离）；
    2. CW_DAEMON_SOCKET 显式给 `\\\\.\\pipe\\callwarden-iso-<data_root hash>`
       （独立管道名，`resolve_pipe_name` 原样采纳）；
    3. CW_DAEMON_CODEGRAPH_DB_TEMPLATE 与 USERPROFILE 默认单库同路径。
    """
    home = os.path.join(data_root, "userhome")
    os.makedirs(os.path.join(home, ".callwarden"), exist_ok=True)
    env = os.environ.copy()
    env["CW_DAEMON_DATA_ROOT"] = data_root
    env["CW_DAEMON_TASK_DB"] = os.path.join(data_root, "task.db")
    env["CW_DAEMON_REGISTRY_DB"] = os.path.join(data_root, "registry.db")
    if sys.platform == "win32":
        iso_tag = hashlib.sha256(data_root.encode("utf-8")).hexdigest()[:12]
        env["CW_DAEMON_SOCKET"] = rf"\\.\pipe\callwarden-iso-{iso_tag}"
    else:  # pragma: no cover - 本文件 Windows only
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
    # 重定向 manifest/lock 作用域：daemon http_manifest_dir() 读 USERPROFILE
    env["USERPROFILE"] = home
    env["CW_DAEMON_CODEGRAPH_DB_TEMPLATE"] = os.path.join(
        home, ".callwarden", "callwarden.db"
    )
    proc = subprocess.Popen(
        [bin_path, "--http-bind=" + http_bind],
        env=env,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
    )
    return proc


def _wait_isolated_manifest(proc, data_root, timeout=15.0):
    """等待隔离 daemon 发布 authority-scoped manifest。

    返回 `(manifest, manifest_file_path)`；超时或 daemon 退出返回 `(None, None)`。
    只接受 `pid` 匹配当前进程，且返回文件路径供客户端显式校验（避免
    `discover()` 读真实 HOME 残留 manifest → E_HTTP_MANIFEST_STALE）。
    """
    from callwarden.config import get_http_authority_id
    authority = get_http_authority_id()
    safe = authority.replace("/", "_").replace("\\", "_").replace(":", "_")
    manifest_dir = os.path.join(data_root, "userhome", ".callwarden")
    manifest_path = os.path.join(manifest_dir, f"http-daemon.{safe}.manifest.json")
    deadline = time.time() + timeout
    while time.time() < deadline:
        if proc.poll() is not None:
            return None, None
        if os.path.isfile(manifest_path):
            try:
                with open(manifest_path, "r", encoding="utf-8") as f:
                    m = json.load(f)
            except (OSError, ValueError):
                time.sleep(0.2)
                continue
            if m.get("pid") == proc.pid:
                return m, manifest_path
        time.sleep(0.2)
    return None, None


def _terminate(proc):
    """终止 daemon 进程（terminate 优先，兜底 kill）。"""
    try:
        proc.terminate()
        proc.wait(timeout=5)
    except Exception:
        try:
            proc.kill()
        except Exception:
            pass


def _run_pki_init(bin_path, data_root):
    """在隔离 PKI 目录执行 `cw-daemon pki init`，签发本机 owner 客户端身份。

    ADR-002 单轨 mTLS 下客户端必须持证书；隔离 daemon 首次启动只生成 CA +
    服务端证书，owner 身份由 `pki init` 幂等补齐（`identities/pr_owner/`）。
    返回 `(pki_dir, env)`，供测试进程与客户端复用同一 PKI 根。
    """
    home = os.path.join(data_root, "userhome")
    pki_dir = os.path.join(home, ".callwarden", "pki")
    env = os.environ.copy()
    env["USERPROFILE"] = home
    env["CW_PKI_DIR"] = pki_dir
    proc = subprocess.run(
        [bin_path, "pki", "init"], env=env, capture_output=True, text=True, timeout=60
    )
    assert proc.returncode == 0, f"pki init 失败: {proc.stderr[-1500:]}"
    return pki_dir, env


class TestRealDaemonWorkspaceRoundTrip:
    """真实 daemon 进程级 workspace.status/list round-trip（隔离管道 + USERPROFILE）。

    隔离 daemon 经 USERPROFILE=data_root/userhome 重定向 manifest 与
    single-instance 锁，并以独立命名管道名启动，与生产 daemon 完全隔离——
    即使生产 daemon 正在运行（占用默认 SID 管道/HTTP 端口/权威 manifest）也可
    并行执行，不污染生产 registry（daemon_workspaces 表）、不覆盖
    ~/.callwarden 权威 manifest。
    """

    @pytest.fixture
    def real_daemon_client(self, tmp_path, monkeypatch):
        bin_path = _DAEMON_BIN
        if not bin_path or not os.path.exists(bin_path):
            pytest.skip("cw-daemon 未构建（需先 cargo build --bin cw-daemon）")
        data_root = str(tmp_path / "data")
        os.makedirs(data_root, exist_ok=True)
        proc = _spawn_isolated_daemon(bin_path, data_root, "127.0.0.1:0")
        try:
            manifest, manifest_path = _wait_isolated_manifest(proc, data_root)
            if manifest is None:
                try:
                    out, err = proc.communicate(timeout=5)
                except Exception:
                    proc.kill()
                    out, err = proc.communicate()
                pytest.fail(
                    "隔离 daemon 未在超时内发布 manifest\n"
                    f"stdout={out.decode('utf-8', 'replace')[-1500:]}\n"
                    f"stderr={err.decode('utf-8', 'replace')[-2000:]}")
            # ADR-002：单轨 HTTPS+mTLS——客户端必须有证书；隔离 PKI 中签发 owner 身份。
            pki_dir, _env = _run_pki_init(bin_path, data_root)
            monkeypatch.setenv("CW_PKI_DIR", pki_dir)
            monkeypatch.delenv("CW_CLIENT_CERT", raising=False)
            monkeypatch.delenv("CW_CLIENT_KEY", raising=False)
            monkeypatch.delenv("CW_CA_CERT", raising=False)
            from callwarden.config import get_http_authority_id
            from callwarden.server.daemon_client import HttpDaemonRpcClient
            client = HttpDaemonRpcClient(
                endpoint=manifest["endpoint"],
                verify_health=False,
                timeout=5.0,
                manifest_path=manifest_path,
                authority_id=get_http_authority_id(),
            )
            yield client
        finally:
            _terminate(proc)

    @requires_binaries
    def test_register_then_status_hit(self, real_daemon_client):
        """a) workspace.register 成功拿 instance_id；b) workspace.status 命中。"""
        import tempfile
        root = tempfile.mkdtemp(prefix="cw_w1_ws_")
        try:
            reg = real_daemon_client.call("workspace.register", {"client_view_root": root})
            instance_id = reg["workspace_instance_id"]
            assert isinstance(instance_id, str) and instance_id
            status = real_daemon_client.call(
                "workspace.status", {"workspace_instance_id": instance_id}
            )
            # stale（PYT 回归卡 step#4 · A 桶）：daemon authority 化后
            # workspace.status 不再返回顶层 workspace_instance_id，改为返回
            # UnifiedAuthority 跨库统一权威结构。生产依据：
            # rust_ext/src/daemon/snapshot_state.rs:478-527 handle_workspace_status
            # 直接 `serde_json::to_value(auth)`；结构定义见
            # rust_ext/src/daemon/workspace_reconciliation.rs:194-203
            # （registry_workspace_id/registry_instance_id/task_db_workspace_id/
            # task_db_instance_id/client_view_root/status 六字段，无
            # workspace_instance_id）。registry 侧 instance 即 register 返回的
            # instance_id，故断言迁移到 registry_instance_id。
            assert status["registry_instance_id"] == instance_id
            assert status["client_view_root"] == root
            assert status["status"] == "active"
        finally:
            import shutil
            shutil.rmtree(root, ignore_errors=True)

    @requires_binaries
    def test_list_hits_current_workspace(self, real_daemon_client):
        """c) workspace.list 命中当前注册 workspace（peer uid 限定）。"""
        import tempfile
        root = tempfile.mkdtemp(prefix="cw_w1_ls_")
        try:
            reg = real_daemon_client.call("workspace.register", {"client_view_root": root})
            instance_id = reg["workspace_instance_id"]
            rows = real_daemon_client.call("workspace.list", {})
            assert isinstance(rows, list)
            ids = [r["workspace_instance_id"] for r in rows]
            assert instance_id in ids, f"workspace.list 应命中当前 workspace，实际 {ids}"
        finally:
            import shutil
            shutil.rmtree(root, ignore_errors=True)

    @requires_binaries
    def test_status_unknown_instance_rejected(self, real_daemon_client):
        """d) 不存在/不可解析 instance_id 的 workspace.status → fail-closed 拒绝。

        安全取证 #5（T-1795254396917-c1bf49c0）：已认证 principal 携带的
        workspace_instance_id 必须由 daemon 在 dispatch 层先解析回 registry
        workspace_id 并强校验 grant。完全伪造/未注册的实例在 resolve 阶段即
        fail-closed（E_PRINCIPAL_WORKSPACE_REQUIRED），不会进入 handler 返回
        E_WORKSPACE_NOT_FOUND——生产依据 rust_ext/src/daemon/dispatch.rs
        :3283-3319（principal 自述 instance 解析失败 → E_PRINCIPAL_WORKSPACE_REQUIRED）。
        拒绝语义不变，仅错误码前移到 dispatch 层，断言对齐新契约（不放宽：
        仍要求明确拒绝码，不接受静默成功或穿透到 handler）。
        """
        with pytest.raises(DaemonRemoteError) as exc:
            real_daemon_client.call(
                "workspace.status", {"workspace_instance_id": "deadbeefdeadbeef01"}
            )
        assert exc.value.code == "E_PRINCIPAL_WORKSPACE_REQUIRED"

    @requires_binaries
    def test_status_missing_instance_id_invalid_params(self, real_daemon_client):
        """e) 缺 workspace_instance_id 的 workspace.status → invalid_params。"""
        with pytest.raises(DaemonRemoteError) as exc:
            real_daemon_client.call("workspace.status", {})
        assert exc.value.code == "invalid_params"
