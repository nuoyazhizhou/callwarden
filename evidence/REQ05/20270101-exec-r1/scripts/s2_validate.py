# -*- coding: utf-8 -*-
"""S2 verification harness for REQ-05 / AC-05 (local structural + script dry-run).

Honest scope: local YAML parsing, structure assertions, CI guard needle check,
exact inline verify-script positive/negative cases, simulated asset packaging and
sha256 verification, and local placement + real `cw daemon ping` (against the
already-running local daemon, not a remotely triggered GitHub Actions run).
"""
from __future__ import annotations

import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import textwrap
from pathlib import Path

import yaml

ROOT = Path(__file__).resolve().parents[4]
RUN = ROOT / "evidence" / "REQ05" / "20270101-exec-r1"
LOG = RUN / "logs" / "s2-validation-console.log"
OUT = RUN / "logs" / "s2-validation.json"
SIM = RUN / "logs" / "sim-release"
VERIFY_SCRIPT = RUN / "scripts" / "extracted_verify_daemon_assets.py"
CW_EXE = r"C:\Users\wanpi\AppData\Roaming\Python\Python314\Scripts\cw.exe"
PY314 = r"C:\Python314\python.exe"
REQUIRED = ("cw-daemon-windows-amd64.exe", "cw-daemon-linux-amd64", "cw-daemon-linux-arm64")
PINNED_OWNERS = {
    "actions/checkout", "actions/setup-python", "dtolnay/rust-toolchain",
    "actions/upload-artifact", "actions/download-artifact", "softprops/action-gh-release",
    "actions/setup-node",
}

_lines: list[str] = []


def emit(s: str = "") -> None:
    _lines.append(s)
    print(s, flush=True)


def cmd(argv: list[str], cwd: Path | None = None, env: dict | None = None) -> dict:
    e = dict(os.environ)
    if env:
        e.update(env)
    p = subprocess.run(argv, cwd=str(cwd or ROOT), env=e, capture_output=True,
                       text=True, encoding="utf-8", errors="replace")
    return {"argv": argv, "cwd": str(cwd or ROOT), "returncode": p.returncode,
            "stdout": (p.stdout or "").strip(), "stderr": (p.stderr or "").strip()}


def sha256(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def make_assets(base: Path, payloads: dict[str, bytes]) -> None:
    base.mkdir(parents=True, exist_ok=True)
    for name in REQUIRED:
        data = payloads[name]
        p = base / name
        p.write_bytes(data)
        (base / (name + ".sha256")).write_text(f"{hashlib.sha256(data).hexdigest()}  {name}\n", encoding="utf-8")


def run_verify(ws: Path) -> dict:
    return cmd([PY314, str(VERIFY_SCRIPT)], cwd=ws)


def main() -> int:
    rel = ROOT / ".github" / "workflows" / "release.yml"
    text = rel.read_text(encoding="utf-8")
    yml = yaml.safe_load(text)
    jobs = yml["jobs"]
    emit("=== 1. YAML parse + structure assertions ===")
    assert set(jobs) >= {"build-wheels", "build-daemon-assets", "publish-pypi", "build-npm", "github-release"}
    matrix = jobs["build-daemon-assets"]["strategy"]["matrix"]["include"]
    got_platforms = [m["platform"] for m in matrix]
    assert got_platforms == ["windows-amd64", "linux-amd64", "linux-arm64"], got_platforms
    got_assets = [m["asset"] for m in matrix]
    assert tuple(got_assets) == REQUIRED, got_assets
    gh = jobs["github-release"]
    assert "build-daemon-assets" in gh["needs"]
    assert gh["permissions"]["contents"] == "write"
    steps = {s.get("name", ""): s for s in gh["steps"]}
    assert "Download daemon assets" in steps
    assert "Verify daemon assets and write SHA-256SUMS" in steps
    files = steps["Create Release"]["with"]["files"].splitlines()
    for name in REQUIRED:
        assert f"release-assets/{name}" in files, name
        assert f"release-assets/{name}.sha256" in files, name
    assert "release-assets/SHA-256SUMS" in files
    body = steps["Create Release"]["with"]["body"]
    for name in REQUIRED:
        assert name in body, name
    assert "81852a62" in body and "docs/daemon-release-assets.md" in body

    uses = sorted({s["uses"] for j in jobs.values() for s in j["steps"] if isinstance(s, dict) and "uses" in s})
    bad_uses = [u for u in uses if "@" not in u or not re.fullmatch(r"[0-9a-f]{40}", u.split("@", 1)[1])]
    assert not bad_uses, bad_uses
    assert all(u.split("@", 1)[0] in PINNED_OWNERS for u in uses), uses
    emit(f"jobs={sorted(jobs)}")
    emit(f"daemon_matrix={got_platforms}")
    emit(f"pinned_actions={len(uses)} (all 40-hex SHA, 0 mutable tags)")
    emit(f"release_assets={len([f for f in files if 'release-assets/' in f])} entries")

    emit("\n=== 2. CI no-macos-artifacts-guard needle check ===")
    needle = "macos" + "-latest|macos-1[0-9]"
    hits = []
    for p in sorted((ROOT / ".github" / "workflows").rglob("*")):
        if p.is_file():
            for i, ln in enumerate(p.read_text(encoding="utf-8", errors="replace").splitlines(), 1):
                if re.search(needle, ln):
                    hits.append(f"{p.relative_to(ROOT)}:{i}:{ln.strip()}")
    assert not hits, hits
    neg_probe = text + "\n          - os: macos-latest\n"
    assert re.search(needle, neg_probe), "negative guard probe failed to detect injected needle"
    emit(f"guard_hits_in_workflows=0; negative_probe_detected=1 (needle={needle})")

    emit("\n=== 3. Extract exact inline verify script from release.yml ===")
    verify_block = steps["Verify daemon assets and write SHA-256SUMS"]["run"]
    lines = verify_block.splitlines()
    i0 = next(i for i, ln in enumerate(lines) if ln.strip() == "python - <<'PY'")
    i1 = next(i for i in range(i0 + 1, len(lines)) if lines[i].strip() == "PY")
    code = textwrap.dedent("\n".join(lines[i0 + 1:i1])) + "\n"
    VERIFY_SCRIPT.parent.mkdir(parents=True, exist_ok=True)
    VERIFY_SCRIPT.write_text(code, encoding="utf-8")
    compile(code, str(VERIFY_SCRIPT), "exec")
    emit(f"extracted={VERIFY_SCRIPT.relative_to(ROOT)} sha256={sha256(VERIFY_SCRIPT)}")

    emit("\n=== 4. Positive local asset packaging + sha256 dry-run ===")
    if SIM.exists():
        shutil.rmtree(SIM)
    pos = SIM / "positive"
    payloads = {
        "cw-daemon-windows-amd64.exe": b"SIM_WIN_AMD64_" + b"W" * 4096,
        "cw-daemon-linux-amd64": b"SIM_LINUX_X86_64_" + b"L" * 4096,
        "cw-daemon-linux-arm64": b"SIM_LINUX_ARM64_" + b"A" * 4096,
    }
    make_assets(pos / "release-assets", payloads)
    r_pos = run_verify(pos)
    emit(f"cmd={PY314} {VERIFY_SCRIPT.name} (cwd={pos.relative_to(ROOT)}) rc={r_pos['returncode']}")
    emit(r_pos["stdout"])
    assert r_pos["returncode"] == 0, r_pos
    sums = (pos / "release-assets" / "SHA-256SUMS").read_text(encoding="utf-8").strip().splitlines()
    assert len(sums) == 3
    expected_sums = [f"{hashlib.sha256(payloads[n]).hexdigest()}  {n}" for n in REQUIRED]
    assert sums == expected_sums, (sums, expected_sums)
    emit("SHA-256SUMS exact recompute match: 3/3")

    emit("\n=== 5. Negative cases (fail-closed) ===")
    negs = []
    # (a) missing platform asset
    n1 = SIM / "negative_missing_asset"
    make_assets(n1 / "release-assets", payloads)
    (n1 / "release-assets" / REQUIRED[2]).unlink()
    (n1 / "release-assets" / (REQUIRED[2] + ".sha256")).unlink()
    r1 = run_verify(n1)
    negs.append({"case": "missing_linux_arm64_asset", "rc": r1["returncode"],
                 "stderr": r1["stderr"], "passed": r1["returncode"] != 0 and "missing or empty asset" in r1["stderr"]})
    # (b) checksum mismatch / tampered asset
    n2 = SIM / "negative_checksum_mismatch"
    make_assets(n2 / "release-assets", payloads)
    (n2 / "release-assets" / REQUIRED[0]).write_bytes(b"TAMPERED_BINARY")
    r2 = run_verify(n2)
    negs.append({"case": "checksum_mismatch_windows_amd64", "rc": r2["returncode"],
                 "stderr": r2["stderr"], "passed": r2["returncode"] != 0 and "checksum mismatch" in r2["stderr"]})
    # (c) empty asset
    n3 = SIM / "negative_empty_asset"
    make_assets(n3 / "release-assets", payloads)
    (n3 / "release-assets" / REQUIRED[1]).write_bytes(b"")
    r3 = run_verify(n3)
    negs.append({"case": "empty_linux_amd64_asset", "rc": r3["returncode"],
                 "stderr": r3["stderr"], "passed": r3["returncode"] != 0 and "missing or empty asset" in r3["stderr"]})
    for n in negs:
        emit(f"  [{ 'PASS' if n['passed'] else 'FAIL' }] {n['case']} rc={n['rc']} :: {n['stderr'].splitlines()[-1] if n['stderr'] else ''}")
    assert all(n["passed"] for n in negs), negs

    emit("\n=== 6. Simulated release -> verify -> place -> cw daemon ping ===")
    # Place a 64 KiB sample of the real installed runtime daemon binary as the simulated
    # Windows asset (avoids committing a 56 MB binary into evidence).
    runtime_bin = Path(os.environ.get("USERPROFILE", "")) / ".callwarden" / "runtime" / "current" / "cw-daemon.exe"
    assert runtime_bin.is_file(), runtime_bin
    sample = runtime_bin.read_bytes()[:65536]
    place_payloads = dict(payloads)
    place_payloads[REQUIRED[0]] = sample
    place = SIM / "placement"
    make_assets(place / "release-assets", place_payloads)
    r_place_verify = run_verify(place)
    emit(f"verify cmd rc={r_place_verify['returncode']}: {r_place_verify['stdout'].splitlines()[-1]}")
    assert r_place_verify["returncode"] == 0
    placed = place / "placed" / "cw-daemon.exe"
    placed.parent.mkdir(parents=True, exist_ok=True)
    shutil.copy2(place / "release-assets" / REQUIRED[0], placed)
    emit(f"placed_asset={placed} sha256={sha256(placed)}")
    assert sha256(placed) == hashlib.sha256(sample).hexdigest()

    # Discovery resolution via real _find_daemon_binary() under CW_DAEMON_BIN.
    sys.path.insert(0, str(ROOT))
    from server.daemon_autostart import _find_daemon_binary  # noqa: E402
    env_bin = {"CW_DAEMON_BIN": str(placed)}
    old = os.environ.get("CW_DAEMON_BIN")
    os.environ["CW_DAEMON_BIN"] = str(placed)
    try:
        found = _find_daemon_binary()
    finally:
        if old is None:
            os.environ.pop("CW_DAEMON_BIN", None)
        else:
            os.environ["CW_DAEMON_BIN"] = old
    emit(f"_find_daemon_binary(CW_DAEMON_BIN={placed.name}) -> {found}")
    assert found and Path(found).resolve() == placed.resolve()

    # Real `cw daemon ping`: HTTP client against the already-running local daemon.
    ping = cmd([CW_EXE, "daemon", "ping"], cwd=ROOT, env={"CW_DAEMON_BIN": str(placed)})
    emit(f"cmd={CW_EXE} daemon ping (CW_DAEMON_BIN={placed.name}) rc={ping['returncode']}")
    emit(ping["stdout"])
    assert ping["returncode"] == 0
    ping_json = json.loads(ping["stdout"])
    assert ping_json.get("status") == "ok"

    # Also verify discovery + ping when CW_DAEMON_BIN points to the real installed runtime binary.
    env_real = {"CW_DAEMON_BIN": str(runtime_bin)}
    ping_real = cmd([CW_EXE, "daemon", "ping"], cwd=ROOT, env=env_real)
    emit(f"cmd={CW_EXE} daemon ping (CW_DAEMON_BIN=<installed runtime cw-daemon.exe>) rc={ping_real['returncode']}")
    emit(ping_real["stdout"])
    assert ping_real["returncode"] == 0 and json.loads(ping_real["stdout"]).get("status") == "ok"

    emit("\n=== 7. Expected string hit counts in modified release.yml ===")
    counts = {k: text.count(k) for k in (
        "cw-daemon-windows-amd64.exe", "cw-daemon-linux-amd64", "cw-daemon-linux-arm64",
        "SHA-256SUMS", "build-daemon-assets", "softprops/action-gh-release", "sha256sum",
    )}
    emit(json.dumps(counts, ensure_ascii=False))
    assert counts["build-daemon-assets"] >= 2 and counts["SHA-256SUMS"] >= 3

    summary = {
        "scope": "local YAML structure + exact inline script positive/negative dry-run + "
                 "simulated placement + real cw daemon ping against already-running local daemon; "
                 "remote GitHub Actions CI NOT triggered",
        "release_yml": {"path": ".github/workflows/release.yml", "sha256": sha256(rel),
                        "lines": len(text.splitlines()), "yaml_parsed": True,
                        "daemon_matrix": got_platforms, "pinned_actions": len(uses),
                        "guard_hits": 0, "string_counts": counts},
        "docs": {"path": "docs/daemon-release-assets.md",
                 "sha256": sha256(ROOT / "docs" / "daemon-release-assets.md")},
        "extracted_verify_sha256": sha256(VERIFY_SCRIPT),
        "positive": {"rc": r_pos["returncode"], "stdout": r_pos["stdout"],
                     "sha256sums_lines": sums, "recompute_match": True},
        "negatives": negs,
        "placement": {"simulated_windows_asset_sha256": sha256(placed),
                      "real_runtime_reference_sha256": sha256(runtime_bin),
                      "find_daemon_binary_resolved": str(found),
                      "ping_rc": ping["returncode"], "ping": ping_json,
                      "ping_real_runtime_rc": ping_real["returncode"],
                      "ping_real_runtime": json.loads(ping_real["stdout"]),
                      "limitation": "simulated Windows asset is a 64 KiB sample of the installed "
                                    "runtime daemon binary, not a freshly compiled CI artifact; "
                                    "cw daemon ping uses the live local HTTPS daemon, so it does "
                                    "not execute the placed file; remote GitHub Actions not run."},
    }
    OUT.write_text(json.dumps(summary, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    LOG.write_text("\n".join(_lines) + "\n", encoding="utf-8")
    emit(f"\nWROTE {OUT.relative_to(ROOT)} sha256={sha256(OUT)}")
    emit(f"WROTE {LOG.relative_to(ROOT)} sha256={sha256(LOG)}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
