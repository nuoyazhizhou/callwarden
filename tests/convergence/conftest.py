"""conftest.py —— 收敛架构验证套件共享 fixtures。

设计（cw-rust-client-convergence-design.md §4.1 场景 A / §4.4 场景 D）：
- `isolated_http_daemon`：spawn 隔离 daemon（release 二进制 + 临时 data root），
  提供干净的 HTTP RPC 端点，供并发写（M3）与 fail-closed（M4）测试使用，
  **不触碰生产 daemon**（本机 127.0.0.1:12487 的 cw-daemon 由既有会话持有）；
- `rpc_client`：基于隔离 daemon 的 HttpDaemonRpcClient；
- `qa_workspace`：在隔离 daemon 上注册临时 workspace 并返回
  (workspace_id, workspace_instance_id, root)。
"""
from __future__ import annotations

import os
import shutil
import sys
import tempfile
import time
import uuid

import pytest

_REPO_ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
# 复用 release 验收套件的隔离 daemon 启动/等待/清理助手（同源，避免复制漂移）
_TESTS_DIR = os.path.join(_REPO_ROOT, "tests")
if _TESTS_DIR not in sys.path:
    sys.path.insert(0, _TESTS_DIR)

from test_http_daemon_release_acceptance import (  # noqa: E402
    _backup_http_manifest,
    _isolated_manifest_path,
    _restore_or_clean_http_manifest,
    _spawn_isolated_daemon,
    _terminate,
    _wait_manifest,
)
from _prereq_guard import (  # noqa: E402
    skip_if_daemon_exited_before_manifest,
    skip_if_isolated_daemon_pipe_conflict,
)

_RELEASE_BIN = os.path.join(_REPO_ROOT, "rust_ext", "target", "release", "cw-daemon.exe")
_DEBUG_BIN = os.path.join(_REPO_ROOT, "rust_ext", "target", "debug", "cw-daemon.exe")


# 显式候选入口：设置后以其为准（缺失/无效仍 RuntimeError 硬错，fail-loud）
_EXPLICIT_BIN = os.environ.get("CW_CONVERGENCE_DAEMON_BIN", "")


def _pick_bin() -> str:
    """优先显式候选，其次 release 二进制（与生产 runtime 一致）；缺失回退 debug。

    两态处置（与 TP-07/TP-09 B1、TP-10M 同族）：Linux CI 全量 pytest job
    不构建 daemon 二进制——未显式指定 CW_CONVERGENCE_DAEMON_BIN 且默认
    候选缺失 → pytest.skip（带环境范围声明，convergence M3/M4 用例仅在
    有候选时真跑）；显式指定仍缺失 → RuntimeError 硬错（fail-loud，
    acceptance-gates 构建候选后缺失仍是真缺陷）。
    """
    if _EXPLICIT_BIN:
        if os.path.isfile(_EXPLICIT_BIN):
            return _EXPLICIT_BIN
        raise RuntimeError(
            f"显式指定的 CW_CONVERGENCE_DAEMON_BIN 不存在: {_EXPLICIT_BIN}")
    if os.path.isfile(_RELEASE_BIN):
        return _RELEASE_BIN
    if os.path.isfile(_DEBUG_BIN):
        return _DEBUG_BIN
    pytest.skip(
        f"cw-daemon 二进制候选缺失且未显式指定 CW_CONVERGENCE_DAEMON_BIN"
        f"（release={_RELEASE_BIN}, debug={_DEBUG_BIN}）：本机/Linux CI"
        f" 全量 pytest job 不构建 Rust 二进制，convergence M3/M4 用例"
        f"仅在有候选时真跑；acceptance-gates 或本地经"
        f" CW_CONVERGENCE_DAEMON_BIN 注入候选后运行")


@pytest.fixture(scope="module")
def isolated_http_daemon():
    """模块级隔离 HTTP daemon：data_root 全隔离，测完清理 manifest + 进程 + 目录。"""
    from callwarden.server.daemon_client import HttpDaemonRpcClient

    bin_path = _pick_bin()
    data_root = tempfile.mkdtemp(prefix="cw_convergence_")
    manifest_path = _isolated_manifest_path(data_root)
    backup = _backup_http_manifest(manifest_path)
    proc = _spawn_isolated_daemon(bin_path, data_root)
    try:
        manifest = _wait_manifest(proc, data_root, timeout=20)
        if manifest is None:
            stdout = (proc.stdout.read(4000).decode("utf-8", "replace")
                      if proc.stdout else "")
            stderr = (proc.stderr.read(4000).decode("utf-8", "replace")
                      if proc.stderr else "")
            # 生产 daemon 正持有 SID 级 instance 锁(daemon-instance.<SID>.lock,
            # AGENTS.md §34 DaemonMutex)时,隔离 daemon 无法启动。USERPROFILE
            # 重定向后此分支原则上不再触发（锁已隔离到 data_root）；保留兜底，
            # 万一重定向失效时 skip 而非 fail。
            if "E_DAEMON_ALREADY_RUNNING" in stderr:
                _terminate(proc)
                pytest.skip(
                    "隔离 daemon 无法启动:生产 daemon 正持有 SID 级 instance 锁。"
                    "隔离收敛套件需在生产 daemon 停止时运行(cw daemon stop)。"
                )
            skip_if_daemon_exited_before_manifest(
                proc, stderr, context="隔离 daemon 未发布 manifest")
            pytest.fail(
                f"隔离 daemon 未发布 manifest\nstdout={stdout}\nstderr={stderr}"
            )
        skip_if_isolated_daemon_pipe_conflict(proc)
        # stale 修正（族8，2026-11-24）：ADR-002 单轨 mTLS 下隔离 daemon 的信任根
        # 是其 USERPROFILE 下的 LocalCa，客户端必须注入同源 owner 身份证书，
        # 否则 SSL 上下文无法验证 daemon 证书（unable to get local issuer
        # certificate）。与 test_http_daemon_release_acceptance 同源处理。
        from _w3_harness import inject_isolated_mtls_env, restore_w3_env
        inject_isolated_mtls_env(data_root)
        client = HttpDaemonRpcClient(
            endpoint=manifest["endpoint"],
            # stale 修正（族8，2026-11-24）：只传 explicit endpoint 时
            # discover() 仍会按真实 HOME 解析 manifest，取到生产 daemon 的
            # tls.ca_cert_pem（与隔离 daemon 的 LocalCa 异构）→ 握手
            # UnknownIssuer。显式传入隔离 manifest 路径后 CA pin 同源。
            manifest_path=manifest_path,
            verify_health=False,
            validate_manifest=False,
            timeout=15,
        )
        yield {
            "proc": proc,
            "manifest": manifest,
            "endpoint": manifest["endpoint"],
            "client": client,
            "data_root": data_root,
        }
    finally:
        _terminate(proc)
        _restore_or_clean_http_manifest(manifest_path, proc.pid, backup)
        # 还原 inject_isolated_mtls_env 注入的 mTLS 证书 env，避免污染后续模块
        from _w3_harness import restore_w3_env
        restore_w3_env()
        shutil.rmtree(data_root, ignore_errors=True)


@pytest.fixture()
def rpc_client(isolated_http_daemon):
    return isolated_http_daemon["client"]


def _ensure_task_db_workspace(data_root: str, ws_id: int, name: str, root: str) -> None:
    """在隔离 daemon 的 task-DB `workspaces` 表插入/更新权威 workspace 行。

    与 test_lease_rpc.py 的 lease_env fixture 同源：Rust task handler 的
    lease/apply/close 依赖 task-DB `workspaces` 表绑定（active_workspace_id /
    task_bound_workspace_id），HTTP `workspace.register` 只写 daemon 注册表
    （daemon_workspaces），两者必须一致否则 E_IDENTITY_NOT_WIRED。
    """
    import sqlite3

    task_db = os.path.join(data_root, "task.db")
    if not os.path.exists(task_db):
        raise RuntimeError(f"task-DB 不存在: {task_db}")
    conn = sqlite3.connect(task_db)
    try:
        conn.execute(
            "INSERT OR REPLACE INTO workspaces (id, name, root_path, created_at, is_active) "
            "VALUES (?, ?, ?, ?, 1)",
            (ws_id, name, root, time.time()),
        )
        conn.commit()
    finally:
        conn.close()


@pytest.fixture()
def qa_workspace(isolated_http_daemon, rpc_client):
    """在隔离 daemon 注册临时 workspace，返回 dict(workspace_id, workspace_instance_id, root, name)。

    注册流程：
    1. HTTP `workspace.register` → 拿权威 workspace_id（daemon 注册表）；
    2. 同步 task-DB `workspaces` 行（Rust 任务写面绑定来源）。

    stale 依据（本批新增 workspace_instance_id）：
    旧断言/用法：仅返回数字 workspace_id，下游 task.create / agent.register / lease.* 只传 workspace_id。
    现状权威：daemon 路由层已强制要求非空字符串 workspace_instance_id，缺失即 fail-closed
      - rust_ext/src/daemon/task_loop/create.rs:36-37（ERR_TASK_WORKSPACE_INSTANCE_REQUIRED）
      - rust_ext/src/daemon/task_loop/create.rs:277-287（空实例 → E_TASK_WORKSPACE_INSTANCE_REQUIRED）
      - rust_ext/src/daemon/workspace_reconciliation.rs:74-80（禁止空实例合成 ws-{id}）
    故此处从 `workspace.register` 回包透出 daemon 颁发的权威 instance id，
    供下游写面显式传入（测试侧对齐新语义，非弱化断言）。
    """
    data_root = isolated_http_daemon["data_root"]
    root = tempfile.mkdtemp(prefix="cw_qa_ws_")
    name = f"qa-ws-{uuid.uuid4().hex[:8]}"
    reg = rpc_client.call("workspace.register", {
        "name": name,
        "client_view_root": root,
        "description": "QA convergence workspace",
    })
    ws_id = reg.get("workspace_id")
    # daemon 颁发的权威 workspace_instance_id（必填字符串），回包字段名见
    # server/daemon_client.py:3266 workspace_register 及 daemon 侧 WORKSPACE_CAPTURE。
    ws_inst = reg.get("workspace_instance_id")
    _ensure_task_db_workspace(data_root, ws_id, name, root)
    yield {
        "workspace_id": ws_id,
        "workspace_instance_id": ws_inst,
        "root": root,
        "name": name,
    }
    shutil.rmtree(root, ignore_errors=True)


def call_rpc(client, method: str, params: dict):
    """便捷 RPC 调用：返回 result dict（DaemonRemoteError 原样上抛）。"""
    return client.call(method, params)


def _ensure_codegraph_seed_tables(data_root: str) -> None:
    """在隔离 codegraph 库补齐 5 张读面依赖表（t2 缺陷溯源修复）。

    根因：隔离 daemon 的 codegraph 库（USERPROFILE=data_root 下默认
    data_root/.callwarden/callwarden.db）由 build_graph 经
    storage::initialize_or_migrate 初始化，只含 storage.rs 的 canonical schema；
    而 build_context.* / clone 读组经 open_query_connection 查同一 codegraph
    库的 5 张表在其中根本没有 DDL：
      - workspace_build_contexts / resolved_edges：仅存在于
        toolchain.rs 的 TOOLCHAIN_SCHEMA_DDL（ToolchainStore 在 toolchain 库
        ——隔离环境即任务库——建表），codegraph schema 不含；
      - clone_groups / clone_group_members / clone_pairs：Rust daemon 从不创建
        （detect_clones 写面只 INSERT clone_pairs 且无 CREATE；见
        compat_native_handlers.handle_detect_clones / job_runner.exec_clone_detect）。
    生产库 ~/.callwarden/callwarden.db 里这些表由 Python 时代 db 层
    （db_clone_groups.py 等）历史创建并保留；隔离库是新文件，缺表导致
    list_build_contexts / get_build_context / get_active_build_context /
    get_resolved_edges / count_resolved_edges / list_clone_groups /
    get_clone_group_detail 七个工具 no such table → t2 判 DEFECT。

    注意：不能把 codegraph 库并入任务库（CW_DAEMON_CODEGRAPH_DB_TEMPLATE=任务库）
    来复用 ToolchainStore 建表——任务库与 codegraph 库都有 workspaces 表且
    schema 不同（任务库 workspaces 由 daemon 启动建表，列集与 storage.rs 的
    codegraph workspaces 不一致），合并会触发 schema 冲突，导致多数工具
    snapshot/前置失败、PASS 数从 >=100 掉到 24。故采用本助手在 codegraph 库
    显式建表的正解：表结构逐字复刻生产库实测 DDL（clone 三表）与
    TOOLCHAIN_SCHEMA_DDL（build_context 两表 + 索引），保持隔离库与生产库一致。
    """
    import sqlite3

    # stale 修正（REQ-PYTEST-BASELINE step#3，2026-12-02）：隔离 daemon spawn 助手
    # 已将 USERPROFILE 重定向到 data_root/userhome（见 _spawn_isolated_daemon），
    # codegraph 库真实落点为 data_root/userhome/.callwarden/callwarden.db（旧路径
    # data_root/.callwarden/callwarden.db 已不复存在）。兼容性探测：新路径优先，
    # 旧路径保留回退以防 spawn 助手将来重定向策略再变。
    candidates = [
        os.path.join(data_root, "userhome", ".callwarden", "callwarden.db"),
        os.path.join(data_root, ".callwarden", "callwarden.db"),
    ]
    codegraph_db = next((p for p in candidates if os.path.exists(p)), candidates[0])
    if not os.path.exists(codegraph_db):
        raise RuntimeError(
            f"隔离 codegraph 库不存在（候选: {[os.path.relpath(p, data_root) for p in candidates]}）: {codegraph_db}")
    ddl = [
        # ---- TOOLCHAIN_SCHEMA_DDL（toolchain.rs:34-92）原样复刻 ----
        """CREATE TABLE IF NOT EXISTS workspace_build_contexts (
    workspace_id INTEGER NOT NULL,
    build_context_hash TEXT NOT NULL,
    name TEXT DEFAULT '',
    compile_flags TEXT DEFAULT '[]',
    defines TEXT DEFAULT '{}',
    include_paths TEXT DEFAULT '[]',
    is_active INTEGER DEFAULT 0,
    created_at REAL NOT NULL,
    PRIMARY KEY (workspace_id, build_context_hash)
)""",
        """CREATE TABLE IF NOT EXISTS resolved_edges (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    workspace_id INTEGER NOT NULL,
    build_context_hash TEXT NOT NULL,
    caller_symbol_id INTEGER NOT NULL,
    callee_symbol_id INTEGER NOT NULL,
    callee_name TEXT NOT NULL,
    callee_file TEXT DEFAULT '',
    call_line INTEGER DEFAULT 0,
    resolution_method TEXT DEFAULT '',
    created_at REAL NOT NULL,
    UNIQUE(workspace_id, build_context_hash, caller_symbol_id, callee_symbol_id, call_line)
)""",
        "CREATE INDEX IF NOT EXISTS idx_build_contexts_ws ON workspace_build_contexts(workspace_id)",
        "CREATE INDEX IF NOT EXISTS idx_build_contexts_active ON workspace_build_contexts(workspace_id, is_active)",
        "CREATE INDEX IF NOT EXISTS idx_resolved_edges_ws_ctx ON resolved_edges(workspace_id, build_context_hash)",
        "CREATE INDEX IF NOT EXISTS idx_resolved_edges_caller ON resolved_edges(caller_symbol_id)",
        "CREATE INDEX IF NOT EXISTS idx_resolved_edges_callee ON resolved_edges(callee_symbol_id)",
        # ---- clone 三表：生产库 ~/.callwarden/callwarden.db 实测 DDL ----
        """CREATE TABLE IF NOT EXISTS clone_groups (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    workspace_id INTEGER NOT NULL,
    group_hash TEXT NOT NULL,
    clone_type INTEGER NOT NULL,
    token_hash TEXT NOT NULL DEFAULT '',
    similarity REAL DEFAULT 0.0,
    representative_symbol_id INTEGER NOT NULL,
    member_count INTEGER DEFAULT 0,
    created_at REAL NOT NULL,
    UNIQUE(workspace_id, group_hash)
)""",
        """CREATE TABLE IF NOT EXISTS clone_group_members (
    group_id INTEGER NOT NULL,
    symbol_id INTEGER NOT NULL,
    PRIMARY KEY (group_id, symbol_id)
)""",
        """CREATE TABLE IF NOT EXISTS clone_pairs (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    workspace_id INTEGER NOT NULL,
    symbol_a_id INTEGER NOT NULL,
    symbol_b_id INTEGER NOT NULL,
    clone_type INTEGER NOT NULL,
    similarity REAL NOT NULL,
    token_hash TEXT NOT NULL DEFAULT '',
    lines_a INTEGER DEFAULT 0,
    lines_b INTEGER DEFAULT 0,
    detected_at REAL NOT NULL
)""",
    ]
    conn = sqlite3.connect(codegraph_db, timeout=15)
    try:
        for stmt in ddl:
            conn.execute(stmt)
        conn.commit()
    finally:
        conn.close()


# ----------------------------------------------------------------------
# T1 种子 workspace fixture(全功能全量测试基建)
# ----------------------------------------------------------------------
_SEED_SAMPLE_DIR = os.path.join(os.path.dirname(os.path.abspath(__file__)), "seed_sample")


@pytest.fixture(scope="module")
def seed_workspace(isolated_http_daemon):
    """已 build_graph 的种子 workspace,供全量测试(T2 MCP / T3 CLI)真实调用用。

    与 qa_workspace(空目录)不同,seed_workspace 把 tests/convergence/seed_sample
    的多语言样本代码拷进隔离 workspace root 并 build_graph,产出可查询的真实
    符号图谱(符号/调用边),再从真实 query 结果提取已知符号名,装配 SeedContext
    供 param_provider 产真实前置状态参数。

    module-scoped:全量测试单次 build_graph 复用,避免每个用例重建(build_graph
    是慢方法)。

    返回 dict:
      - client: 该隔离 daemon 的 HttpDaemonRpcClient
      - endpoint: HTTP 端点
      - ctx: param_provider.SeedContext(已填真实前置状态)
      - workspace_id / workspace_instance_id / root
      - stats: build_graph 后的 query.stats 结果(用于断言符号非空)
    """
    from callwarden.server.daemon_client import HttpDaemonRpcClient
    from param_provider import SeedContext

    data_root = isolated_http_daemon["data_root"]
    endpoint = isolated_http_daemon["endpoint"]

    # 独立 client(与其他 fixture 隔离,显式 configure 种子 root)
    root = tempfile.mkdtemp(prefix="cw_seed_ws_")
    # 拷贝种子样本代码到 workspace root
    for fname in os.listdir(_SEED_SAMPLE_DIR):
        src = os.path.join(_SEED_SAMPLE_DIR, fname)
        if os.path.isfile(src):
            shutil.copy2(src, os.path.join(root, fname))

    # stale 修正（族8，2026-11-24）：同 isolated_http_daemon，CA pin 必须指向
    # 隔离 manifest（否则 discover() 取真实 HOME 生产 manifest 的 CA）。
    client = HttpDaemonRpcClient(
        endpoint=endpoint,
        manifest_path=_isolated_manifest_path(data_root),
        verify_health=False,
        validate_manifest=False,
        timeout=180,
    )

    # 1. 注册 workspace(拿权威 instance id)
    reg = client.call("workspace.register", {
        "name": f"seed-{uuid.uuid4().hex[:8]}",
        "client_view_root": root,
        "description": "T1 seed workspace (build_graph 样本)",
    })
    ws_id = reg.get("workspace_id")
    ws_inst = reg.get("workspace_instance_id")
    _ensure_task_db_workspace(data_root, ws_id, reg.get("name", "seed"), root)

    # 2. build_graph(全量解析种子样本,慢方法但样本小,秒级)
    build = client.call("workspace.build_graph", {"workspace_instance_id": ws_inst})

    # 2a. stale 修正（REQ-PYTEST-BASELINE step#3，2026-12-02）：daemon 演进后
    #     build_graph 转后台单飞执行（回包 accepted/inProgress，不再同步返回
    #     ok/symbols）。用 dry_run=true 轮询至完成，取 lastBuild（含 ok/symbols/
    #     inserted 等）作为最终构建结果，供 t1 断言与下游 publish/stats 使用。
    #     fail-loud：轮询超时硬错而非静默继续。
    _BUILD_POLL_TIMEOUT = 120
    _build_deadline = time.time() + _BUILD_POLL_TIMEOUT
    while True:
        _poll = client.call("workspace.build_graph", {
            "workspace_instance_id": ws_inst, "dry_run": True,
        })
        _last = _poll.get("lastBuild") if isinstance(_poll, dict) else None
        if isinstance(_poll, dict) and not _poll.get("inProgress") and isinstance(_last, dict):
            build = _last
            break
        if time.time() > _build_deadline:
            raise RuntimeError(
                f"build_graph 后台构建轮询超时({_BUILD_POLL_TIMEOUT}s): {_poll!r}")
        time.sleep(1)

    # 2b. 补齐 codegraph 读面 5 表(根因见 _ensure_codegraph_seed_tables)：
    #     build_context 两表 + clone 三表在 codegraph schema 无 DDL，隔离库
    #     必须显式建，否则 7 个工具 no such table → DEFECT。
    _ensure_codegraph_seed_tables(data_root)

    # 3. publish snapshot(query.* 依赖已发布 snapshot;db_path 由 daemon 返回)
    db_result = client.call("mcp.common.get_db_path_for_daemon", {})
    db_path = db_result.get("db_path") if isinstance(db_result, dict) else None
    stats = None
    known_qnames: list = []
    known_files: list = []
    if db_path:
        try:
            client.call("snapshot.publish", {
                "workspace_instance_id": ws_inst,
                "build_context_hash": "",
                "db_path": db_path,
            })
            stats = client.call("query.stats", {"workspace_instance_id": ws_inst})
            # 从真实 search 结果提取已知符号名(填 SeedContext)
            try:
                found = client.call("query.search", {
                    "workspace_instance_id": ws_inst,
                    "query": "compute",
                    "limit": 20,
                })
                rows = found if isinstance(found, list) else found.get("results", []) \
                    if isinstance(found, dict) else []
                for r in rows:
                    if not isinstance(r, dict):
                        continue
                    qn = r.get("qualified_name") or r.get("name")
                    if qn and qn not in known_qnames:
                        known_qnames.append(qn)
                    fp = r.get("file_path") or r.get("rel_path")
                    if fp and fp not in known_files:
                        known_files.append(fp)
            except Exception:
                pass  # search 失败不阻断 fixture;ctx 用样本已知默认
        except Exception:
            pass  # publish/stats 失败不阻断;标记 stats=None,用例可据此 skip

    # 样本里确定存在的符号(search 拿不到时的可靠回退)
    if not known_qnames:
        known_qnames = ["compute", "add", "multiply"]
    if not known_files:
        known_files = ["calc.py", "service.ts"]

    ctx = SeedContext(
        workspace_id=ws_id,
        workspace_instance_id=ws_inst,
        root=root,
        known_qualified_names=known_qnames,
        known_callee_names=["add", "multiply"],
        known_file_paths=known_files,
    )

    yield {
        "client": client,
        "endpoint": endpoint,
        "ctx": ctx,
        "workspace_id": ws_id,
        "workspace_instance_id": ws_inst,
        "root": root,
        "stats": stats,
        "build": build,
    }
    shutil.rmtree(root, ignore_errors=True)

# ============================================
# ADR 阶段 1（tasks.md 3.6 / Requirements 11.8、design §5.5）
# ============================================
# 测试套件收尾断言：%USERPROFILE%\.callwarden 与 C:\var\lib\callwarden 不得出现
# 新增或修改的文件。快照口径为 (size, mtime_ns)，只 stat 不读内容（生产库可达
# 1.6 GB，读内容会拖慢套件且无增益）。
#
# 忽略项（均为 daemon 自身运行期文件，与「测试套件写生产根」无关）：
# - SQLite 活跃 sidecar：*.db-wal / *.db-shm / *.db-journal
# - 顶层 runtime/ 目录（daemon 运行期 manifest/锁/端口文件）
# - *.log（daemon 审计/运行日志）
_PROD_ROOT_GUARD_IGNORE_SUFFIXES = (".db-wal", ".db-shm", ".db-journal", ".log")
_PROD_ROOT_GUARD_IGNORE_TOP_DIRS = ("runtime",)


def _production_data_roots() -> list:
    r"""生产数据根候选：用户级 ~/.callwarden 与 Windows 历史根 C:\var\lib\callwarden。"""
    home = os.environ.get("USERPROFILE") or os.environ.get("HOME") or ""
    roots = []
    if home:
        roots.append(os.path.join(home, ".callwarden"))
    roots.append(r"C:\var\lib\callwarden")
    return roots


def _snapshot_production_roots() -> dict:
    """快照生产数据根的文件指纹：path -> (size, mtime_ns)。"""
    snapshot = {}
    for root in _production_data_roots():
        if not os.path.isdir(root):
            continue
        for dirpath, dirnames, filenames in os.walk(root):
            if os.path.abspath(dirpath) == os.path.abspath(root):
                dirnames[:] = [
                    d for d in dirnames if d not in _PROD_ROOT_GUARD_IGNORE_TOP_DIRS
                ]
            for name in filenames:
                if name.endswith(_PROD_ROOT_GUARD_IGNORE_SUFFIXES):
                    continue
                path = os.path.join(dirpath, name)
                try:
                    st = os.stat(path)
                except OSError:
                    continue
                snapshot[path] = (st.st_size, st.st_mtime_ns)
    return snapshot


@pytest.fixture(scope="session", autouse=True)
def assert_production_data_root_unchanged():
    """session 收尾断言：生产数据根无新增/修改文件（Req 11.8, Property 19 前置）。

    该 fixture 自动生效于整个 tests/convergence 套件；失败信息列出具体路径，
    便于定位是哪个用例写了生产根（修复方式：改用 data_class=test 的隔离数据根）。
    """
    before = _snapshot_production_roots()
    yield
    after = _snapshot_production_roots()
    created = sorted(set(after) - set(before))
    modified = sorted(
        path for path in set(after) & set(before) if after[path] != before[path]
    )
    assert not created and not modified, (
        "测试套件在 Production_Data_Root 产生或被修改了文件（Req 11.8）：\n"
        f"  新增: {created}\n"
        f"  修改: {modified}\n"
        "测试必须使用 data_class=test 的独立数据根。"
    )
