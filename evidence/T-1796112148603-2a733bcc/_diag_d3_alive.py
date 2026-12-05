"""实证 test_live_daemon_blocks_second_spawn_real_probe 判活链路（只读诊断）。"""
import json
import os
import sys
import tempfile

sys.path.insert(0, r"C:\git_work\callwarden\tests")
sys.path.insert(0, r"C:\git_work\callwarden")

os.chdir(r"C:\git_work\callwarden\tests")

from _w3_harness import setup_w3_client, wait_manifest  # noqa: E402
from server import host_process_registry as hpr  # noqa: E402
from server import daemon_autostart as da  # noqa: E402
from callwarden import config as cfg  # noqa: E402

data_root = tempfile.mkdtemp(prefix="diag_d3_")
root_path = data_root + "/repo"
client, inst, endpoint, proc = setup_w3_client(data_root, root_path, ws_id=1)
print("proc:", proc.pid if proc else None, "endpoint:", endpoint)
if proc is None:
    raise SystemExit("no daemon binary")

m, fp = wait_manifest(data_root, proc, timeout=20.0)
print("manifest file:", fp)
print("manifest:", json.dumps(m, ensure_ascii=False)[:600])

pid = int(m.get("pid"))
st = m.get("process_start_time")
actual = hpr._process_start_time(pid)
print("manifest start_time:", st, type(st))
print("actual process_start_time:", actual)
print("is_process_alive(raw str):", end=" ")
try:
    print(hpr.is_process_alive(pid, st))
except TypeError as e:
    print("TypeError:", e)
print("is_process_alive(int):", hpr.is_process_alive(pid, int(st)))

orig = cfg.get_http_manifest_path
cfg.get_http_manifest_path = lambda aid="": fp
diag = da.authority_daemon_diagnostic()
cfg.get_http_manifest_path = orig
print("diag.alive:", diag["alive"], "diag.pid:", diag["pid"],
      "start_time:", diag["process_start_time"])
print("manifest_read_error:", diag["manifest_read_error"])
print("comparison:", json.dumps(diag.get("manifest_comparison", {}), ensure_ascii=False)[:600])
proc.kill()
