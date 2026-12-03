"""H1 HTTP transport 进程级验收测试（真实 cw-daemon + 真实 HTTP 往返）。

对应 frozen contract §4.1/§4.3/§9 与 H1 Role Prompt 的进程级要求：
- 隔离 daemon 启动（临时 task DB / data_root / registry / 命名管道）
- authority-scoped manifest 原子发布 + 动态端口发现
- GET /health、GET /capabilities、POST /v1/rpc（ping）
- 非 loopback bind 拒绝（E_HTTP_MVP_LOOPBACK_ONLY，不发布 manifest）
- mutation request_id 去重（同 request_id 同 params 返回原结果；不同 params mismatch）
- daemon restart 后 dedup 持久化（跨 restart 保留）

daemon 二进制不可用时 skip（CI 无 MSVC 工具链时不影响其他测试）。
"""

import json
import os
import sqlite3
import subprocess
import time

import pytest

from callwarden.server.daemon_client import HttpDaemonRpcClient
from callwarden.server.daemon_protocol import DaemonRemoteError

import test_mtls_control_plane as _mtls


def _find_daemon_binary():
    """定位当前 HEAD 构建的 cw-daemon 二进制。

    优先使用本地 cargo build 产物（rust_ext/target/debug），保证与当前源码一致；
    CW_DAEMON_BIN 可能指向旧的 runtime 部署（不含 --http-bind），仅作兜底。
    """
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


def _manifest_dir(data_root):
    """隔离 daemon 的 manifest 目录。

    stale 修复：manifest 由 daemon 发布到其 CALLWARDEN_DIR，而 CALLWARDEN_DIR
    由 USERPROFILE/USER_HOME 推导（权威来源：config.py:91
    `CALLWARDEN_DIR = os.path.join(USER_HOME, ".callwarden")`、config.py:1782
    `get_http_manifest_dir()`）。本测试在 _spawn_isolated_daemon 中把 USERPROFILE
    重定向到 data_root/userhome（对齐 tests/_w3_harness.py:615 spawn_isolated_daemon
    模式 A），故 manifest 落 data_root/userhome/.callwarden，而非 data_root。
    """
    return os.path.join(data_root, "userhome", ".callwarden")


def _wait_manifest(data_root, proc, timeout=10.0):
    """等待 daemon 发布 authority-scoped manifest，返回 manifest dict 或 None。

    只接受 pid 匹配当前进程的 manifest，避免 restart 场景读到上一个 daemon
    遗留的旧 manifest（endpoint 指向已停止的端口）。
    """
    man_dir = _manifest_dir(data_root)
    deadline = time.time() + timeout
    while time.time() < deadline:
        if proc.poll() is not None:
            return None
        if os.path.isdir(man_dir):
            for f in os.listdir(man_dir):
                if f.startswith("http-daemon.") and f.endswith(".manifest.json"):
                    p = os.path.join(man_dir, f)
                    try:
                        m = json.loads(open(p, encoding="utf-8").read())
                    except (OSError, ValueError):
                        continue
                    if m.get("pid") == proc.pid:
                        return m
        time.sleep(0.2)
    return None


def _spawn_isolated_daemon(bin_path, data_root, http_bind):
    """启动隔离 daemon（临时 task DB / registry / 命名管道）。返回 (proc, env)。

    通过 `--http-bind=<spec>`（等号格式，避免 clap 顶层 option 与 serve 子命令的
    空格解析问题）启用 HTTP transport。

    stale 修复：daemon 的 CALLWARDEN_DIR（manifest 发布目录）由 USERPROFILE 推导
    （权威来源：config.py:52/91），旧实现未重定向 USERPROFILE，导致 manifest 落到
    真实 HOME 而 _wait_manifest 轮询 data_root 找不到（报 E_HTTP_MANIFEST_MISSING）。
    现按 tests/_w3_harness.py:615 spawn_isolated_daemon 的模式 A 重定向 USERPROFILE
    到 data_root/userhome。
    """
    task_db = os.path.join(data_root, "task.db")
    registry_db = os.path.join(data_root, "registry.db")
    # ADR-002 后 daemon 只接受命名管道（单轨 HTTPS 不再用文件 socket）；
    # 隔离实例用 data_root 哈希命名，避免与其他 daemon 抢锁/串管道。
    import hashlib
    iso_tag = hashlib.sha256(data_root.encode("utf-8")).hexdigest()[:12]
    socket_path = rf"\\.\pipe\callwarden-http-iso-{iso_tag}"
    home = os.path.join(data_root, "userhome")
    os.makedirs(os.path.join(home, ".callwarden"), exist_ok=True)
    env = os.environ.copy()
    # §9.42：daemon 是服务端，不得继承客户端证书 env。restart 场景中测试已用
    # monkeypatch 注入 CW_CA_CERT（而无 CW_CA_KEY），服务端会按「外部 CA 模式」
    # 校验并要求 CW_CA_KEY → E_PKI_CA_LOAD 秒退，导致 restart 后无 manifest。
    for _k in ("CW_CLIENT_CERT", "CW_CLIENT_KEY", "CW_CA_CERT"):
        env.pop(_k, None)
    env.pop("CW_PKI_DIR", None)
    env["CW_DAEMON_DATA_ROOT"] = data_root
    env["CW_DAEMON_TASK_DB"] = task_db
    env["CW_DAEMON_REGISTRY_DB"] = registry_db
    env["CW_DAEMON_SOCKET"] = socket_path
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
    env["USERPROFILE"] = home
    proc = subprocess.Popen(
        [bin_path, "--http-bind=" + http_bind],
        env=env,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
    )
    return proc, env


def _terminate(proc):
    try:
        proc.terminate()
        proc.wait(timeout=5)
    except Exception:
        try:
            proc.kill()
        except Exception:
            pass


def _ensure_workspace(client, root_path):
    """workspace.register 建立真实 workspace 实例，返回 workspace_instance_id。

    stale 修复：RP-09 governance（fail-closed）后 `task.create` 必传 workspace_id>0
    + 非空 workspace_instance_id。权威来源：rust_ext/src/daemon/task_collab.rs:2739-2755
    （`required_workspace_id_param` + 非空 instance 校验，见
    rust_ext/src/daemon/task_collab_shared.rs:423）。
    对齐 tests/test_http_daemon_integration.py:160 `_ensure_workspace`。
    """
    os.makedirs(root_path, exist_ok=True)
    ws = client.call("workspace.register", {"client_view_root": root_path})
    return ws["workspace_instance_id"]


def _seed_task_db_workspace(task_db_path, workspace_id=1):
    """把 workspace 种进隔离 task-DB 的 workspaces 表（双库 authority 对齐）。

    stale 修复：`workspace.register` 只写 registry 库（daemon_workspaces），
    而 `task.create` 的 `resolve_create_authority` 只查 task-DB；种一行 id 使
    resolve 命中第4步「task-DB workspaces 含请求 id → 合法建立首个 capture」，
    不经第5步 mismatch。权威来源：
    rust_ext/src/daemon/workspace_reconciliation.rs:128-143。
    对齐 tests/test_http_daemon_integration.py:172 `_seed_task_db_workspace`。
    """
    conn = sqlite3.connect(task_db_path, timeout=10)
    try:
        conn.execute(
            "INSERT OR IGNORE INTO workspaces (id, name, root_path, created_at, is_active) "
            "VALUES (?1, ?2, ?3, ?4, 1)",
            (workspace_id, f"ws-{workspace_id}", "/seed-repo", time.time()),
        )
        conn.commit()
    finally:
        conn.close()


@pytest.fixture
def http_daemon(tmp_path, monkeypatch):
    """启动隔离 daemon 并返回 (endpoint, manifest, data_root)（HTTPS + mTLS）。"""
    bin_path = _find_daemon_binary()
    if bin_path is None:
        pytest.skip("cw-daemon 二进制不可用（需先 cargo build --bin cw-daemon）")

    data_root = str(tmp_path / "data")
    os.makedirs(data_root, exist_ok=True)
    proc, _ = _spawn_isolated_daemon(bin_path, data_root, "127.0.0.1:0")
    try:
        manifest = _wait_manifest(data_root, proc)
        if manifest is None:
            err = b""
            try:
                fd = proc.stderr.fileno()
                os.set_blocking(fd, False)
                err = os.read(fd, 65536)
            except (BlockingIOError, OSError, ValueError):
                pass
            files = os.listdir(_manifest_dir(data_root)) if os.path.isdir(_manifest_dir(data_root)) else []
            pytest.fail(
                "隔离 daemon 未发布 manifest\n"
                f"returncode={proc.poll()}\nmanifest_dir_files={files}\n"
                f"stderr={err.decode('utf-8', 'replace')}"
            )
        endpoint = manifest["endpoint"]
        assert endpoint.startswith("https://127.0.0.1:"), f"非 loopback HTTPS endpoint: {endpoint}"
        # ADR-002 单轨：Python 客户端必须持 mTLS 证书（从隔离 PKI 取 owner 身份）
        _mtls.pki_init(data_root)
        cert, key = _mtls.identity_paths(data_root)
        monkeypatch.setenv("CW_CLIENT_CERT", cert)
        monkeypatch.setenv("CW_CLIENT_KEY", key)
        monkeypatch.setenv("CW_CA_CERT", os.path.join(_mtls.pki_dir_of(data_root), "ca", "ca.crt"))
        monkeypatch.delenv("CW_PKI_DIR", raising=False)
        monkeypatch.setenv("CW_DAEMON_TASK_DB", os.path.join(data_root, "task.db"))
        _mtls.wait_health(endpoint, _mtls.build_ssl_context(data_root, cert, key))
        yield endpoint, manifest, data_root
    finally:
        _terminate(proc)


def test_health_and_capabilities(http_daemon):
    endpoint, manifest, _ = http_daemon
    client = HttpDaemonRpcClient(endpoint=endpoint, verify_health=False)
    health = client.health()
    assert health["security_profile"] == "https_mtls_v1"
    assert health["pid"] == manifest["pid"]
    assert health["schema_version"] == manifest["schema_version"]

    caps = client.capabilities()
    assert caps["server_mode"] == "https_mtls_v1"
    assert caps["methods"]["ping"]["backend"] == "rust_native"
    assert caps["methods"]["ping"]["status"] == "available"


def test_rpc_ping(http_daemon):
    endpoint, _, _ = http_daemon
    client = HttpDaemonRpcClient(endpoint=endpoint, verify_health=False)
    result = client.call("ping", {})
    assert isinstance(result, dict)


def test_manifest_authority_scoped_filename(http_daemon):
    endpoint, manifest, data_root = http_daemon
    from callwarden.config import get_http_authority_id, get_http_manifest_path

    _expected_path = get_http_manifest_path(get_http_authority_id())
    # data_root 下的 manifest 文件名必须为 authority-scoped（P1-3 修复）
    # stale 修复：manifest 落隔离 home（见 _manifest_dir 说明），非 data_root。
    man_dir = _manifest_dir(data_root)
    names = [f for f in os.listdir(man_dir) if f.startswith("http-daemon.")] if os.path.isdir(man_dir) else []
    assert names, "未发现 authority-scoped manifest 文件名"
    assert manifest["authority_id"] == get_http_authority_id()
    # manifest schema version 冻结（v2：单轨 HTTPS + mTLS）
    assert manifest["schema"] == "callwarden-http-manifest/v2"
    assert manifest["security_profile"] == "https_mtls_v1"
    assert manifest["bind_scope"] == "loopback"


def test_nonloopback_bind_rejected(tmp_path):
    bin_path = _find_daemon_binary()
    if bin_path is None:
        pytest.skip("cw-daemon 二进制不可用")
    data_root = str(tmp_path / "data-nonloopback")
    os.makedirs(data_root, exist_ok=True)
    proc, _ = _spawn_isolated_daemon(bin_path, data_root, "0.0.0.0:0")
    try:
        rc = proc.wait(timeout=15)
    except Exception:
        _terminate(proc)
        rc = proc.returncode
    # 非 loopback 必须 fail-closed（退出非零），且不发布 manifest
    assert rc != 0, "非 loopback bind 必须拒绝"
    # stale 修复：manifest 落隔离 home（见 _manifest_dir 说明），非 data_root。
    man_dir = _manifest_dir(data_root)
    manifests = [f for f in os.listdir(man_dir) if f.startswith("http-daemon.")] if os.path.isdir(man_dir) else []
    assert manifests == [], "非 loopback bind 不得发布 manifest"


def test_mutation_dedup_same_request_id(http_daemon, tmp_path):
    endpoint, _, data_root = http_daemon
    client = HttpDaemonRpcClient(endpoint=endpoint, verify_health=False)
    # stale 修复：task.create 现在要求显式 workspace_id>0 + 非空 workspace_instance_id
    # （RP-09 governance）。先 register 真实 workspace 并把 id 种进隔离 task-DB。
    inst = _ensure_workspace(client, str(tmp_path / "seed-repo"))
    _seed_task_db_workspace(os.path.join(data_root, "task.db"))
    params = {
        "title": "dedup-test",
        "description": "",
        "steps": [],
        "creator": "agent",
        "workspace_id": 1,
        "workspace_instance_id": inst,
    }
    rid = "h1-dedup-rid-1"

    first = client.call("task.create", params, request_id=rid)
    # 相同 request_id + 相同 params → 返回原结果（不重复副作用）
    replay = client.call("task.create", params, request_id=rid)
    assert first == replay, "相同 request_id 重放必须返回原结果"

    # 相同 request_id + 不同 params → E_REQUEST_ID_REUSE_MISMATCH
    other = dict(params, title="dedup-test-different")
    with pytest.raises(DaemonRemoteError) as exc:
        client.call("task.create", other, request_id=rid)
    assert exc.value.code == "E_REQUEST_ID_REUSE_MISMATCH"


def test_restart_dedup_persist(tmp_path, monkeypatch):
    bin_path = _find_daemon_binary()
    if bin_path is None:
        pytest.skip("cw-daemon 二进制不可用")
    data_root = str(tmp_path / "data-restart")
    os.makedirs(data_root, exist_ok=True)
    root_path = str(tmp_path / "seed-repo")
    task_db_path = os.path.join(data_root, "task.db")

    # stale 修复：task.create 要求显式 workspace_id>0 + 非空 workspace_instance_id
    # （RP-09 governance，见 rust_ext/src/daemon/task_collab.rs:2739-2755）。
    params_template = {
        "title": "restart-dedup",
        "description": "",
        "steps": [],
        "creator": "agent",
        "workspace_id": 1,
    }
    rid = "h1-restart-rid-1"

    # 第一次启动：register 拿真实 instance + 种隔离 task-DB workspaces，再发 mutation
    proc1, _ = _spawn_isolated_daemon(bin_path, data_root, "127.0.0.1:0")
    try:
        m1 = _wait_manifest(data_root, proc1)
        assert m1 is not None, "第一次启动未发布 manifest"
        # ADR-002：客户端必须持 mTLS 证书（隔离 PKI，跨 restart 复用同一 CA/身份）
        _mtls.pki_init(data_root)
        cert, key = _mtls.identity_paths(data_root)
        monkeypatch.setenv("CW_CLIENT_CERT", cert)
        monkeypatch.setenv("CW_CLIENT_KEY", key)
        monkeypatch.setenv("CW_CA_CERT", os.path.join(_mtls.pki_dir_of(data_root), "ca", "ca.crt"))
        monkeypatch.delenv("CW_PKI_DIR", raising=False)
        monkeypatch.setenv("CW_DAEMON_TASK_DB", task_db_path)
        _mtls.wait_health(m1["endpoint"], _mtls.build_ssl_context(data_root, cert, key))
        c1 = HttpDaemonRpcClient(endpoint=m1["endpoint"], verify_health=False)
        inst = _ensure_workspace(c1, root_path)
        _seed_task_db_workspace(task_db_path)
        first = c1.call("task.create", dict(params_template, workspace_instance_id=inst), request_id=rid)
    finally:
        _terminate(proc1)

    # 重启（同 data_root → 同 dedup sqlite）
    proc2, _ = _spawn_isolated_daemon(bin_path, data_root, "127.0.0.1:0")
    try:
        m2 = _wait_manifest(data_root, proc2)
        assert m2 is not None, "重启后未发布 manifest"
        c2 = HttpDaemonRpcClient(endpoint=m2["endpoint"], verify_health=False)
        # 相同 request_id 重放 → 返回原结果（dedup 跨 restart 持久化）
        replay = c2.call("task.create", dict(params_template, workspace_instance_id=inst), request_id=rid)
        assert first == replay, "跨 restart dedup 必须返回原结果"
    finally:
        _terminate(proc2)


def test_verify_health_self_heal_after_daemon_restart(tmp_path, monkeypatch):
    """daemon 重启换端口后，长驻客户端自愈（还原 MCP server 失联故障）。

    故障签名：client 首次 discover 缓存 E1；daemon 重启到 E2（manifest 已
    更新）；client 缓存仍指 E1 死端口，verify_health/call 永久失败。自愈 =
    无参 verify_health 连接失败时清缓存重读 manifest 再试一次。
    """
    from callwarden.server.daemon_client import HttpDaemonRpcClient as _Client

    bin_path = _find_daemon_binary()
    if bin_path is None:
        pytest.skip("cw-daemon 二进制不可用")
    data_root = str(tmp_path / "data-selfheal")
    os.makedirs(data_root, exist_ok=True)
    _mtls.pki_init(data_root)
    cert, key = _mtls.identity_paths(data_root)
    monkeypatch.setenv("CW_CLIENT_CERT", cert)
    monkeypatch.setenv("CW_CLIENT_KEY", key)
    monkeypatch.setenv("CW_CA_CERT", os.path.join(_mtls.pki_dir_of(data_root), "ca", "ca.crt"))
    monkeypatch.delenv("CW_PKI_DIR", raising=False)
    monkeypatch.setenv("CW_DAEMON_TASK_DB", os.path.join(data_root, "task.db"))

    # 第一次启动：动态端口 E1
    proc1, _ = _spawn_isolated_daemon(bin_path, data_root, "127.0.0.1:0")
    man_dir = _manifest_dir(data_root)
    client = None
    try:
        m1 = _wait_manifest(data_root, proc1)
        assert m1 is not None, "第一次启动未发布 manifest"
        _mtls.wait_health(m1["endpoint"], _mtls.build_ssl_context(data_root, cert, key))
        names = [f for f in os.listdir(man_dir)
                 if f.startswith("http-daemon.") and f.endswith(".manifest.json")]
        assert len(names) == 1, f"期望唯一 authority-scoped manifest: {names}"
        # daemon 存活时首次发现并缓存 E1
        client = _Client(manifest_path=os.path.join(man_dir, names[0]))
        health1 = client.verify_health()
        assert health1["pid"] == m1["pid"]
    finally:
        _terminate(proc1)
    assert client is not None

    # 重启：动态端口 E2，manifest 更新；client 缓存仍指 E1
    proc2, _ = _spawn_isolated_daemon(bin_path, data_root, "127.0.0.1:0")
    try:
        m2 = _wait_manifest(data_root, proc2)
        assert m2 is not None, "重启后未发布 manifest"
        _mtls.wait_health(m2["endpoint"], _mtls.build_ssl_context(data_root, cert, key))
        # 自愈：无参 verify_health → E1 连接失败 → 清缓存重读 manifest → E2
        health2 = client.verify_health()
        assert health2["pid"] == m2["pid"], "自愈后 /health 必须来自重启后的 daemon"
        assert client._resolved_endpoint == m2["endpoint"]
        assert isinstance(client.call("ping", {}), dict)
    finally:
        _terminate(proc2)


def test_verify_health_explicit_endpoint_no_self_heal():
    """显式 endpoint 的 verify_health 不被 manifest 自愈改写（覆盖发现优先级）。

    显式 endpoint 客户端 discover 恒返回该 endpoint，自愈重试仍指向同一地址，
    最终按原样抛 DaemonUnavailableError（fail-closed 语义不变）。
    """
    from callwarden.server.daemon_client import DaemonUnavailableError

    client = HttpDaemonRpcClient(endpoint="https://127.0.0.1:1", verify_health=False)
    with pytest.raises(DaemonUnavailableError):
        client.verify_health()
