"""诊断：seed_workspace 流程中 build_graph 后隔离 codegraph 库的真实落点。"""
import os
import shutil
import sys
import tempfile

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
_RELEASE_BIN = os.path.join(_REPO_ROOT, "rust_ext", "target", "release", "cw-daemon.exe")
_DEBUG_BIN = os.path.join(_REPO_ROOT, "rust_ext", "target", "debug", "cw-daemon.exe")

bin_path = _RELEASE_BIN if os.path.isfile(_RELEASE_BIN) else _DEBUG_BIN
print("bin:", bin_path, os.path.isfile(bin_path))

data_root = tempfile.mkdtemp(prefix="cw_diag_conv_")
manifest_path = _isolated_manifest_path(data_root)
backup = _backup_http_manifest(manifest_path)
proc = _spawn_isolated_daemon(bin_path, data_root)
try:
    manifest = _wait_manifest(proc, data_root, timeout=20)
    print("manifest:", None if manifest is None else manifest.get("endpoint"))
    inject_isolated_mtls_env(data_root)
    from callwarden.server.daemon_client import HttpDaemonRpcClient
    client = HttpDaemonRpcClient(
        endpoint=manifest["endpoint"],
        manifest_path=manifest_path,
        verify_health=False,
        validate_manifest=False,
        timeout=180,
    )
    import uuid
    root = tempfile.mkdtemp(prefix="cw_diag_ws_")
    reg = client.call("workspace.register", {
        "name": f"diag-{uuid.uuid4().hex[:8]}",
        "client_view_root": root,
        "description": "diag",
    })
    print("register:", {k: reg.get(k) for k in ("workspace_id", "workspace_instance_id")})
    build = client.call("workspace.build_graph", {"workspace_instance_id": reg.get("workspace_instance_id")})
    print("build_graph result keys:", sorted(build.keys()) if isinstance(build, dict) else build)
    print("build_graph result:", build)

    print("--- files under data_root ---")
    for dirpath, dirnames, filenames in os.walk(data_root):
        for f in filenames:
            p = os.path.join(dirpath, f)
            print(f"  {os.path.relpath(p, data_root)}  ({os.path.getsize(p)} bytes)")
finally:
    _terminate(proc)
    _restore_or_clean_http_manifest(manifest_path, proc.pid, backup)
    restore_w3_env()
    shutil.rmtree(data_root, ignore_errors=True)
