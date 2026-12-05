"""诊断2：build_graph 异步完成态 dry_run 回包结构 + stats 链路。"""
import os
import shutil
import sys
import tempfile
import time
import uuid

sys.path.insert(0, r"C:\git_work\callwarden")
sys.path.insert(0, r"C:\git_work\callwarden\tests")
sys.path.insert(0, r"C:\git_work\callwarden\tests\convergence")

from test_http_daemon_release_acceptance import (
    _backup_http_manifest,
    _isolated_manifest_path,
    _restore_or_clean_http_manifest,
    _spawn_isolated_daemon,
    _terminate,
    _wait_manifest,
)
from _w3_harness import inject_isolated_mtls_env, restore_w3_env

_REPO_ROOT = r"C:\git_work\callwarden"
_SEED_SAMPLE_DIR = os.path.join(_REPO_ROOT, "tests", "convergence", "seed_sample")
_RELEASE_BIN = os.path.join(_REPO_ROOT, "rust_ext", "target", "release", "cw-daemon.exe")
_DEBUG_BIN = os.path.join(_REPO_ROOT, "rust_ext", "target", "debug", "cw-daemon.exe")

bin_path = _RELEASE_BIN if os.path.isfile(_RELEASE_BIN) else _DEBUG_BIN
data_root = tempfile.mkdtemp(prefix="cw_diag2_")
manifest_path = _isolated_manifest_path(data_root)
backup = _backup_http_manifest(manifest_path)
proc = _spawn_isolated_daemon(bin_path, data_root)
try:
    manifest = _wait_manifest(proc, data_root, timeout=20)
    inject_isolated_mtls_env(data_root)
    from callwarden.server.daemon_client import HttpDaemonRpcClient
    client = HttpDaemonRpcClient(
        endpoint=manifest["endpoint"],
        manifest_path=manifest_path,
        verify_health=False,
        validate_manifest=False,
        timeout=180,
    )
    root = tempfile.mkdtemp(prefix="cw_diag2_ws_")
    for fname in os.listdir(_SEED_SAMPLE_DIR):
        src = os.path.join(_SEED_SAMPLE_DIR, fname)
        if os.path.isfile(src):
            shutil.copy2(src, os.path.join(root, fname))
    reg = client.call("workspace.register", {
        "name": f"diag2-{uuid.uuid4().hex[:8]}",
        "client_view_root": root,
        "description": "diag2",
    })
    ws_inst = reg.get("workspace_instance_id")
    build = client.call("workspace.build_graph", {"workspace_instance_id": ws_inst})
    print("initial:", build)
    deadline = time.time() + 60
    final = None
    while time.time() < deadline:
        poll = client.call("workspace.build_graph", {"workspace_instance_id": ws_inst, "dry_run": True})
        print("poll:", poll)
        if isinstance(poll, dict) and not poll.get("inProgress"):
            final = poll
            break
        time.sleep(2)
    print("final:", final)
    if final:
        db_result = client.call("mcp.common.get_db_path_for_daemon", {})
        print("db_path result:", db_result)
        pub = client.call("snapshot.publish", {
            "workspace_instance_id": ws_inst,
            "build_context_hash": "",
            "db_path": db_result.get("db_path"),
        })
        print("publish:", pub)
        stats = client.call("query.stats", {"workspace_instance_id": ws_inst})
        print("stats:", stats)
        found = client.call("query.search", {"workspace_instance_id": ws_inst, "query": "compute", "limit": 20})
        print("search type:", type(found).__name__, "head:", str(found)[:400])
finally:
    _terminate(proc)
    _restore_or_clean_http_manifest(manifest_path, proc.pid, backup)
    restore_w3_env()
    shutil.rmtree(data_root, ignore_errors=True)
