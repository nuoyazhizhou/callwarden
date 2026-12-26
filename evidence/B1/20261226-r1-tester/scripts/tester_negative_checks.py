"""b1-tester 独立负向取证（不依赖 executor/reviewer 脚本，逻辑独立重写）。

neg1: tool_capture 签名显式 (name, meta)、无 VAR_KEYWORD、未知关键字 TypeError
neg2: 伪路由注入（_call_daemon_rpc / _get_daemon_client）被源码断言检出；真实两模块干净
neg3: daemon 缺失（HTTP 模式、剥离端点环境、空 manifest 目录）fail-closed 抛
      E_HTTP_MANIFEST_MISSING，无 SQLite 回落（模块无 get_db）
"""
import inspect
import importlib.util
import os
import sys
import tempfile
from unittest.mock import MagicMock

CANDIDATE = r"C:\git_work\cw-b1-iso\callwarden"
sys.path.insert(0, r"C:\git_work\cw-b1-iso")

from callwarden.server.daemon_protocol import DaemonRemoteError
from callwarden.server.tools import tools_semantic, tools_summary

results = []


def record(name, ok, detail=""):
    results.append((name, ok, detail))
    print(f"[{'PASS' if ok else 'FAIL'}] {name}: {detail}")


spec = importlib.util.spec_from_file_location(
    "b1_tester_test_mod",
    os.path.join(CANDIDATE, "tests", "test_http_compat_read_cutover.py"),
)
test_mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(test_mod)

VALID_OP_CLASSES = ("READ_ONLY", "PROTECTED_MUTATION", "GOVERNANCE_WRITE")

# ---- neg1: 签名显式、未知关键字拒绝 ----
mcp = MagicMock()
regs = test_mod._register_tools(tools_summary, mcp=mcp)
capture = mcp.tool
sig = inspect.signature(capture)
has_var_keyword = any(
    p.kind == inspect.Parameter.VAR_KEYWORD for p in sig.parameters.values()
)
record(
    "neg1_signature",
    list(sig.parameters) == ["name", "meta"] and not has_var_keyword,
    f"params={list(sig.parameters)}, VAR_KEYWORD={has_var_keyword}",
)
try:
    capture(bogus_kw=1)
    record("neg1_unknown_kw", False, "未抛 TypeError（**kwargs 吞参嫌疑）")
except TypeError as exc:
    record("neg1_unknown_kw", True, f"TypeError: {exc}")

# ---- neg2: 伪路由注入检出 ----
def evil_tool():
    return _call_daemon_rpc("summary.repo_map", {})

record(
    "neg2_pseudo_route_injected_detected",
    "_call_daemon_rpc" in inspect.getsource(evil_tool),
    "注入 _call_daemon_rpc 的 evil_tool 源码断言必命中（对照：真实工具源码无此符号）",
)
real_clean = all(
    "_call_daemon_rpc" not in inspect.getsource(fn)
    and "_get_daemon_client" not in inspect.getsource(fn)
    for mod in (tools_summary, tools_semantic)
    for fn in test_mod._register_tools(mod).values()
)
record("neg2_real_modules_clean", real_clean, "真实两模块全部工具体无伪路由符号")

# ---- neg3: daemon 缺失 fail-closed ----
for var in (
    "CW_DAEMON_BIN", "CALLWARDEN_HOME", "CALLWARDEN_WORKSPACE",
    "CALLWARDEN_DAEMON_ENDPOINT", "CW_DAEMON_ENDPOINT", "CW_DAEMON_HTTP_ENDPOINT",
):
    os.environ.pop(var, None)

import callwarden.server.daemon_client as dc
import callwarden.config as cw_config

_empty_dir = tempfile.mkdtemp(prefix="b1_tester_neg3_")
cw_config.CALLWARDEN_DIR = _empty_dir
dc.is_http_transport_enabled = lambda: True

tools3 = test_mod._register_tools(tools_summary)
name3, fn3 = next(iter(tools3.items()))
args3, kwargs3 = test_mod._make_call_args(fn3)
no_get_db = not hasattr(tools_summary, "get_db") and not hasattr(tools_semantic, "get_db")
try:
    fn3(*args3, **kwargs3)
    record("neg3_fail_closed", False, "未抛错（不应发生）")
except DaemonRemoteError as exc:
    record(
        "neg3_fail_closed",
        str(exc.code) == "E_HTTP_MANIFEST_MISSING" and no_get_db,
        f"DaemonRemoteError code={exc.code}, 无 get_db 门面={no_get_db}",
    )
except Exception as exc:  # noqa: BLE001
    record("neg3_fail_closed", False, f"{type(exc).__name__}: {exc}")

total = len(results)
passed = sum(1 for _, ok, _ in results if ok)
print(f"\n==== tester 独立负向取证: {passed}/{total} PASS ====")
sys.exit(0 if passed == total else 1)
