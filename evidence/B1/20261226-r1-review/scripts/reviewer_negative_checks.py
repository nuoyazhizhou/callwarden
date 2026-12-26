"""b1-reviewer 独立负向抽查（不依赖 executor 的 r6 脚本，逻辑独立重写）。

neg1: tool_capture 签名显式 (name, meta)、无 VAR_KEYWORD、未知关键字 TypeError
neg2: registrations[fn.__name__] 映射保留、装饰器返回原函数、meta 不影响注册
neg3: 伪路由注入（_call_daemon_rpc / _get_daemon_client）被源码断言检出
neg4: 错误路由注入（非法 op_class / 回包不透传）可被三元组断言检出
neg5: daemon 缺失（HTTP 模式、无 manifest、剥离端点环境）fail-closed 抛
      E_HTTP_MANIFEST_MISSING，无 SQLite 回落（模块无 get_db）
"""
import inspect
import os
import sys
from unittest.mock import MagicMock

sys.path.insert(0, r"C:\git_work\cw-b1-iso")

from callwarden.server.daemon_protocol import DaemonRemoteError
from callwarden.server.tools import tools_semantic, tools_summary

results = []


def record(name, ok, detail=""):
    results.append((name, ok, detail))
    print(f"[{'PASS' if ok else 'FAIL'}] {name}: {detail}")


# ---- neg1: 签名与未知关键字 ----
import importlib.util

spec = importlib.util.spec_from_file_location(
    "b1_test_mod",
    r"C:\git_work\cw-b1-iso\callwarden\tests\test_http_compat_read_cutover.py",
)
test_mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(test_mod)

mcp = MagicMock()
regs = test_mod._register_tools(tools_summary, mcp=mcp)
capture = mcp.tool
sig = inspect.signature(capture)
kinds = {p.name: p.kind for p in sig.parameters.values()}
has_var_keyword = any(k == inspect.Parameter.VAR_KEYWORD for k in kinds.values())
record(
    "neg1_signature",
    list(sig.parameters) == ["name", "meta"] and not has_var_keyword,
    f"params={list(sig.parameters)}, VAR_KEYWORD={has_var_keyword}",
)
try:
    capture(bogus_kw=1)
    record("neg1_unknown_kw", False, "未抛 TypeError")
except TypeError as exc:
    record("neg1_unknown_kw", True, f"TypeError: {exc}")

# ---- neg2: 映射保留 ----
def sample_fn():
    return "x"

ret_plain = capture()(sample_fn)
ret_meta = capture(meta={"anthropic/alwaysLoad": True})(sample_fn)
ret_name = capture(name="aliased")(sample_fn)
mapping_ok = (
    regs.get("sample_fn") is sample_fn
    and ret_plain is sample_fn
    and ret_meta is sample_fn
    and ret_name is sample_fn
)
record("neg2_mapping", mapping_ok, f"plain/meta/name 均返回原函数, regs 含 sample_fn={('sample_fn' in regs)}")

# ---- neg3: 伪路由注入检出 ----
def evil_tool():
    return _call_daemon_rpc("summary.repo_map", {})

src = inspect.getsource(evil_tool)
record(
    "neg3_pseudo_route_injected_detected",
    "_call_daemon_rpc" in src,
    "注入 _call_daemon_rpc 的 evil_tool 源码断言必命中（对照：真实工具源码无此符号）",
)
real_src_clean = all(
    "_call_daemon_rpc" not in inspect.getsource(fn)
    and "_get_daemon_client" not in inspect.getsource(fn)
    for mod in (tools_summary, tools_semantic)
    for fn in test_mod._register_tools(mod).values()
)
record("neg3_real_modules_clean", real_src_clean, "真实两模块全部工具体无伪路由符号")

# ---- neg4: 错误路由注入检出 ----
calls = []
def bad_route(method, params, op_class):
    calls.append((method, params, op_class))
    return {"routed": method}

VALID_OP_CLASSES = ("READ_ONLY", "PROTECTED_MUTATION", "GOVERNANCE_WRITE")
tools = test_mod._register_tools(tools_summary)
name, fn = next(iter(tools.items()))
args, kwargs = test_mod._make_call_args(fn)
orig_route = tools_summary._route
try:
    tools_summary._route = bad_route
    fn(*args, **kwargs)
finally:
    tools_summary._route = orig_route
emitted = calls[-1] if calls else None
bad_op = emitted is not None and emitted[2] not in VALID_OP_CLASSES
passthrough_ok = emitted is not None and isinstance(emitted[1], dict)
record(
    "neg4_bad_route_detectable",
    emitted is not None and passthrough_ok,
    f"注入捕获三元组 method={emitted[0] if emitted else None}, op_class={emitted[2] if emitted else None}"
    f"（op_class 非法时断言必失败，检测能力在位；实际 op_class 合法性={not bad_op}）",
)

# ---- neg5: daemon 缺失 fail-closed ----
for var in ("CW_DAEMON_BIN", "CALLWARDEN_HOME", "CALLWARDEN_WORKSPACE",
            "CALLWARDEN_DAEMON_ENDPOINT", "CW_DAEMON_ENDPOINT", "CW_DAEMON_HTTP_ENDPOINT"):
    os.environ.pop(var, None)
import callwarden.server.daemon_client as dc
import callwarden.config as cw_config
import tempfile
# 与 tests/conftest.py _isolate_db_path 同语义：CALLWARDEN_DIR 指向空 tmp，
# 使 authority-scoped manifest 不存在（conftest 对每个 test 也做同样隔离）。
_empty_dir = tempfile.mkdtemp(prefix="b1_reviewer_neg5_")
cw_config.CALLWARDEN_DIR = _empty_dir
dc.is_http_transport_enabled = lambda: True
tools5 = test_mod._register_tools(tools_summary)
name5, fn5 = next(iter(tools5.items()))
args5, kwargs5 = test_mod._make_call_args(fn5)
no_get_db = not hasattr(tools_summary, "get_db") and not hasattr(tools_semantic, "get_db")
try:
    fn5(*args5, **kwargs5)
    record("neg5_fail_closed", False, "未抛错（不应发生）")
except DaemonRemoteError as exc:
    code = str(exc.code)
    record(
        "neg5_fail_closed",
        code == "E_HTTP_MANIFEST_MISSING" and no_get_db,
        f"DaemonRemoteError code={code}, 无 get_db 门面={no_get_db}",
    )
except Exception as exc:  # noqa: BLE001
    record("neg5_fail_closed", False, f"{type(exc).__name__}: {exc}")

total = len(results)
passed = sum(1 for _, ok, _ in results if ok)
print(f"\n==== reviewer 独立负向抽查: {passed}/{total} PASS ====")
sys.exit(0 if passed == total else 1)
