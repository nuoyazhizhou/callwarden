"""TP-08M MCP wire 集合/schema 提取器（A2 隔离采集及写入前校验版）。

两种运行模式（由环境变量选择；不设任何 CW_A2_* 时回放 TP-06 原配置）：

A2 本轮模式（显式隔离参数全部就绪才允许启动，缺一即拒）:
    CW_A2_DAEMON_EXE      本轮显式离线 daemon 候选绝对路径（必须位于候选树内）
    CW_A2_DAEMON_SHA256   本轮受信摘要（sha256 hex，与实际字节现场复算比对）
    CW_A2_OUT             本轮树外输出 JSON 绝对路径（成功才原子提交）
    CW_A2_RUN_ROOT        本轮独占 run 树外根（独占 HOME/registry/日志/报告）
    CW_A2_MATRIX          矩阵 258 工具名清单 JSON（树外；含 names/total_tools）
    CW_A2_GUARD_PROBE=1   仅执行启动前守卫，绝不启动任何子进程（故障注入探针）
    CW_A2_PROBE_OUT       守卫探针结果输出路径

TP-06 回放模式（原路径配置与冻结摘要原样保留，可回放）:
    CW_TP06_DAEMON_EXE    TP-06 候选覆盖（原样保留）
    CW_TP08M_RUN_ROOT     run 根覆盖（原样保留）
    输出                   docs/testing/manifests/mcp/mcp_tools.json（TP-06 正式清单，
                          本轮 A2 模式禁止触碰）

提取方式（真实子进程 wire，非进程内 manager）：
- 以真实子进程启动 `cw.py server`（FastMCP stdio 传输），经 mcp 官方客户端
  `stdio_client` + `ClientSession` 说 wire 协议：`initialize` → `list_tools`
  （按 `nextCursor` 翻页直至穷尽）→ 断开。仅此两类 RPC，禁止业务 RPC。
- 逐工具提取 name / title / description / inputSchema / outputSchema。

启动前守卫（任何一条不满足即拒绝启动，绝不产生子进程）：
- E_ARTIFACT_MISSING                候选缺失或不是普通文件
- E_SHARED_PATH_REJECTED            落在 canonical 仓 / 共享构建区 / 生产 HOME /
                                    生产 runtime/current /（A2 模式）共享验收临时区
- E_ARTIFACT_PATH_OUT_OF_ISOLATED_ROOT  A2 模式下候选不在隔离候选树内
- E_ARTIFACT_HASH_MISMATCH          现场复算 sha256 与受信摘要不符

运行时校验（任一失败非零退出，旧输出字节不变）：
- E_EMPTY_TOOL_SET / E_EMPTY_TOOL_NAME / E_DUPLICATE_NAMES /
  E_EMPTY_INPUT_SCHEMA / E_CURSOR_LOOP / E_PAGINATION_LIMIT /
  E_TRANSPORT_DISCONNECT / E_EXTRACT_FAILED

startup 隔离（沿用 TP-07 教训并扩清继承面）：MCP server 子进程的
USERPROFILE / HOME / CALLWARDEN_HOME / CALLWARDEN_DB /
CALLWARDEN_DAEMON_REGISTRY_DB 全部指向独占 run 根；清除继承的共享端点、
凭据与发现路径（transport/bind/endpoint/config/data-root/task-db/bridge/
PKI/principal/session/proxy）；CW_DAEMON_BIN 钉到启动前验过字节的候选，
autostart 若拉起 daemon 也只可能落在独占 HOME 的 manifest/registry 与
独占 loopback endpoint 上。
"""

from __future__ import annotations

import hashlib
import json
import os
import subprocess
import sys
import time
from pathlib import Path

from mcp import ClientSession
from mcp.client.stdio import StdioServerParameters, stdio_client

REPO_ROOT = Path(__file__).resolve().parents[4]
# TP-06 正式清单（原样保留；A2 模式禁改）
OUT = REPO_ROOT / "docs" / "testing" / "manifests" / "mcp" / "mcp_tools.json"
RUN_ROOT = Path(os.environ.get(
    "CW_TP08M_RUN_ROOT", r"C:/Users/wanpi/AppData/Local/Temp/cw-acceptance/TP-08M"))
PYTHON = sys.executable
# TP-06 冻结 daemon 候选（sha256 6324df12…）。MCP server 启动时 daemon_autostart
# 会按 `_find_daemon_binary()` 解析并可能 spawn 一个 daemon；必须把它钉到本候选，
# 否则 ambient 环境里的 CW_DAEMON_BIN（本机指向生产 runtime/current）会让 server
# 去启动**生产 daemon**——这正是「禁止 production 发现」要堵的漏洞。
DAEMON_CANDIDATE = Path(os.environ.get(
    "CW_TP06_DAEMON_EXE",
    r"C:/Users/wanpi/AppData/Local/Temp/cw-acceptance/TP-06/src/rust_ext/target/release/cw-daemon.exe"))
TP06_DAEMON_SHA256 = "6324df120c850e45cee43349e3353e2fb88808e436127cbf9025c9e0a0e8859d"

# ---- A2 本轮显式隔离输入（全部就绪才允许启动） ----
A2_ENV_KEYS = ("CW_A2_DAEMON_EXE", "CW_A2_DAEMON_SHA256", "CW_A2_OUT",
               "CW_A2_RUN_ROOT", "CW_A2_MATRIX")
MATRIX_EXPECTED_TOTAL = 258
MAX_PAGES = 50

# 共享路径黑名单（canonical 仓、共享构建区、生产 HOME）
_SHARED_ROOTS = (
    r"C:/git_work/callwarden",
    r"C:/Users/wanpi/cw-build",
    r"C:/Users/wanpi/.callwarden",
)
# 共享验收临时区（TP-06 候选与旧 run 根所在；仅 A2 模式视为共享）
_SHARED_ACCEPTANCE_TEMP = r"C:/Users/wanpi/AppData/Local/Temp/cw-acceptance"

# 清除继承的共享端点、凭据与发现路径
_POPPED_ENV_KEYS = (
    "CW_DAEMON_TRANSPORT", "CW_DAEMON_HTTP_BIND", "CW_DAEMON_BINARY",
    "CW_DAEMON_HTTP_ENDPOINT", "CW_DAEMON_CONFIG", "CW_DAEMON_DATA_ROOT",
    "CW_DAEMON_TASK_DB", "CW_AUTHORITY", "CW_BRIDGE_MANIFEST",
    "CW_BRIDGE_TOKEN_FILE", "CW_CA_CERT", "CW_CLIENT_CERT", "CW_CLIENT_KEY",
    "CW_PKI_DIR", "CW_PRINCIPAL_ID", "CW_AGENT_SESSION_ID",
    "HTTP_PROXY", "HTTPS_PROXY", "http_proxy", "https_proxy",
)

_ISOLATION_RECORD: dict = {}


class ExtractError(RuntimeError):
    """带稳定错误码的提取失败（main 捕获后非零退出，旧输出字节不变）。"""

    def __init__(self, code: str, message: str):
        super().__init__(message)
        self.code = code


def _a2_mode() -> bool:
    return any(os.environ.get(k) for k in A2_ENV_KEYS)


def _candidate_path() -> Path:
    if _a2_mode():
        return Path(os.environ["CW_A2_DAEMON_EXE"])
    return DAEMON_CANDIDATE


def _expected_sha() -> str:
    if _a2_mode():
        return os.environ["CW_A2_DAEMON_SHA256"]
    return TP06_DAEMON_SHA256


def _sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def _is_under(path: Path, root: str) -> bool:
    try:
        p = os.path.normcase(os.path.realpath(str(path)))
        r = os.path.normcase(os.path.realpath(root))
        return p == r or p.startswith(r.rstrip(os.sep) + os.sep)
    except OSError:
        return False


def _is_runtime_current(path: Path) -> bool:
    parts = os.path.normcase(os.path.realpath(str(path))).split(os.sep)
    for i, part in enumerate(parts):
        if part.lower() == "runtime" and i + 1 < len(parts) \
                and parts[i + 1].lower() == "current":
            return True
    return False


def prestart_guard(candidate, expected_sha: str, mode: str = "a2") -> dict:
    """启动前验实际二进制路径及字节；任何一条不满足即拒绝启动。"""
    c = Path(candidate)
    if not c.is_file():
        raise ExtractError("E_ARTIFACT_MISSING",
                           f"daemon candidate missing or not a file: {c}")
    resolved = Path(os.path.realpath(c))
    for root in _SHARED_ROOTS:
        if _is_under(resolved, root):
            raise ExtractError(
                "E_SHARED_PATH_REJECTED",
                f"candidate {resolved} inside shared root {root}")
    if _is_runtime_current(resolved):
        raise ExtractError(
            "E_SHARED_PATH_REJECTED",
            f"candidate {resolved} resolves into production runtime/current")
    if mode == "a2" and _is_under(resolved, _SHARED_ACCEPTANCE_TEMP):
        raise ExtractError(
            "E_SHARED_PATH_REJECTED",
            f"candidate {resolved} inside shared acceptance temp "
            f"{_SHARED_ACCEPTANCE_TEMP}")
    if mode == "a2" and not _is_under(resolved, REPO_ROOT):
        raise ExtractError(
            "E_ARTIFACT_PATH_OUT_OF_ISOLATED_ROOT",
            f"candidate {resolved} outside isolated candidate tree {REPO_ROOT}")
    digest = _sha256_file(resolved)
    if digest.lower() != str(expected_sha).lower():
        raise ExtractError(
            "E_ARTIFACT_HASH_MISMATCH",
            f"sha256 mismatch: computed {digest} expected {expected_sha}")
    return {
        "allowed": True,
        "mode": mode,
        "candidate_input": str(c),
        "resolved_path": str(resolved),
        "size_bytes": resolved.stat().st_size,
        "sha256_computed": digest,
        "sha256_expected": str(expected_sha),
        "checks": ["exists", "not_shared_path", "sha256_match"],
    }


def isolated_env(candidate=None) -> dict:
    env = dict(os.environ)
    home = RUN_ROOT / "home"
    (home / ".callwarden").mkdir(parents=True, exist_ok=True)
    (home / ".callwarden" / "daemon").mkdir(parents=True, exist_ok=True)
    env["USERPROFILE"] = str(home)
    env["HOME"] = str(home)
    env["CALLWARDEN_HOME"] = str(home)
    env["CALLWARDEN_DB"] = str(home / ".callwarden" / "callwarden.db")
    env["CALLWARDEN_DAEMON_REGISTRY_DB"] = str(
        home / ".callwarden" / "daemon" / "registry.db")
    # 清除继承的共享端点、凭据与发现路径（不让 server 发现/连生产 daemon）
    popped = [k for k in _POPPED_ENV_KEYS if k in env]
    for k in popped:
        env.pop(k, None)
    # 钉死 autostart 目标为启动前验过字节的候选；ambient CW_DAEMON_BIN 常指向
    # 生产 runtime/current，必须显式覆盖
    pinned = str(candidate) if candidate else str(DAEMON_CANDIDATE)
    env["CW_DAEMON_BIN"] = pinned
    env["CW_TEST_MODE"] = "1"
    env["CALLWARDEN_LANG"] = "en_US"  # 固定语言，提取结果可复现
    overridden = ["USERPROFILE", "HOME", "CALLWARDEN_HOME", "CALLWARDEN_DB",
                  "CALLWARDEN_DAEMON_REGISTRY_DB", "CW_DAEMON_BIN",
                  "CW_TEST_MODE", "CALLWARDEN_LANG"]
    if _a2_mode():
        # 隔离树父目录（树名 callwarden），保证子进程 import callwarden 落在隔离树
        env["PYTHONPATH"] = str(REPO_ROOT.parent)
        overridden.append("PYTHONPATH")
    _ISOLATION_RECORD.clear()
    _ISOLATION_RECORD.update({
        "run_root": str(RUN_ROOT),
        "home": str(home),
        "daemon_bin_pinned": pinned,
        "popped_env": popped,
        "overridden_env": overridden,
        "note": "独占 HOME/USERPROFILE/CALLWARDEN_HOME/DB/registry；清除继承"
                "共享端点、凭据与发现路径；CW_DAEMON_BIN 钉到启动前验过字节的"
                "候选，daemon_autostart 若拉起 daemon 只可能落在独占 HOME 的 "
                "manifest/registry 与独占 loopback endpoint",
    })
    if not _a2_mode():
        _ISOLATION_RECORD["daemon_bin_sha256_expected"] = TP06_DAEMON_SHA256
    return env


def tool_dict(tool) -> dict:
    return {
        "name": tool.name,
        "title": getattr(tool, "title", None),
        "description": (tool.description or "")[:600],
        "inputSchema": tool.inputSchema,
        "outputSchema": getattr(tool, "outputSchema", None),
        "annotations": (tool.annotations.model_dump(exclude_none=True)
                        if getattr(tool, "annotations", None) else None),
    }


def schema_stats(schema: dict | None) -> dict:
    if not isinstance(schema, dict):
        return {"present": False}
    props = schema.get("properties") or {}
    return {
        "present": True,
        "type": schema.get("type"),
        "property_count": len(props),
        "required": schema.get("required") or [],
        "properties": sorted(props.keys()),
    }


def _load_matrix() -> dict:
    p = Path(os.environ["CW_A2_MATRIX"])
    if not p.is_file():
        raise ExtractError("E_MATRIX_MISSING", f"matrix file missing: {p}")
    try:
        d = json.loads(p.read_text(encoding="utf-8"))
    except (ValueError, OSError) as exc:
        raise ExtractError("E_MATRIX_INVALID", f"matrix file unreadable: {exc}")
    names = d.get("names")
    if not isinstance(names, list) or not names:
        raise ExtractError("E_MATRIX_INVALID", "matrix file has no names list")
    total = d.get("total_tools", len(names))
    if len(names) != MATRIX_EXPECTED_TOTAL or total != MATRIX_EXPECTED_TOTAL:
        raise ExtractError(
            "E_MATRIX_INVALID",
            f"matrix total {total}/{len(names)} != expected "
            f"{MATRIX_EXPECTED_TOTAL}")
    if len(set(names)) != len(names):
        raise ExtractError("E_MATRIX_INVALID", "matrix names contain duplicates")
    return {"source": str(p), "sha256": _sha256_file(p),
            "total": len(names), "names": sorted(str(n) for n in names)}


async def _collect_tools(session) -> dict:
    """initialize + tools/list 翻页至 cursor 穷尽；逐名严格校验。

    仅此两类 RPC；空结果/重名/空 schema/cursor 循环/超限/断连一律抛
    ExtractError（main 捕获后非零退出且旧输出字节不变）。
    """
    try:
        init = await session.initialize()
        tools: list[dict] = []
        cursor = None
        pages = 0
        seen_names: set[str] = set()
        seen_cursors: set[str] = set()
        duplicates: list[str] = []
        while True:
            pages += 1
            if pages > MAX_PAGES:  # 翻页保护（超限）
                raise ExtractError(
                    "E_PAGINATION_LIMIT",
                    f"pagination exceeded {MAX_PAGES} pages")
            result = await session.list_tools(cursor=cursor)
            for t in result.tools:
                name = t.name
                if not isinstance(name, str) or not name.strip():
                    raise ExtractError(
                        "E_EMPTY_TOOL_NAME",
                        f"tool with empty/invalid name: {name!r}")
                if name in seen_names:
                    duplicates.append(name)
                seen_names.add(name)
                schema = getattr(t, "inputSchema", None)
                if not isinstance(schema, dict) or not schema:
                    raise ExtractError(
                        "E_EMPTY_INPUT_SCHEMA",
                        f"tool {name!r} has empty/invalid inputSchema")
                tools.append(tool_dict(t))
            cursor = result.nextCursor
            if not cursor:
                break
            if cursor in seen_cursors:  # cursor 循环
                raise ExtractError(
                    "E_CURSOR_LOOP",
                    f"nextCursor repeated: {cursor}")
            seen_cursors.add(cursor)
        if not tools:  # 空结果
            raise ExtractError("E_EMPTY_TOOL_SET", "server returned no tools")
        if duplicates:  # 重名
            raise ExtractError(
                "E_DUPLICATE_NAMES",
                f"duplicate tool names: {sorted(set(duplicates))[:10]}")
    except ExtractError:
        raise
    except BaseExceptionGroup as eg:  # anyio/mcp 会包裹传输层异常
        code, msg = _classify_group(eg)
        raise ExtractError(code, msg)
    except (ConnectionError, OSError, EOFError) as exc:
        raise ExtractError("E_TRANSPORT_DISCONNECT",
                           f"{type(exc).__name__}: {exc}")
    return {"init": init, "tools": tools, "pages": pages,
            "duplicates": duplicates}


async def extract() -> dict:
    mode = "a2" if _a2_mode() else "tp06"
    candidate = _candidate_path()
    guard = prestart_guard(candidate, _expected_sha(), mode)
    matrix = _load_matrix() if mode == "a2" else None
    params = StdioServerParameters(
        command=PYTHON,
        args=[str(REPO_ROOT / "cw.py"), "server"],
        env=isolated_env(candidate),
        cwd=str(REPO_ROOT),
    )
    try:
        async with stdio_client(params) as (read, write):
            async with ClientSession(read, write) as session:
                collected = await _collect_tools(session)
    except ExtractError:
        raise
    except BaseExceptionGroup as eg:  # anyio/mcp 会包裹传输层异常
        code, msg = _classify_group(eg)
        raise ExtractError(code, msg)
    except (ConnectionError, OSError, EOFError) as exc:
        raise ExtractError("E_TRANSPORT_DISCONNECT",
                           f"{type(exc).__name__}: {exc}")

    init = collected["init"]
    tools = collected["tools"]
    data = {
        "schema": "mcp-tools/v1",
        "card": "TP-08M-A2" if mode == "a2" else "TP-08M",
        "mode": mode,
        "source_revision": _head(),
        "generated_at": time.strftime("%Y-%m-%dT%H:%M:%S"),
        "transport": "stdio (真实子进程 cw.py server; 仅 initialize+tools/list)",
        "binary_verification": guard,
        "isolation": dict(_ISOLATION_RECORD),
        "initialize": {
            "protocolVersion": getattr(init, "protocolVersion", None),
            "serverName": (init.serverInfo.name if init.serverInfo else None),
            "serverVersion": (init.serverInfo.version if init.serverInfo else None),
            "instructions_present": bool(getattr(init, "instructions", "")),
        },
        "tool_count": len(tools),
        "pagination_pages": collected["pages"],
        "duplicate_names": collected["duplicates"],
        "tools": tools,
        "schema_summary": {
            t["name"]: schema_stats(t["inputSchema"]) for t in tools
        },
    }
    if matrix is not None:
        actual = sorted(t["name"] for t in tools)
        data["matrix_check"] = {
            "matrix_source": matrix["source"],
            "matrix_sha256": matrix["sha256"],
            "matrix_total": matrix["total"],
            "actual_total": len(actual),
            "missing_in_actual": sorted(set(matrix["names"]) - set(actual)),
            "extra_in_actual": sorted(set(actual) - set(matrix["names"])),
        }
    return data


def _classify_group(eg: BaseExceptionGroup) -> tuple[str, str]:
    leaves: list[BaseException] = []

    def walk(e):
        if isinstance(e, BaseExceptionGroup):
            for s in e.exceptions:
                walk(s)
        else:
            leaves.append(e)
    walk(eg)
    try:
        import anyio
        transportish = (ConnectionError, OSError, EOFError,
                        anyio.BrokenResourceError, anyio.ClosedResourceError,
                        anyio.EndOfStream)
    except Exception:
        transportish = (ConnectionError, OSError, EOFError)
    for e in leaves:
        if isinstance(e, transportish):
            return "E_TRANSPORT_DISCONNECT", f"{type(e).__name__}: {e}"
    return "E_EXTRACT_FAILED", "; ".join(
        f"{type(e).__name__}: {e}" for e in leaves[:3])


def _head() -> str:
    r = subprocess.run(["git", "rev-parse", "HEAD"], cwd=REPO_ROOT,
                       capture_output=True, text=True)
    return r.stdout.strip()


def _atomic_write(path: Path, payload: bytes) -> None:
    """成功才原子提交：同目录临时文件 + os.replace，失败路径永不触碰旧输出。"""
    path.parent.mkdir(parents=True, exist_ok=True)
    tmp = path.with_name(path.name + ".tmp")
    with open(tmp, "wb") as f:
        f.write(payload)
        f.flush()
        os.fsync(f.fileno())
    os.replace(tmp, path)


def _fail(code: str, message: str, out_path: Path) -> int:
    """失败路径：写树外故障记录，旧输出字节不变，非零退出。"""
    rec = {"ok": False, "code": code, "message": message,
           "out_path": str(out_path), "out_unchanged": True,
           "ts": time.strftime("%Y-%m-%dT%H:%M:%S")}
    try:
        reports = RUN_ROOT / "reports"
        reports.mkdir(parents=True, exist_ok=True)
        (reports / "extract_failure.json").write_text(
            json.dumps(rec, ensure_ascii=False, indent=1), encoding="utf-8")
    except Exception:
        pass
    print(f"[extract-failed] {code}: {message}", file=sys.stderr)
    print(f"output untouched: {out_path}")
    return 1


def _guard_probe() -> int:
    """CW_A2_GUARD_PROBE=1：仅执行启动前守卫，绝不启动任何子进程。"""
    probe_out = Path(os.environ.get("CW_A2_PROBE_OUT")
                     or (RUN_ROOT / "reports" / "guard_probe.json"))
    try:
        rec = prestart_guard(os.environ["CW_A2_DAEMON_EXE"],
                             os.environ["CW_A2_DAEMON_SHA256"], "a2")
        rec["launched"] = False
        probe_out.parent.mkdir(parents=True, exist_ok=True)
        probe_out.write_text(json.dumps(rec, ensure_ascii=False, indent=1),
                             encoding="utf-8")
        print(json.dumps({"allowed": True, "launched": False}))
        return 0
    except ExtractError as exc:
        rec = {"allowed": False, "launched": False, "error_code": exc.code,
               "message": str(exc)}
        probe_out.parent.mkdir(parents=True, exist_ok=True)
        probe_out.write_text(json.dumps(rec, ensure_ascii=False, indent=1),
                             encoding="utf-8")
        print(json.dumps(rec))
        return 2


def main() -> int:
    import anyio

    mode = "a2" if _a2_mode() else "tp06"
    out_path = OUT
    if mode == "a2":
        missing = [k for k in A2_ENV_KEYS if not os.environ.get(k)]
        if missing:
            print("E_ISOLATION_CONFIG_INCOMPLETE: missing "
                  + ",".join(missing), file=sys.stderr)
            return 2
        global RUN_ROOT
        RUN_ROOT = Path(os.environ["CW_A2_RUN_ROOT"])
        out_path = Path(os.environ["CW_A2_OUT"])
        if os.environ.get("CW_A2_GUARD_PROBE") == "1":
            return _guard_probe()
    (RUN_ROOT / "reports").mkdir(parents=True, exist_ok=True)
    log = RUN_ROOT / "reports" / "mcp_extract.log"
    t0 = time.time()
    try:
        data = anyio.run(extract)
    except ExtractError as exc:
        return _fail(exc.code, str(exc), out_path)
    except BaseExceptionGroup as eg:
        code, msg = _classify_group(eg)
        return _fail(code, msg, out_path)
    except (ConnectionError, OSError, EOFError) as exc:
        return _fail("E_TRANSPORT_DISCONNECT",
                     f"{type(exc).__name__}: {exc}", out_path)
    dt = time.time() - t0
    data["elapsed_seconds"] = round(dt, 2)
    # 逐名非空唯一名称 + 非空对象 inputSchema 已在 _collect_tools 强校验；
    # 此处保留该字段以兼容旧输出形状（成功时恒为空表）。
    data["tools_without_input_schema"] = []

    payload = (json.dumps(data, indent=1, ensure_ascii=False) + "\n").encode("utf-8")
    _atomic_write(out_path, payload)
    digest = hashlib.sha256(
        Path(out_path).read_bytes()).hexdigest()
    log.write_text(json.dumps(
        {"elapsed": dt, "tool_count": data["tool_count"],
         "pages": data["pagination_pages"], "mode": mode,
         "out": str(out_path), "out_sha256": digest}, indent=1),
        encoding="utf-8")
    matrix_line = ""
    if "matrix_check" in data:
        mc = data["matrix_check"]
        matrix_line = (f" matrix={mc['matrix_total']} actual={mc['actual_total']}"
                       f" missing={len(mc['missing_in_actual'])}"
                       f" extra={len(mc['extra_in_actual'])}")
    print(f"tools={data['tool_count']} pages={data['pagination_pages']} "
          f"dups={len(data['duplicate_names'])} "
          f"no_schema={len(data['tools_without_input_schema'])} "
          f"elapsed={dt:.1f}s{matrix_line}")
    print(f"written: {out_path} ({len(payload)} bytes) sha256={digest}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
