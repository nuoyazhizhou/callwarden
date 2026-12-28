"""TP-08M MCP wire 集合/schema 提取 —— 验收套件（A3 独立验证 A2 隔离采集契约）。

selector: tests/acceptance/inventory/mcp/test_mcp_tools.py

A3 正向（独立观测，不信任清单自述值）：
- 以显式隔离参数（CW_A2_DAEMON_EXE/SHA256/OUT/RUN_ROOT/MATRIX）真实子进程运行
  A2 提取器，输出取本轮树外路径；
- 现场复算 A1 受信产物 sha256 与路径，独立核隔离根/隔离环境（端点清零）；
- 核 initialize 握手、tools/list 翻页、258 名称集合、逐工具非空 object schema；
- 保留 TP-06 历史契约：原 TP06_DAEMON_SHA256 与旧路径默认值原样可回放；
- 独立前后快照证明共享正式清单 docs/testing/manifests/mcp/mcp_tools.json 未被触动。

A3 负向（全部必须检出，失败保留旧输出）：
- 改摘要（实际字节篡改或错误受信摘要）与越界/共享/缺失路径必须在启动前失败；
- 伪造清单期望=实测（自述值自证）、重名、空 schema、cursor 循环、中断/断连检出；
- 禁止改提取器/正式清单/运行时；禁用自述值自证或跳过缺件。

运行（树外报告）：
  tokenslim run python -m pytest --noconftest \
      tests/acceptance/inventory/mcp/test_mcp_tools.py -p no:cacheprovider -v \
      --junitxml=<独立证据目录>/a3.xml
"""

from __future__ import annotations

import glob
import hashlib
import importlib.util
import json
import os
import re
import subprocess
import sys
from pathlib import Path
from types import SimpleNamespace

import pytest

REPO_ROOT = Path(__file__).resolve().parents[4]
MANIFEST = REPO_ROOT / "docs" / "testing" / "manifests" / "mcp" / "mcp_tools.json"
EXTRACTOR = REPO_ROOT / "tests" / "acceptance" / "inventory" / "mcp" / "extract_mcp_tools.py"
MATRIX_SRC = REPO_ROOT / "deliverables" / "software-company" / "tool_migration_matrix.json"

# TP-06 历史契约（原值冻结，保持可回放）
TP06_DAEMON_SHA256 = "6324df120c850e45cee43349e3353e2fb88808e436127cbf9025c9e0a0e8859d"
TP06_DAEMON_EXE_DEFAULT = (
    "C:/Users/wanpi/AppData/Local/Temp/cw-acceptance/TP-06/src/rust_ext/target/release/cw-daemon.exe"
)

# A1 受信产物（独立期望，不取自待验清单自述值）
A1_DAEMON_SHA256 = "2ee78746d809fc6c82991874d15005fc65b3627624bc1fb2e1570ed23341d57f"
A1_DAEMON_SIZE = 56653312
A3_EXPECTED_TOOLS = 258
A3_DAEMON_COPY = REPO_ROOT / "rust_ext" / "target" / "release" / "cw-daemon.exe"
A3_RUN_ROOT = Path(os.environ.get(
    "CW_A3_RUN_ROOT",
    r"C:/Users/wanpi/cw-evidence/T-1798334273160-d2dfba4f/isolated/20261226-r1"))
A3_OUT = A3_RUN_ROOT / "out" / "mcp_tools_a2.json"
A3_MATRIX_OUT = A3_RUN_ROOT / "reports" / "matrix_names_258.json"
A3_SENTINEL_OUT = A3_RUN_ROOT / "out" / "negative_sentinel.json"

# 共享路径黑名单（canonical 仓、共享构建区、生产 HOME、共享验收临时区）
SHARED_ROOTS = (
    r"C:/git_work/callwarden",
    r"C:/Users/wanpi/cw-build",
    r"C:/Users/wanpi/.callwarden",
    r"C:/Users/wanpi/AppData/Local/Temp/cw-acceptance",
)
# 继承的共享端点、凭据与发现路径（必须在子进程 env 清零）
INHERITED_ENDPOINT_KEYS = (
    "CW_DAEMON_BIN", "CW_DAEMON_BINARY", "CW_DAEMON_TRANSPORT",
    "CW_DAEMON_HTTP_BIND", "CW_DAEMON_HTTP_ENDPOINT", "CW_DAEMON_CONFIG",
    "CW_DAEMON_DATA_ROOT", "CW_DAEMON_TASK_DB", "CW_AUTHORITY",
    "CW_BRIDGE_MANIFEST", "CW_BRIDGE_TOKEN_FILE", "CW_CA_CERT",
    "CW_CLIENT_CERT", "CW_CLIENT_KEY", "CW_PKI_DIR", "CW_PRINCIPAL_ID",
    "CW_AGENT_SESSION_ID", "HTTP_PROXY", "HTTPS_PROXY", "http_proxy",
    "https_proxy", "CW_TP06_DAEMON_EXE", "CW_TP08M_RUN_ROOT",
)
A2_EXPLICIT_ENV_KEYS = (
    "CW_A2_DAEMON_EXE", "CW_A2_DAEMON_SHA256", "CW_A2_OUT",
    "CW_A2_RUN_ROOT", "CW_A2_MATRIX",
)
ENV_KEYS_TO_POP = INHERITED_ENDPOINT_KEYS + A2_EXPLICIT_ENV_KEYS + (
    "CW_A2_GUARD_PROBE", "CW_A2_PROBE_OUT", "CALLWARDEN_HOME",
    "CALLWARDEN_DB", "CALLWARDEN_DAEMON_REGISTRY_DB",
)


def _sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def _real(path) -> Path:
    return Path(os.path.realpath(str(path)))


def _is_under(path, root) -> bool:
    p = os.path.normcase(str(_real(path)))
    r = os.path.normcase(str(_real(root)))
    return p == r or p.startswith(r.rstrip(os.sep) + os.sep)


def _snapshot(path: Path) -> dict:
    assert path.is_file(), f"missing regular file: {path}"
    st = path.stat()
    return {
        "path": str(path),
        "sha256": _sha256_file(path),
        "size": st.st_size,
        "mtime_ns": st.st_mtime_ns,
    }


def _load_matrix_names() -> list[str]:
    assert MATRIX_SRC.is_file(), f"matrix source missing: {MATRIX_SRC}"
    data = json.loads(MATRIX_SRC.read_text(encoding="utf-8"))
    tools = data.get("tools")
    assert isinstance(tools, list) and tools, "matrix has no tools list"
    names = sorted(str(t["name"]) for t in tools)
    assert data.get("total_tools") == A3_EXPECTED_TOOLS
    assert len(names) == A3_EXPECTED_TOOLS, f"matrix names={len(names)}"
    assert len(set(names)) == len(names), "matrix names contain duplicates"
    return names


def _write_matrix_out() -> list[str]:
    names = _load_matrix_names()
    payload = {
        "source": str(MATRIX_SRC),
        "sha256": _sha256_file(MATRIX_SRC),
        "total_tools": len(names),
        "names": names,
    }
    A3_MATRIX_OUT.parent.mkdir(parents=True, exist_ok=True)
    A3_MATRIX_OUT.write_text(
        json.dumps(payload, ensure_ascii=False, indent=1) + "\n", encoding="utf-8")
    return names


def _extractor_env(run_root: Path, matrix_path: Path, out_path: Path,
                   daemon_exe, daemon_sha: str, *, guard_probe: bool = False,
                   probe_out: Path | None = None) -> dict:
    env = dict(os.environ)
    for k in ENV_KEYS_TO_POP:
        env.pop(k, None)
    home = run_root / "home"
    (home / ".callwarden" / "daemon").mkdir(parents=True, exist_ok=True)
    env.update({
        "USERPROFILE": str(home),
        "HOME": str(home),
        "CALLWARDEN_HOME": str(home),
        "CALLWARDEN_DB": str(home / ".callwarden" / "callwarden.db"),
        "CALLWARDEN_DAEMON_REGISTRY_DB": str(home / ".callwarden" / "daemon" / "registry.db"),
        "CW_TEST_MODE": "1",
        "PYTHONDONTWRITEBYTECODE": "1",
        "PYTHONIOENCODING": "utf-8",
        "CW_A2_DAEMON_EXE": str(daemon_exe),
        "CW_A2_DAEMON_SHA256": daemon_sha,
        "CW_A2_OUT": str(out_path),
        "CW_A2_RUN_ROOT": str(run_root),
        "CW_A2_MATRIX": str(matrix_path),
    })
    if guard_probe:
        env["CW_A2_GUARD_PROBE"] = "1"
        if probe_out is not None:
            env["CW_A2_PROBE_OUT"] = str(probe_out)
    return env


def _validate_a3_manifest(data: dict, *, trusted_sha: str, candidate_path,
                          candidate_sha: str, candidate_size: int, run_root,
                          matrix_names: list[str]) -> None:
    """独立校验 A3 清单：期望值取自独立常量/现场复算，不取自清单自述值。"""
    assert isinstance(data, dict), "manifest not an object"
    assert data.get("schema") == "mcp-tools/v1"
    assert data.get("card") == "TP-08M-A2"
    assert data.get("mode") == "a2"
    rev = data.get("source_revision", "")
    assert isinstance(rev, str) and re.fullmatch(r"[0-9a-f]{40}", rev), f"bad revision {rev!r}"
    assert str(data.get("transport", "")).startswith("stdio")

    # 候选路径/摘要：独立现场复算值 vs 清单观测值 vs A1 受信常量
    bv = data.get("binary_verification") or {}
    assert bv.get("allowed") is True, "binary_verification not allowed"
    assert _real(bv.get("resolved_path", "")) == _real(candidate_path), "resolved_path drift"
    assert bv.get("sha256_computed") == candidate_sha, "manifest computed digest != independent digest"
    assert bv.get("sha256_expected") == trusted_sha, "manifest expected digest != A1 trusted digest"
    assert candidate_sha == trusted_sha, "independent digest != A1 trusted digest"
    assert bv.get("size_bytes") == candidate_size, "size mismatch"

    # 隔离根：独立观测（必须落在本轮树外 run 根，不是共享/生产 HOME）
    iso = data.get("isolation") or {}
    assert _real(iso.get("run_root", "")) == _real(run_root), "isolation run_root drift"
    home = Path(str(iso.get("home", "")))
    assert _real(home) == _real(Path(run_root) / "home"), "isolation home drift"
    assert _is_under(home, run_root), "isolation home outside run root"
    assert _real(iso.get("daemon_bin_pinned", "")) == _real(candidate_path), "pinned bin drift"
    overridden = iso.get("overridden_env") or []
    for key in ("USERPROFILE", "HOME", "CALLWARDEN_HOME", "CALLWARDEN_DB",
                "CALLWARDEN_DAEMON_REGISTRY_DB", "CW_DAEMON_BIN"):
        assert key in overridden, f"isolation overridden_env missing {key}"

    # initialize + 翻页
    init = data.get("initialize") or {}
    assert init.get("serverName") == "callwarden"
    assert init.get("protocolVersion"), "protocolVersion missing"
    assert init.get("serverVersion"), "serverVersion missing"
    pages = data.get("pagination_pages")
    assert isinstance(pages, int) and pages >= 1, f"bad pagination_pages {pages!r}"

    # 258 名称集合 + 非空 object schema
    tools = data.get("tools")
    assert isinstance(tools, list) and tools, "tools empty"
    assert data.get("tool_count") == len(tools) == A3_EXPECTED_TOOLS
    assert data.get("duplicate_names") == [], "duplicate_names not empty"
    assert data.get("tools_without_input_schema") == [], "tools_without_input_schema not empty"
    names = [t.get("name") for t in tools]
    assert all(isinstance(n, str) and n.strip() for n in names), "empty tool name"
    assert len(names) == len(set(names)), "duplicate tool names"
    assert len(set(matrix_names)) == A3_EXPECTED_TOOLS
    assert sorted(names) == sorted(matrix_names), "tool names != matrix 258 set"
    mc = data.get("matrix_check") or {}
    assert mc.get("matrix_total") == A3_EXPECTED_TOOLS
    assert mc.get("actual_total") == A3_EXPECTED_TOOLS
    assert mc.get("missing_in_actual") == []
    assert mc.get("extra_in_actual") == []
    summary = data.get("schema_summary") or {}
    for t in tools:
        name = t["name"]
        schema = t.get("inputSchema")
        assert isinstance(schema, dict) and schema, f"{name}: empty/non-dict inputSchema"
        assert schema.get("type") == "object", f"{name}: schema type={schema.get('type')!r}"
        props = schema.get("properties", {})
        assert isinstance(props, dict), f"{name}: properties not dict"
        stat = summary.get(name) or {}
        assert stat.get("present") is True, f"{name}: schema_summary missing"
        assert stat.get("type") == "object", f"{name}: schema_summary type drift"
        assert stat.get("property_count") == len(props), f"{name}: schema_summary count drift"


def _guard_probe(run_root: Path, case: str, daemon_exe, daemon_sha: str,
                 expect_code: str) -> dict:
    probe_out = run_root / "reports" / f"probe_{case}.json"
    if probe_out.exists():
        probe_out.unlink()
    env = _extractor_env(
        run_root, A3_MATRIX_OUT, A3_OUT, daemon_exe, daemon_sha,
        guard_probe=True, probe_out=probe_out)
    proc = subprocess.run(
        [sys.executable, str(EXTRACTOR)], cwd=str(REPO_ROOT), env=env,
        capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=180)
    assert probe_out.is_file(), f"{case}: probe output missing; stderr={proc.stderr[:400]}"
    rec = json.loads(probe_out.read_text(encoding="utf-8"))
    assert proc.returncode == 2, f"{case}: rc={proc.returncode} rec={rec}"
    assert rec.get("allowed") is False, f"{case}: allowed not False: {rec}"
    assert rec.get("launched") is False, f"{case}: launched not False: {rec}"
    assert rec.get("error_code") == expect_code, f"{case}: code={rec.get('error_code')} want {expect_code}"
    return rec


@pytest.fixture(scope="module")
def tree() -> dict:
    assert MANIFEST.is_file(), f"manifest not generated: {MANIFEST}"
    return json.loads(MANIFEST.read_text(encoding="utf-8"))


@pytest.fixture(scope="module")
def a3_run() -> dict:
    """本轮 A3 隔离采集：显式参数 + 树外输出；缺件直接失败，绝不跳过。"""
    assert A3_DAEMON_COPY.is_file(), f"isolated daemon copy missing: {A3_DAEMON_COPY}"
    candidate = _real(A3_DAEMON_COPY)
    assert _is_under(candidate, REPO_ROOT), f"candidate outside isolated tree: {candidate}"
    for root in SHARED_ROOTS:
        assert not _is_under(candidate, root), f"candidate inside shared root {root}: {candidate}"
    assert "runtime" not in str(candidate).lower(), f"candidate looks like production runtime: {candidate}"
    candidate_sha = _sha256_file(candidate)
    candidate_size = candidate.stat().st_size
    assert candidate_sha == A1_DAEMON_SHA256, f"candidate digest changed: {candidate_sha}"
    assert candidate_size == A1_DAEMON_SIZE, f"candidate size changed: {candidate_size}"

    assert MANIFEST.is_file(), f"shared manifest missing: {MANIFEST}"
    before = _snapshot(MANIFEST)
    A3_RUN_ROOT.mkdir(parents=True, exist_ok=True)
    (A3_RUN_ROOT / "home" / ".callwarden" / "daemon").mkdir(parents=True, exist_ok=True)
    (A3_RUN_ROOT / "out").mkdir(parents=True, exist_ok=True)
    (A3_RUN_ROOT / "reports").mkdir(parents=True, exist_ok=True)
    matrix_names = _write_matrix_out()
    env = _extractor_env(A3_RUN_ROOT, A3_MATRIX_OUT, A3_OUT, candidate, A1_DAEMON_SHA256)
    for key in INHERITED_ENDPOINT_KEYS:
        assert key not in env, f"inherited shared env not cleared: {key}"
    for key in A2_EXPLICIT_ENV_KEYS:
        assert env.get(key), f"explicit isolation env missing: {key}"
    assert _real(env["CALLWARDEN_HOME"]) == _real(A3_RUN_ROOT / "home")
    assert _real(env["CALLWARDEN_DB"]) == _real(A3_RUN_ROOT / "home" / ".callwarden" / "callwarden.db")
    assert _real(env["CALLWARDEN_DAEMON_REGISTRY_DB"]) == _real(
        A3_RUN_ROOT / "home" / ".callwarden" / "daemon" / "registry.db")
    proc = subprocess.run(
        [sys.executable, str(EXTRACTOR)], cwd=str(REPO_ROOT), env=env,
        capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=900)
    assert proc.returncode == 0, (
        f"extractor rc={proc.returncode}\nSTDOUT:\n{proc.stdout[-2000:]}\n"
        f"STDERR:\n{proc.stderr[-2000:]}")
    assert A3_OUT.is_file(), f"out-of-tree output missing: {A3_OUT}"
    assert not _is_under(A3_OUT, REPO_ROOT), f"output must be out-of-tree: {A3_OUT}"
    out_sha = _sha256_file(A3_OUT)
    data = json.loads(A3_OUT.read_text(encoding="utf-8"))
    after = _snapshot(MANIFEST)
    return {
        "data": data,
        "out_path": A3_OUT,
        "out_sha256": out_sha,
        "run_root": A3_RUN_ROOT,
        "candidate": candidate,
        "candidate_sha": candidate_sha,
        "candidate_size": candidate_size,
        "matrix_names": matrix_names,
        "manifest_before": before,
        "manifest_after": after,
        "extractor_stdout": proc.stdout,
        "extractor_stderr": proc.stderr,
        "env": env,
    }


# ---------------- 历史 TP-08M / TP-06 契约（保留） ----------------

def test_schema_and_source_binding(tree):
    assert tree["schema"] == "mcp-tools/v1"
    assert tree["card"] == "TP-08M"
    assert len(tree["source_revision"]) == 40
    assert tree["transport"].startswith("stdio")


def test_real_subprocess_wire_extraction(tree):
    """必须来自真实子进程 wire，且 initialize 握手字段完整。"""
    init = tree["initialize"]
    assert init["serverName"] == "callwarden"
    assert init["protocolVersion"], "protocolVersion missing"
    assert init["serverVersion"], "serverVersion missing"
    assert tree["tool_count"] > 0


def test_wire_count_matches_source_decorators(a3_run):
    """A3：本轮隔离采集 wire 工具数必须与源码 @mcp.tool() 装饰器数一致（258）。"""
    src_total = 0
    for f in glob.glob(str(REPO_ROOT / "server" / "tools" / "tools_*.py")):
        src = Path(f).read_text(encoding="utf-8", errors="replace")
        src_total += len(re.findall(r"@mcp\.tool\(", src))
    assert src_total == A3_EXPECTED_TOOLS, f"source @mcp.tool()={src_total}"
    assert a3_run["data"]["tool_count"] == src_total


def test_no_duplicate_tool_names(tree):
    names = [t["name"] for t in tree["tools"]]
    assert len(names) == len(set(names)), f"duplicates: {tree['duplicate_names'][:10]}"
    assert tree["duplicate_names"] == []


def test_every_tool_has_object_input_schema(tree):
    for t in tree["tools"]:
        s = t["inputSchema"]
        assert isinstance(s, dict), f"{t['name']}: inputSchema not a dict"
        assert s.get("type") == "object", f"{t['name']}: schema type={s.get('type')}"
        assert isinstance(s.get("properties", {}), dict), f"{t['name']}: properties missing"


def test_pagination_exhausted(tree):
    """list_tools 必须按 nextCursor 翻页至穷尽（pages>=1 且不带未消费 cursor）。"""
    assert tree["pagination_pages"] >= 1
    assert tree["tool_count"] > 0


def test_known_tools_present(tree):
    """治理/查询/租约等关键入口必须在集合内（不能丢家族）。"""
    names = {t["name"] for t in tree["tools"]}
    for expected in ("task_list", "task_status", "get_stats", "search_symbols",
                     "lease_acquire", "assignment_create", "task_get_role_prompt"):
        assert expected in names, f"missing tool: {expected}"


def test_missing_input_schema_rejected(tree):
    """缺/空 inputSchema 的工具必须为空集合（有则 fail）。"""
    assert tree["tools_without_input_schema"] == [], (
        f"tools without schema: {tree['tools_without_input_schema'][:10]}")


def test_production_manifest_untouched():
    """提取不得改动生产 ~/.callwarden 的 manifest（文件集合与 mtime 不变由提取期守卫保证）。"""
    home = Path(os.environ.get("USERPROFILE") or os.environ.get("HOME") or "")
    prod = home / ".callwarden"
    assert prod.is_dir(), f"isolated/production .callwarden missing: {prod}"
    manifests = list(prod.glob("http-daemon.*.manifest.json"))
    for m in manifests:
        data = json.loads(m.read_text(encoding="utf-8"))
        # 生产 manifest 必须仍指向生产 runtime（未被测试候选覆盖）
        assert "runtime" in str(data.get("daemon_executable", "")).lower() or \
               "runtime" in str(data.get("daemon_executable", "")), (
            f"production manifest exe overwritten: {data.get('daemon_executable')}")


def test_manifest_is_lf_and_utf8(tree):
    raw = MANIFEST.read_bytes()
    assert b"\r\n" not in raw, "manifest must be LF"
    assert raw.endswith(b"\n")
    json.loads(raw.decode("utf-8"))


def test_no_placeholder_entries(tree):
    text = json.dumps(tree, ensure_ascii=False)
    for bad in ("TODO", "FIXME", "placeholder"):
        assert bad not in text, f"placeholder marker {bad!r} in manifest"


def test_tp06_historical_contract_replayable():
    """保留 TP-06 历史契约：原冻结摘要与旧路径默认值原样可回放（不设 CW_A2_*）。"""
    saved = dict(os.environ)
    try:
        for key in list(os.environ):
            if key.startswith("CW_A2_") or key in ("CW_TP06_DAEMON_EXE", "CW_TP08M_RUN_ROOT"):
                os.environ.pop(key, None)
        spec = importlib.util.spec_from_file_location("_a3_tp06_extractor", EXTRACTOR)
        mod = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(mod)
        assert mod.TP06_DAEMON_SHA256 == TP06_DAEMON_SHA256
        assert mod._a2_mode() is False
        assert mod._expected_sha() == TP06_DAEMON_SHA256
        assert Path(mod._candidate_path()) == Path(TP06_DAEMON_EXE_DEFAULT)
        assert str(mod.OUT).replace("\\", "/").endswith(
            "docs/testing/manifests/mcp/mcp_tools.json")
    finally:
        os.environ.clear()
        os.environ.update(saved)


# ---------------- A3 正向：独立验证 A2 隔离采集契约 ----------------

def test_startup_isolation_pins_daemon_binary(a3_run):
    """A3 主测：独立观测真实候选路径、摘要与隔离根，与 A1 受信摘要一致。"""
    data = a3_run["data"]
    iso = data["isolation"]
    bv = data["binary_verification"]
    pinned = _real(iso["daemon_bin_pinned"])
    assert pinned == _real(a3_run["candidate"]) == _real(A3_DAEMON_COPY)
    assert _is_under(pinned, REPO_ROOT)
    for root in SHARED_ROOTS:
        assert not _is_under(pinned, root), f"pinned bin inside shared root {root}"
    assert "runtime" not in str(pinned).lower(), f"pinned bin not isolated: {pinned}"
    # 现场独立复算：磁盘字节摘要 == A1 受信摘要，且清单观测值必须等于独立值
    independent_sha = _sha256_file(pinned)
    assert independent_sha == A1_DAEMON_SHA256
    assert bv["sha256_computed"] == independent_sha
    assert bv["sha256_expected"] == A1_DAEMON_SHA256
    assert _real(bv["resolved_path"]) == pinned
    assert bv["allowed"] is True
    # 隔离根独立观测：run_root/home 均在树外独占根，且真实运行已落盘
    assert _real(iso["run_root"]) == _real(A3_RUN_ROOT)
    assert _is_under(iso["home"], A3_RUN_ROOT)
    assert not _is_under(A3_RUN_ROOT, REPO_ROOT), "run root must be out-of-tree"
    assert (A3_RUN_ROOT / "home" / ".callwarden").is_dir()
    assert (A3_RUN_ROOT / "reports").is_dir()
    # 显式隔离参数全部就绪，继承的共享端点/凭据/发现路径已清零
    env = a3_run["env"]
    for key in A2_EXPLICIT_ENV_KEYS:
        assert env.get(key), f"missing explicit isolation env {key}"
    for key in INHERITED_ENDPOINT_KEYS:
        assert key not in env, f"inherited shared env not cleared: {key}"
    for key in ("USERPROFILE", "HOME", "CALLWARDEN_HOME", "CALLWARDEN_DB",
                "CALLWARDEN_DAEMON_REGISTRY_DB"):
        assert _is_under(env[key], A3_RUN_ROOT), f"{key} not isolated: {env[key]}"


def test_a3_manifest_passes_independent_validation(a3_run):
    _validate_a3_manifest(
        a3_run["data"], trusted_sha=A1_DAEMON_SHA256,
        candidate_path=a3_run["candidate"], candidate_sha=a3_run["candidate_sha"],
        candidate_size=a3_run["candidate_size"], run_root=a3_run["run_root"],
        matrix_names=a3_run["matrix_names"])


def test_a3_initialize_and_pagination(a3_run):
    data = a3_run["data"]
    assert data["mode"] == "a2" and data["card"] == "TP-08M-A2"
    assert str(data["transport"]).startswith("stdio")
    init = data["initialize"]
    assert init["serverName"] == "callwarden"
    assert init["protocolVersion"], "protocolVersion missing"
    assert init["serverVersion"], "serverVersion missing"
    assert isinstance(data["pagination_pages"], int) and data["pagination_pages"] >= 1
    assert data["tool_count"] == A3_EXPECTED_TOOLS


def test_a3_tool_names_match_matrix_258(a3_run):
    data = a3_run["data"]
    matrix_names = a3_run["matrix_names"]
    assert len(matrix_names) == A3_EXPECTED_TOOLS
    actual = sorted(t["name"] for t in data["tools"])
    assert len(actual) == A3_EXPECTED_TOOLS
    assert actual == matrix_names
    assert data["duplicate_names"] == []
    mc = data["matrix_check"]
    assert mc["missing_in_actual"] == [] and mc["extra_in_actual"] == []
    assert mc["matrix_total"] == mc["actual_total"] == A3_EXPECTED_TOOLS


def test_a3_every_tool_has_non_empty_schema(a3_run):
    tools = a3_run["data"]["tools"]
    summary = a3_run["data"]["schema_summary"]
    assert len(tools) == A3_EXPECTED_TOOLS
    for t in tools:
        name = t["name"]
        assert isinstance(name, str) and name.strip()
        schema = t.get("inputSchema")
        assert isinstance(schema, dict) and schema, f"{name}: empty inputSchema"
        assert schema.get("type") == "object", f"{name}: type={schema.get('type')!r}"
        props = schema.get("properties", {})
        assert isinstance(props, dict), f"{name}: properties not dict"
        assert summary[name]["present"] is True
        assert summary[name]["property_count"] == len(props)
    assert a3_run["data"]["tools_without_input_schema"] == []


def test_a3_shared_manifest_untouched(a3_run):
    """独立前后快照证明共享正式清单未被触动。"""
    before = a3_run["manifest_before"]
    after = a3_run["manifest_after"]
    assert before == after, f"shared manifest changed during extraction: {before} -> {after}"
    now = _snapshot(MANIFEST)
    assert now == before, "shared manifest changed after extraction"
    assert not (MANIFEST.parent / "mcp_tools.json.tmp").exists(), "leftover temp output"


# ---------------- A3 负向：启动前守卫 ----------------

def test_a3_prestart_guard_rejects_changed_digest(a3_run):
    """改摘要（实际字节篡改或错误受信摘要）必须在启动前失败且零子进程。"""
    # 1) 候选字节被篡改（位于隔离树内，路径合法但摘要不符）
    tampered = REPO_ROOT / "rust_ext" / "target" / "release" / "_a3_probe_tampered.exe"
    try:
        tampered.write_bytes(b"tampered-daemon-bytes")
        rec = _guard_probe(A3_RUN_ROOT, "tampered_digest", tampered,
                           A1_DAEMON_SHA256, "E_ARTIFACT_HASH_MISMATCH")
        assert rec["launched"] is False
    finally:
        if tampered.exists():
            tampered.unlink()
    # 2) 候选正确但受信摘要错误（改期望必红）
    rec = _guard_probe(A3_RUN_ROOT, "wrong_expected_sha", a3_run["candidate"],
                       "b" * 64, "E_ARTIFACT_HASH_MISMATCH")
    assert rec["launched"] is False


def test_a3_prestart_guard_rejects_out_of_boundary_paths(a3_run):
    """越界/共享/缺失路径必须在启动前失败且零子进程。"""
    # 缺件
    _guard_probe(A3_RUN_ROOT, "missing_artifact",
                 A3_RUN_ROOT / "reports" / "nonexistent-daemon.exe",
                 A1_DAEMON_SHA256, "E_ARTIFACT_MISSING")
    # canonical 共享仓路径
    _guard_probe(A3_RUN_ROOT, "shared_canonical",
                 r"C:/git_work/callwarden/cw.py",
                 A1_DAEMON_SHA256, "E_SHARED_PATH_REJECTED")
    # cw-build 共享构建区（A1 产物原始路径；A2 守卫禁止，故候选树不得落在 cw-build）
    _guard_probe(A3_RUN_ROOT, "shared_cw_build",
                 r"C:/Users/wanpi/cw-build/a1-0d8f93c7-20261226-r1/target/release/cw-daemon.exe",
                 A1_DAEMON_SHA256, "E_SHARED_PATH_REJECTED")
    # 树外路径（不在隔离候选树内）
    outside = A3_RUN_ROOT / "out" / "_a3_probe_outside.exe"
    try:
        outside.write_bytes(b"outside-daemon-bytes")
        _guard_probe(A3_RUN_ROOT, "outside_isolated_root", outside,
                     A1_DAEMON_SHA256, "E_ARTIFACT_PATH_OUT_OF_ISOLATED_ROOT")
    finally:
        if outside.exists():
            outside.unlink()


# ---------------- A3 负向：伪造清单与集合异常检出 ----------------

def test_a3_forged_manifest_self_attestation_detected(a3_run):
    """伪造清单期望=实测（自述值自证）必须检出。"""
    base = a3_run["data"]

    def clone() -> dict:
        return json.loads(json.dumps(base))

    common = dict(
        trusted_sha=A1_DAEMON_SHA256, candidate_path=a3_run["candidate"],
        candidate_sha=a3_run["candidate_sha"], candidate_size=a3_run["candidate_size"],
        run_root=a3_run["run_root"], matrix_names=a3_run["matrix_names"])

    # 1) expected == computed == 伪造值（自述同值）
    forged = clone()
    forged["binary_verification"]["sha256_expected"] = "a" * 64
    forged["binary_verification"]["sha256_computed"] = "a" * 64
    with pytest.raises(AssertionError):
        _validate_a3_manifest(forged, **common)

    # 2) expected == computed == A1 值，但 resolved_path 指向共享仓
    forged2 = clone()
    forged2["binary_verification"]["resolved_path"] = r"C:/git_work/callwarden/cw.py"
    with pytest.raises(AssertionError):
        _validate_a3_manifest(forged2, **common)

    # 3) 清单自述 A1 摘要，但独立现场复算的候选摘要已变（改哈希必红）
    changed = dict(common)
    changed["candidate_sha"] = "c" * 64
    with pytest.raises(AssertionError):
        _validate_a3_manifest(clone(), **changed)

    # 4) 隔离根被伪造为生产 HOME
    forged4 = clone()
    forged4["isolation"]["home"] = r"C:/Users/wanpi/.callwarden"
    with pytest.raises(AssertionError):
        _validate_a3_manifest(forged4, **common)


def test_a3_duplicate_empty_schema_and_missing_tools_detected(a3_run):
    base = a3_run["data"]

    def clone() -> dict:
        return json.loads(json.dumps(base))

    common = dict(
        trusted_sha=A1_DAEMON_SHA256, candidate_path=a3_run["candidate"],
        candidate_sha=a3_run["candidate_sha"], candidate_size=a3_run["candidate_size"],
        run_root=a3_run["run_root"], matrix_names=a3_run["matrix_names"])

    # 重名
    dup = clone()
    dup["tools"].append(json.loads(json.dumps(dup["tools"][0])))
    dup["tool_count"] = len(dup["tools"])
    with pytest.raises(AssertionError):
        _validate_a3_manifest(dup, **common)

    # 空 schema
    empty = clone()
    empty["tools"][0]["inputSchema"] = {}
    with pytest.raises(AssertionError):
        _validate_a3_manifest(empty, **common)

    # 非 object schema
    badtype = clone()
    badtype["tools"][0]["inputSchema"] = {"type": "string"}
    with pytest.raises(AssertionError):
        _validate_a3_manifest(badtype, **common)

    # 漏工具 / 集合不等（总数即使被同步改小也必须拒收）
    missing = clone()
    missing["tools"].pop()
    missing["tool_count"] = len(missing["tools"])
    with pytest.raises(AssertionError):
        _validate_a3_manifest(missing, **common)

    # 同数异名（替换一个名称）
    renamed = clone()
    renamed["tools"][0]["name"] = "forged_tool_name"
    with pytest.raises(AssertionError):
        _validate_a3_manifest(renamed, **common)


def _runtime_code(mod, session) -> str:
    import anyio
    try:
        anyio.run(mod._collect_tools, session)
    except mod.ExtractError as exc:
        return exc.code
    raise AssertionError("expected ExtractError but collection succeeded")


def _mk_tool(name: str, schema=None) -> SimpleNamespace:
    return SimpleNamespace(
        name=name, title=None, description="d",
        inputSchema={"type": "object"} if schema is None else schema,
        outputSchema=None, annotations=None)


class _FakeResult:
    def __init__(self, tools, next_cursor):
        self.tools = tools
        self.nextCursor = next_cursor


class _FakeSession:
    def __init__(self, pages, raise_on_page=None):
        self._pages = list(pages)
        self._i = 0
        self._raise_on_page = raise_on_page

    async def initialize(self):
        return SimpleNamespace(
            protocolVersion="2024-11-05",
            serverInfo=SimpleNamespace(name="cw-mcp", version="test"),
            instructions="")

    async def list_tools(self, cursor=None):
        self._i += 1
        if self._raise_on_page and self._i == self._raise_on_page:
            raise ConnectionError("injected disconnect")
        page = self._pages[min(self._i - 1, len(self._pages) - 1)]
        return _FakeResult(*page)


def test_a3_extractor_runtime_detects_collection_faults(a3_run):
    """重名、空 schema、cursor 循环、超限、中断（断连）必须被提取器检出。"""
    spec = importlib.util.spec_from_file_location("_a3_runtime_extractor", EXTRACTOR)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    cases = [
        ("empty_tool_set", _FakeSession([([], None)]), "E_EMPTY_TOOL_SET"),
        ("duplicate_names",
         _FakeSession([([_mk_tool("x"), _mk_tool("x")], None)]), "E_DUPLICATE_NAMES"),
        ("empty_input_schema",
         _FakeSession([([_mk_tool("x", schema={})], None)]), "E_EMPTY_INPUT_SCHEMA"),
        ("cursor_loop",
         _FakeSession([([_mk_tool("a")], "c1"), ([_mk_tool("b")], "c1")]),
         "E_CURSOR_LOOP"),
        ("pagination_limit",
         _FakeSession([([_mk_tool(f"t{i}")], f"c{i}") for i in range(60)]),
         "E_PAGINATION_LIMIT"),
        ("disconnect",
         _FakeSession([([_mk_tool("a")], "c1")], raise_on_page=2),
         "E_TRANSPORT_DISCONNECT"),
    ]
    for name, session, expect_code in cases:
        assert _runtime_code(mod, session) == expect_code, f"{name} not detected"


def test_a3_failure_preserves_previous_output(a3_run):
    """失败路径必须保留旧输出字节不变（缺件/错误摘要/无效矩阵）。"""
    A3_SENTINEL_OUT.parent.mkdir(parents=True, exist_ok=True)
    A3_SENTINEL_OUT.write_bytes(b'{"sentinel": "a3 old output"}\n')
    before = _sha256_file(A3_SENTINEL_OUT)

    bad_matrix = A3_RUN_ROOT / "reports" / "matrix_bad_257.json"
    bad_names = a3_run["matrix_names"][:257]
    bad_matrix.write_text(json.dumps({
        "source": str(MATRIX_SRC), "sha256": "0" * 64,
        "total_tools": 257, "names": bad_names}), encoding="utf-8")

    cases = [
        ("missing_artifact",
         A3_RUN_ROOT / "reports" / "nonexistent-daemon.exe",
         A1_DAEMON_SHA256, A3_MATRIX_OUT, "E_ARTIFACT_MISSING"),
        ("wrong_expected_sha",
         a3_run["candidate"], "b" * 64, A3_MATRIX_OUT, "E_ARTIFACT_HASH_MISMATCH"),
        ("invalid_matrix",
         a3_run["candidate"], A1_DAEMON_SHA256, bad_matrix, "E_MATRIX_INVALID"),
    ]
    for name, daemon_exe, daemon_sha, matrix_path, expect_code in cases:
        env = _extractor_env(
            A3_RUN_ROOT, matrix_path, A3_SENTINEL_OUT, daemon_exe, daemon_sha)
        proc = subprocess.run(
            [sys.executable, str(EXTRACTOR)], cwd=str(REPO_ROOT), env=env,
            capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=180)
        assert proc.returncode == 1, f"{name}: rc={proc.returncode} err={proc.stderr[:400]}"
        assert expect_code in proc.stderr, f"{name}: stderr={proc.stderr[:400]}"
        assert _sha256_file(A3_SENTINEL_OUT) == before, f"{name}: old output overwritten"
        fail_rec = json.loads(
            (A3_RUN_ROOT / "reports" / "extract_failure.json").read_text(encoding="utf-8"))
        assert fail_rec.get("code") == expect_code
        assert fail_rec.get("out_unchanged") is True

    # 正例输出在本轮负向测试后仍保持原字节
    assert _sha256_file(A3_OUT) == a3_run["out_sha256"]
