"""Reviewer independent verification driver: bounded watchdog around cargo test (--lib).

Reviewer-side only. Never writes into the candidate tree (CARGO_TARGET_DIR/TEMP/TMP
all point into this reviewer workspace). Does not touch executor originals.
"""
import os
import subprocess
import sys
import time

crate = r"C:/Users/wanpi/.codex/worktrees/blobstore-concurrency-159889d8/callwarden/rust_ext"
outdir = r"C:/Users/wanpi/.codex/reviewer_verify_blobstore_159889d8"
os.makedirs(outdir, exist_ok=True)

env = dict(os.environ)
env["CARGO_INCREMENTAL"] = "0"
# Independent target dir OUTSIDE the candidate tree: reviewer-owned build artifacts
env["CARGO_TARGET_DIR"] = os.path.join(outdir, "target")
env.pop("CW_TEST_MODE", None)
env.pop("PYTEST_CURRENT_TEST", None)
tmpdir = os.path.join(outdir, "tmp")
os.makedirs(tmpdir, exist_ok=True)
env["TEMP"] = tmpdir
env["TMP"] = tmpdir
env["PYTHONUTF8"] = "1"

test_filter = sys.argv[1] if len(sys.argv) > 1 else "daemon::graph_store::blob_store"
extra_test_args = sys.argv[2:] if len(sys.argv) > 2 else ["--test-threads=1"]
tag = sys.argv[3] if len(sys.argv) > 3 else "run"
out_path = os.path.join(outdir, f"rv_{tag}.log")

cmd = ["cargo", "test", "--locked", "--lib", "-j", "4", test_filter, "--", "--nocapture"] + extra_test_args
print("CMD:", " ".join(cmd), flush=True)
print("CWD:", crate, flush=True)
print("CARGO_TARGET_DIR:", env["CARGO_TARGET_DIR"], flush=True)
t0 = time.time()
proc = subprocess.Popen(
    cmd,
    cwd=crate,
    stdout=subprocess.PIPE,
    stderr=subprocess.STDOUT,
    text=True,
    encoding="utf-8",
    errors="replace",
    env=env,
    bufsize=1,
)
lines = []
rc = None
try:
    assert proc.stdout is not None
    for line in proc.stdout:
        lines.append(line)
        sys.stdout.write(line)
        sys.stdout.flush()
    rc = proc.wait(timeout=60)
except subprocess.TimeoutExpired:
    proc.kill()
    rc = "WATCHDOG_KILL"
elapsed = time.time() - t0
with open(out_path, "w", encoding="utf-8") as f:
    f.writelines(lines)
    f.write(f"\n[driver] rc={rc} elapsed={elapsed:.1f}s\n")
print(f"\n[driver] rc={rc} elapsed={elapsed:.1f}s log={out_path}", flush=True)
sys.exit(0 if rc == 0 else 1)
