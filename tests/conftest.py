"""pytest 全局配置：测试数据库隔离（防止污染 ~/.callwarden/callwarden.db）"""
import os
import sys

import pytest

from callwarden import config as _cw_config
from callwarden.db import db_base as _db_base

# Windows：进程内 Rust ext 的哨兵连接（rust_ext/src/db_conn.rs 的 SENTINELS）
# 会为每个 .db 保留一条常驻连接，钉住文件句柄。临时库（NamedTemporaryFile /
# TemporaryDirectory）在测试 teardown 清理时因此报 PermissionError
# [WinError 32]。哨兵是为 POSIX 同进程双 SQLite 实例的 -shm 撕裂防护而设，
# Windows 按文件句柄加锁免疫该撕裂，故测试进程在 Windows 显式关闭哨兵；
# CW_RUST_SENTINEL_CONN=0 是 db_conn.rs 的既有诊断门，显式设置者优先。
if sys.platform == "win32":
    os.environ.setdefault("CW_RUST_SENTINEL_CONN", "0")

# PKI 不属于「每测试可变状态」：`_isolate_db_path` 隔离 CALLWARDEN_DIR 只为让
# manifest / registry / dedup 等测试产物落 tmp，不能连带把 mTLS 身份目录
# （真实 USER_HOME 下的 .callwarden/pki）换到空 tmp。否则任何未显式注入证书的
# `HttpDaemonRpcClient` 都会在装配 SSL 上下文时 fail-closed
# （E_MTLS_CLIENT_CERT_MISSING），把「daemon 不可达」等真实断言掩盖成证书缺失。
# 在 fixture monkeypatch 生效前捕获真实值，供下方 fixture 覆盖 get_pki_dir()。
_REAL_PKI_DIR = _cw_config.get_pki_dir()


def pytest_configure(config):
    """注册 baseline_exempt marker（REQ-PYTEST-BASELINE 测试基建）。

    豁免用例统一 `@pytest.mark.baseline_exempt(reason="...")` 标记；reason
    必填，且须与 .design/pytest-baseline-reconciliation/exemptions.md 清单
    同步登记（AC-2：marker / 清单 / collect-only 三方集合相等）。
    本文件属测试基建，非生产代码；marker 不入 pyproject.toml（AC-4）。
    """
    config.addinivalue_line(
        "markers",
        "baseline_exempt(reason): 历史基线红对账显式豁免（REQ-PYTEST-BASELINE）。"
        "reason 必填，与 .design/pytest-baseline-reconciliation/exemptions.md 同步登记。",
    )


def pytest_collection_modifyitems(config, items):
    """collection 阶段按 reason 跳过 baseline_exempt 用例（显式豁免，可检索）。

    跳过原因统一带 `baseline_exempt:` 前缀，全量报告中与裸 skip 可区分；
    禁止在测试文件内使用裸 `pytest.mark.skip` 掩盖基线红项。
    """
    for item in items:
        marker = item.get_closest_marker("baseline_exempt")
        if marker is None:
            continue
        reason = ""
        if marker.kwargs:
            reason = str(marker.kwargs.get("reason") or "").strip()
        if not reason:
            reason = "（reason 未填写，见 exemptions.md）"
        item.add_marker(
            pytest.mark.skip(reason=f"baseline_exempt: {reason}")
        )


@pytest.fixture(scope="module")
def w3_live(tmp_path_factory):
    """W3 家族共享隔离 daemon 权威栈（模块级，退出 kill proc）。

    统一「需 live daemon」测试的建栈方式（模式A USERPROFILE 重定向 + workspace.register
    + task-DB seed + 空 codegraph snapshot.publish），不依赖后台常驻 daemon（W8 不稳）。
    返回 dict：client / inst(workspace_instance_id) / endpoint / proc / data_root。
    """
    from _w3_harness import setup_w3_client

    data_root = str(tmp_path_factory.mktemp("w3_live_"))
    root_path = data_root + "/repo"
    client, inst, endpoint, proc = setup_w3_client(data_root, root_path, ws_id=1)
    if proc is None:
        pytest.skip("未找到隔离 cw-daemon 二进制，跳过 live 用例")
    try:
        yield {"client": client, "inst": inst, "endpoint": endpoint, "proc": proc,
               "data_root": data_root}
    finally:
        proc.kill()
        # ADR-002 单轨 mTLS：还原 setup_w3_client 注入的隔离身份 env
        # （模块级生命周期结束，避免污染同进程后续测试的证书解析）。
        from _w3_harness import restore_w3_env
        restore_w3_env()


@pytest.fixture(autouse=True)
def _isolate_db_path(tmp_path, monkeypatch):
    """自动隔离测试数据库路径，避免污染 ~/.callwarden/callwarden.db"""
    def _fake_get_project_db_path(project_root: str = "") -> str:
        return str(tmp_path / "test_isolated.db")

    monkeypatch.setattr(_cw_config, "get_project_db_path", _fake_get_project_db_path)
    monkeypatch.setattr(_db_base, "get_project_db_path", _fake_get_project_db_path)
    # 隔离 CALLWARDEN_DIR：manifest / registry / dedup 换到每测试独立 tmp 目录，
    # 避免连续/并发测试共享真实 HOME manifest 被写空 → JSONDecodeError →
    # E_HTTP_MANIFEST_STALE（W4，实测复现）。
    _isolated_dir = tmp_path / "callwarden_dir"
    _isolated_dir.mkdir(parents=True, exist_ok=True)
    monkeypatch.setattr(_cw_config, "CALLWARDEN_DIR", str(_isolated_dir))

    def _pki_dir_ignoring_isolation() -> str:
        override = os.environ.get("CW_PKI_DIR", "").strip()
        return override or _REAL_PKI_DIR

    monkeypatch.setattr(_cw_config, "get_pki_dir", _pki_dir_ignoring_isolation)
    yield
    # CI-DEBT 深水区正式修法后，Rust 侧 DB 访问一律「每次调用独立短连接 +
    # 写后 wal_checkpoint(TRUNCATE) drain」（见 rust_ext/src/db_conn.rs），
    # 进程内不再持有长活连接，句柄随短连接 drop 即释放，无需额外清理。


class RouteStub:
    """`route_task_read` / `route_task_write` 的可编程替身。

    daemon authority 化（RP-09）后 CLI 的任务读写不再直连本地 DB，而是经
    ``route_task_read`` / ``route_task_write`` 走 daemon RPC。单测用本替身记录
    ``(kind, method, params)`` 调用契约并按 method 回放预设 payload，即可在无
    daemon 环境下断言「CLI 走对了 RPC 且渲染了 daemon 回包」这一现代语义。

    默认**不**执行 fallback（纯 RPC 模式）；需要验证 legacy 本地回落时显式设置
    ``use_fallback = True``。
    """

    def __init__(self) -> None:
        self.calls: list = []
        self.use_fallback = False
        self._replies: dict = {}

    # ---- 配置 ----
    def reply(self, method: str, payload):
        """为某个 RPC method 预设回包。"""
        self._replies[method] = payload
        return self

    # ---- 查询 ----
    @property
    def methods(self) -> list:
        return [c[1] for c in self.calls]

    def last_params(self, method: str):
        for _kind, m, params in reversed(self.calls):
            if m == method:
                return params
        return None

    def count(self, method: str) -> int:
        return self.methods.count(method)

    # ---- 替身实现 ----
    def _dispatch(self, kind: str, method: str, params, fallback):
        self.calls.append((kind, method, dict(params or {})))
        if method in self._replies:
            return self._replies[method]
        if self.use_fallback and callable(fallback):
            return fallback()
        return {}

    def read(self, method, params=None, fallback=None):
        return self._dispatch("read", method, params, fallback)

    def write(self, method, params=None, fallback=None):
        return self._dispatch("write", method, params, fallback)


@pytest.fixture
def route_stub(monkeypatch):
    """安装 route_task_read/route_task_write 替身（daemon authority 语义）。"""
    from callwarden.cli import main as _cli_main

    stub = RouteStub()
    monkeypatch.setattr(_cli_main, "route_task_read", stub.read, raising=False)
    monkeypatch.setattr(_cli_main, "route_task_write", stub.write, raising=False)
    return stub

