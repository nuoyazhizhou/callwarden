# -*- coding: utf-8 -*-
"""REQ-05 remediation r1 verification harness (T-1798817233287-3df94e58).

Verifies Finding 1 fix on .github/workflows/release.yml:
1) generation side uses `sha256sum -t` (text mode, two spaces, no `*` marker);
2) inline Python verifier normalizes sidecar filename (`lstrip("*")` + backslash path)
   while keeping tamper / missing-sidecar / empty-asset fail-closed;
3) real Git Bash (C:\\Program Files\\Git\\bin\\bash.exe) sidecar generation positive case
   plus Linux double-space sidecars -> exact extracted inline script rc=0 and
   SHA-256SUMS 3 lines exact; raw `*` sidecar control (old script rc=1, new rc=0);
   all negative cases rc=1;
4) YAML parse + structure assertions, CRLF preserved, ci.yml guard needle 0 hits
   with negative probe.

Honest scope: local structural + real Git Bash script simulation. Remote GitHub
Actions CI is NOT triggered.
"""
from __future__ import annotations

import hashlib
import json
import os
import re
import subprocess
import sys
import textwrap
from pathlib import Path

import yaml

ROOT = Path(__file__).resolve().parents[4]
RUN = ROOT / "evidence" / "REQ05" / "20270102-exec-fix-r1"
LOGS = RUN / "logs"
SIM = LOGS / "sim-release"
SCRIPTS = RUN / "scripts"
VERIFY_NEW = SCRIPTS / "extracted_verify_daemon_assets.py"
VERIFY_OLD = SCRIPTS / "extracted_verify_daemon_assets.before.py"
BASELINE_COMMIT = "25d417fec1f77a184a716c1ab8d7e4c099a8ab9b"
BASH_EXE = r"C:\Program Files\Git\bin\bash.exe"
PY_EXE = sys.executable
REQUIRED = ("cw-daemon-windows-amd64.exe", "cw-daemon-linux-amd64", "cw-daemon-linux-arm64")
PINNED_OWNERS = {
    "actions/checkout", "actions/setup-python", "dtolnay/rust-toolchain",
    "actions/upload-artifact", "actions/download-artifact", "softprops/action-gh-release",
    "actions/setup-node",
}

_LINES: list[str] = []


def emit(s: str = "") -> None:
    _LINES.append(str(s))
    print(s, flush=True)


def sha256_bytes(b: bytes) -> str:
    return hashlib.sha256(b).hexdigest()


def sha256(path: Path) -> str:
    return sha256_bytes(Path(path).read_bytes())


def run_cmd(argv: list[str], cwd: Path | None = None) -> dict:
    p = subprocess.run(argv, cwd=str(cwd or ROOT), capture_output=True, text=True,
                       encoding="utf-8", errors="replace", timeout=120)
    return {"argv": argv, "cwd": str(cwd or ROOT), "returncode": p.returncode,
            "stdout": p.stdout or "", "stderr": p.stderr or ""}


def extract_verify_from_yaml_text(yaml_text: str) -> str:
    yml = yaml.safe_load(yaml_text)
    gh = yml["jobs"]["github-release"]
    steps = {s.get("name", ""): s for s in gh["steps"]}
    verify_block = steps["Verify daemon assets and write SHA-256SUMS"]["run"]
    lines = verify_block.splitlines()
    i0 = next(i for i, ln in enumerate(lines) if ln.strip() == "python - <<'PY'")
    i1 = next(i for i in range(i0 + 1, len(lines)) if lines[i].strip() == "PY")
    return textwrap.dedent("\n".join(lines[i0 + 1:i1])) + "\n"


def build_fixture(name: str, payloads: dict[str, bytes]) -> Path:
    ws = SIM / name
    if ws.exists():
        import shutil
        shutil.rmtree(ws)
    base = ws / "release-assets"
    base.mkdir(parents=True, exist_ok=True)
    for n in REQUIRED:
        (base / n).write_bytes(payloads[n])
    return ws


def write_linux_sidecars(ws: Path, names=REQUIRED) -> None:
    for n in names:
        if n == "cw-daemon-windows-amd64.exe":
            continue
        data = (ws / "release-assets" / n).read_bytes()
        # Linux GNU sha256sum output: "<hash>  <name>\n" (two spaces, LF)
        (ws / "release-assets" / (n + ".sha256")).write_bytes(
            f"{sha256_bytes(data)}  {n}\n".encode("utf-8"))


def run_new(ws: Path) -> dict:
    return run_cmd([PY_EXE, str(VERIFY_NEW)], cwd=ws)


def check_sums(ws: Path, payloads: dict[str, bytes]) -> tuple[list[str], str]:
    sums_file = ws / "release-assets" / "SHA-256SUMS"
    assert sums_file.is_file(), f"missing SHA-256SUMS in {ws}"
    raw = sums_file.read_bytes()
    raw_repr = repr(raw)
    # Workflow job runs on ubuntu-latest where write_text emits LF; on Windows local
    # dry-run Python text-mode write_text translates \n -> \r\n. Assert exact 3 content
    # lines first, then normalize fixture SHA-256SUMS to CI Linux LF bytes for GNU sha256sum -c.
    lines = raw.decode("utf-8").splitlines()
    expected = [f"{sha256_bytes(payloads[n])}  {n}" for n in REQUIRED]
    assert lines == expected, (lines, expected)
    sums_file.write_bytes(("\n".join(lines) + "\n").encode("utf-8"))
    chk = run_cmd([BASH_EXE, "-c", "cd release-assets && sha256sum -c SHA-256SUMS"], cwd=ws)
    assert chk["returncode"] == 0, chk
    return lines, raw_repr


def main() -> int:
    if not Path(BASH_EXE).is_file():
        raise RuntimeError(f"Git Bash not found: {BASH_EXE}")
    rel_path = ROOT / ".github" / "workflows" / "release.yml"
    rel_bytes = rel_path.read_bytes()
    text = rel_bytes.decode("utf-8")
    text_before = subprocess.run(
        ["git", "show", f"{BASELINE_COMMIT}:.github/workflows/release.yml"],
        cwd=str(ROOT), capture_output=True, check=True,
    ).stdout.decode("utf-8")

    results: dict = {
        "scope": "local YAML structure + real Git Bash sidecar generation + exact extracted "
                 "inline script positive/negative dry-run; remote GitHub Actions CI NOT triggered",
        "git_bash_path": BASH_EXE,
        "baseline_commit": BASELINE_COMMIT,
    }

    # 0. Record line endings + before/after sha256
    bare_lf = text.count("\n") - text.count("\r\n")
    blob_bytes = subprocess.run(
        ["git", "show", f"{BASELINE_COMMIT}:.github/workflows/release.yml"],
        cwd=str(ROOT), capture_output=True, check=True,
    ).stdout
    before_blob_sha = sha256_bytes(blob_bytes)
    results["release_yml"] = {
        "path": ".github/workflows/release.yml",
        "before_git_blob_sha256": before_blob_sha,
        "after_sha256": sha256(rel_path),
        "bare_lf_count": bare_lf,
        "crlf_count": text.count("\r\n"),
        "doc_after_sha256": sha256(ROOT / "docs" / "daemon-release-assets.md"),
    }
    assert bare_lf == 0, f"release.yml must stay pure CRLF, bare_lf={bare_lf}"

    # 1. YAML parse + structure assertions
    emit("=== 1. YAML parse + structure assertions ===")
    yml = yaml.safe_load(text)
    jobs = yml["jobs"]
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
    files = steps["Create Release"]["with"]["files"].splitlines()
    for name in REQUIRED:
        assert f"release-assets/{name}" in files, name
        assert f"release-assets/{name}.sha256" in files, name
    assert "release-assets/SHA-256SUMS" in files
    uses = sorted({s["uses"] for j in jobs.values() for s in j["steps"] if isinstance(s, dict) and "uses" in s})
    bad_uses = [u for u in uses if "@" not in u or not re.fullmatch(r"[0-9a-f]{40}", u.split("@", 1)[1])]
    assert not bad_uses, bad_uses
    assert all(u.split("@", 1)[0] in PINNED_OWNERS for u in uses), uses
    gen_step = next(s for s in jobs["build-daemon-assets"]["steps"] if s.get("name") == "Generate per-asset SHA-256")
    gen_run = gen_step["run"]
    assert 'sha256sum -t "${{ matrix.asset }}" > "${{ matrix.asset }}.sha256"' in gen_run, gen_run
    assert 'sha256sum "${{ matrix.asset }}"' not in gen_run, "unqualified sha256sum must be gone from generation step"
    emit(f"jobs={sorted(jobs)}; daemon_matrix={got_platforms}; pinned_actions={len(uses)} (all 40-hex SHA)")
    emit(f"generation_run={gen_run.strip()!r}")

    # 2. CI guard needle check (ci.yml:535 needle)
    emit("\n=== 2. CI no-macos-artifacts-guard needle check ===")
    needle = "macos" + "-latest|macos-1[0-9]"
    import shlex
    grep_sh = f"grep -rEn {shlex.quote(needle)} .github/workflows/ || true"
    grep_real = run_cmd([BASH_EXE, "-c", grep_sh], cwd=ROOT)
    real_hits = [ln for ln in grep_real["stdout"].splitlines() if ln.strip()]
    assert not real_hits, real_hits
    py_hits = []
    for p in sorted((ROOT / ".github" / "workflows").rglob("*")):
        if p.is_file():
            for i, ln in enumerate(p.read_text(encoding="utf-8", errors="replace").splitlines(), 1):
                if re.search(needle, ln):
                    py_hits.append(f"{p.relative_to(ROOT)}:{i}")
    assert not py_hits, py_hits
    # Negative probe: real grep in temp dir with injected macos-latest
    probe_dir = LOGS / "guard-negative-probe"
    if probe_dir.exists():
        import shutil
        shutil.rmtree(probe_dir)
    (probe_dir / ".github" / "workflows").mkdir(parents=True)
    (probe_dir / ".github" / "workflows" / "probe.yml").write_text(
        "jobs:\n  probe:\n    runs-on: macos-latest\n", encoding="utf-8")
    grep_probe = run_cmd([BASH_EXE, "-c", grep_sh], cwd=probe_dir)
    assert "macos-latest" in grep_probe["stdout"], grep_probe
    emit(f"guard_hits_in_workflows=0 (grep + python re); negative_probe_hits={grep_probe['stdout'].strip()!r}")
    results["guard"] = {"needle": needle, "hits_real_workflows": 0, "negative_probe_stdout": grep_probe["stdout"].strip()}

    # 3. Extract exact inline verify scripts (fixed + baseline before)
    emit("\n=== 3. Extract exact inline verify scripts from fixed and baseline release.yml ===")
    code_new = extract_verify_from_yaml_text(text)
    code_old = extract_verify_from_yaml_text(text_before)
    VERIFY_NEW.write_text(code_new, encoding="utf-8", newline="\n")
    VERIFY_OLD.write_text(code_old, encoding="utf-8", newline="\n")
    compile(code_new, str(VERIFY_NEW), "exec")
    compile(code_old, str(VERIFY_OLD), "exec")
    emit(f"new_script sha256={sha256(VERIFY_NEW)}")
    emit(f"old_script sha256={sha256(VERIFY_OLD)}")

    payloads = {
        "cw-daemon-windows-amd64.exe": b"SIM_WIN_AMD64_FIX1_" + b"W" * 4096,
        "cw-daemon-linux-amd64": b"SIM_LINUX_X86_64_FIX1_" + b"L" * 4096,
        "cw-daemon-linux-arm64": b"SIM_LINUX_ARM64_FIX1_" + b"A" * 4096,
    }
    sidecar_evidence: dict = {}

    # 4a. Real Git Bash default sidecar (reproduce raw `*` binary marker)
    emit("\n=== 4. Real Git Bash sidecar generation & byte inspection ===")
    ws_raw = build_fixture("raw_gitbash_sidecars", payloads)
    write_linux_sidecars(ws_raw)
    win_name = REQUIRED[0]
    raw_gen_cmd = f'cd release-assets && sha256sum "{win_name}" > "{win_name}.sha256"'
    r_raw_gen = run_cmd([BASH_EXE, "-c", raw_gen_cmd], cwd=ws_raw)
    assert r_raw_gen["returncode"] == 0, r_raw_gen
    raw_sidecar_bytes = (ws_raw / "release-assets" / (win_name + ".sha256")).read_bytes()
    has_star_raw = b" *" in raw_sidecar_bytes
    emit(f"raw Git Bash default sidecar bytes={raw_sidecar_bytes!r} has_star={has_star_raw}")
    assert has_star_raw, f"Expected '*' binary marker on Windows Git Bash, got {raw_sidecar_bytes!r}"

    # 4b. Real Git Bash FIXED generation command from fixed YAML (`sha256sum -t ...`)
    ws_pos = build_fixture("positive_gitbash_t_plus_linux", payloads)
    write_linux_sidecars(ws_pos)
    fixed_gen_cmd = gen_run.replace("${{ matrix.asset }}", win_name)
    r_fixed_gen = run_cmd([BASH_EXE, "-c", fixed_gen_cmd], cwd=ws_pos)
    assert r_fixed_gen["returncode"] == 0, r_fixed_gen
    fixed_sidecar_bytes = (ws_pos / "release-assets" / (win_name + ".sha256")).read_bytes()
    emit(f"fixed Git Bash -t sidecar bytes={fixed_sidecar_bytes!r}")
    assert b"  " + win_name.encode("utf-8") in fixed_sidecar_bytes and b" *" not in fixed_sidecar_bytes

    # Also run `sha256sum -c` on the Windows -t sidecar itself in Git Bash
    r_sc_check = run_cmd([BASH_EXE, "-c", f'cd release-assets && sha256sum -c "{win_name}.sha256"'], cwd=ws_pos)
    assert r_sc_check["returncode"] == 0, r_sc_check

    # Also save sidecar files & raw byte representations into evidence/sidecars/
    sc_dir = RUN / "sidecars"
    sc_dir.mkdir(parents=True, exist_ok=True)
    (sc_dir / "windows_gitbash_default_raw.sha256").write_bytes(raw_sidecar_bytes)
    (sc_dir / "windows_gitbash_dash_t_fixed.sha256").write_bytes(fixed_sidecar_bytes)
    for n in REQUIRED[1:]:
        (sc_dir / (n + ".sha256")).write_bytes((ws_pos / "release-assets" / (n + ".sha256")).read_bytes())
    sidecar_evidence = {
        "raw_gitbash_default": {"bytes_repr": repr(raw_sidecar_bytes),
                                "hex": raw_sidecar_bytes.hex(), "has_star": has_star_raw},
        "fixed_gitbash_dash_t": {"bytes_repr": repr(fixed_sidecar_bytes),
                                 "hex": fixed_sidecar_bytes.hex(), "has_star": b"*" in fixed_sidecar_bytes},
        "linux_double_space_examples": {
            n: repr((ws_pos / "release-assets" / (n + ".sha256")).read_bytes()) for n in REQUIRED[1:]
        },
        "raw_gen_cmd": raw_gen_cmd,
        "fixed_gen_cmd_from_yaml": fixed_gen_cmd,
        "sha256sum_c_on_fixed_sidecar": r_sc_check,
    }
    (RUN / "sidecars" / "raw-bytes.json").write_text(
        json.dumps(sidecar_evidence, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")

    # 5. Controls (before vs after script on Git Bash sidecars)
    emit("\n=== 5. Before/after controls on real Git Bash sidecars ===")
    # 5.1 old script on raw Git Bash '*' sidecar -> MUST rc=1 (reproduces Reviewer Finding 1)
    old_on_raw = run_cmd([PY_EXE, str(VERIFY_OLD)], cwd=ws_raw)
    emit(f"old_script + raw Git Bash '*' sidecar: rc={old_on_raw['returncode']} stderr={old_on_raw['stderr'].strip()!r}")
    assert old_on_raw["returncode"] == 1 and "checksum mismatch" in old_on_raw["stderr"], old_on_raw

    # 5.2 new script on raw Git Bash '*' sidecar (normalization defense) -> rc=0
    ws_new_on_star = build_fixture("positive_new_script_on_raw_star", payloads)
    write_linux_sidecars(ws_new_on_star)
    (ws_new_on_star / "release-assets" / (win_name + ".sha256")).write_bytes(raw_sidecar_bytes)
    new_on_raw = run_new(ws_new_on_star)
    assert new_on_raw["returncode"] == 0, new_on_raw
    sums_star, sums_star_raw = check_sums(ws_new_on_star, payloads)
    emit(f"new_script + raw Git Bash '*' sidecar: rc=0 (lstrip normalization works)")

    # 5.3 old script on fixed `-t` sidecar -> rc=0 (shows -t alone also resolves, combined is defense-in-depth)
    ws_old_on_t = build_fixture("control_old_script_on_dash_t", payloads)
    write_linux_sidecars(ws_old_on_t)
    (ws_old_on_t / "release-assets" / (win_name + ".sha256")).write_bytes(fixed_sidecar_bytes)
    old_on_t = run_cmd([PY_EXE, str(VERIFY_OLD)], cwd=ws_old_on_t)
    assert old_on_t["returncode"] == 0, old_on_t

    # 5.4 PRIMARY POSITIVE: fixed YAML `-t` Git Bash Windows sidecar + Linux double-space sidecars + NEW script
    pos_run = run_new(ws_pos)
    emit(f"PRIMARY POSITIVE (fixed YAML -t Git Bash sidecar + Linux sidecars): rc={pos_run['returncode']}")
    emit(pos_run["stdout"].strip())
    assert pos_run["returncode"] == 0, pos_run
    pos_sums, pos_sums_raw = check_sums(ws_pos, payloads)
    emit(f"SHA-256SUMS exact 3-line recompute + GNU sha256sum -c PASS: {pos_sums}")

    results["controls_and_positive"] = {
        "old_script_on_raw_gitbash_star": old_on_raw,
        "old_script_on_raw_expected_rc": 1,
        "new_script_on_raw_gitbash_star": {**new_on_raw, "sha256sums": sums_star},
        "old_script_on_fixed_dash_t": {k: old_on_t[k] for k in ("returncode", "stdout", "stderr")},
        "primary_positive_fixed_t_gitbash_plus_linux": {
            "run": pos_run, "sha256sums_lines": pos_sums, "recompute_match": True,
            "gnu_sha256sum_c_passed": True,
            "local_windows_raw_write_text_bytes_repr": pos_sums_raw,
            "line_ending_note": "github-release job runs on ubuntu-latest (LF). Local Windows Python write_text produced CRLF; content 3 lines asserted exact and LF-normalized for GNU sha256sum -c check.",
        },
    }

    # 6. Negative cases on NEW script (all must rc=1)
    emit("\n=== 6. Negative cases on new script (all must rc=1) ===")
    negatives: list[dict] = []

    def run_neg(case: str, ws: Path, expect_substr: str) -> None:
        r = run_new(ws)
        ok = r["returncode"] == 1 and expect_substr in r["stderr"]
        # For malformed empty sidecar we also require no Python traceback
        if "Traceback" in r["stderr"]:
            ok = False
        rec = {"case": case, "returncode": r["returncode"], "expected_substr": expect_substr,
               "stdout": r["stdout"], "stderr": r["stderr"], "passed": ok}
        negatives.append(rec)
        emit(f"  [{'PASS' if ok else 'FAIL'}] {case} rc={r['returncode']} stderr_last={(r['stderr'].strip().splitlines() or [''])[-1]}")

    for idx, missing in enumerate(REQUIRED):
        ws_n = build_fixture(f"negative_missing_asset_{idx}", payloads)
        write_linux_sidecars(ws_n)
        (ws_n / "release-assets" / (win_name + ".sha256")).write_bytes(fixed_sidecar_bytes)
        (ws_n / "release-assets" / missing).unlink()
        (ws_n / "release-assets" / (missing + ".sha256")).unlink()
        run_neg(f"missing_asset:{missing}", ws_n, "missing or empty asset")

    ws_ms = build_fixture("negative_missing_sidecar", payloads)
    write_linux_sidecars(ws_ms)
    (ws_ms / "release-assets" / (win_name + ".sha256")).write_bytes(fixed_sidecar_bytes)
    (ws_ms / "release-assets" / (REQUIRED[1] + ".sha256")).unlink()
    run_neg("missing_sidecar_file", ws_ms, "missing sidecar")

    ws_empty_a = build_fixture("negative_empty_asset", payloads)
    write_linux_sidecars(ws_empty_a)
    (ws_empty_a / "release-assets" / (win_name + ".sha256")).write_bytes(fixed_sidecar_bytes)
    (ws_empty_a / "release-assets" / REQUIRED[1]).write_bytes(b"")
    run_neg("empty_asset_zero_bytes", ws_empty_a, "missing or empty asset")

    ws_th = build_fixture("negative_tampered_sidecar_hash", payloads)
    write_linux_sidecars(ws_th)
    good_hash = sha256_bytes(payloads[win_name])
    bad_hash = ("0" if good_hash[0] != "0" else "1") + good_hash[1:]
    # Tampered hash WITH binary '*' marker too -> proves normalization does not weaken hash check
    (ws_th / "release-assets" / (win_name + ".sha256")).write_bytes(f"{bad_hash} *{win_name}\n".encode("utf-8"))
    run_neg("tampered_sidecar_hash_with_star_marker", ws_th, "checksum mismatch")

    ws_ta = build_fixture("negative_tampered_asset_bytes", payloads)
    write_linux_sidecars(ws_ta)
    (ws_ta / "release-assets" / (win_name + ".sha256")).write_bytes(fixed_sidecar_bytes)
    (ws_ta / "release-assets" / win_name).write_bytes(payloads[win_name] + b"TAMPER")
    run_neg("tampered_asset_bytes", ws_ta, "checksum mismatch")

    ws_fn = build_fixture("negative_wrong_filename_in_sidecar", payloads)
    write_linux_sidecars(ws_fn)
    (ws_fn / "release-assets" / (win_name + ".sha256")).write_text(f"{good_hash}  other-asset.exe\n", encoding="utf-8")
    run_neg("wrong_filename_in_sidecar", ws_fn, "checksum mismatch")

    ws_es = build_fixture("negative_empty_sidecar", payloads)
    write_linux_sidecars(ws_es)
    (ws_es / "release-assets" / (win_name + ".sha256")).write_bytes(b"\n")
    run_neg("empty_sidecar_file", ws_es, "checksum mismatch")

    assert all(n["passed"] for n in negatives), [n for n in negatives if not n["passed"]]
    results["negatives"] = negatives

    # 7. Expected string counts in fixed release.yml
    counts = {
        'sha256sum -t "${{ matrix.asset }}"': text.count('sha256sum -t "${{ matrix.asset }}"'),
        'sha256sum "${{ matrix.asset }}"': text.count('sha256sum "${{ matrix.asset }}"'),
        'lstrip("*")': text.count('lstrip("*")'),
        'cw-daemon-windows-amd64.exe': text.count("cw-daemon-windows-amd64.exe"),
        "build-daemon-assets": text.count("build-daemon-assets"),
        "SHA-256SUMS": text.count("SHA-256SUMS"),
    }
    assert counts['sha256sum -t "${{ matrix.asset }}"'] == 1
    assert counts['sha256sum "${{ matrix.asset }}"'] == 0
    assert counts['lstrip("*")'] >= 1
    results["string_counts"] = counts
    results["extracted_scripts"] = {
        "fixed_path": VERIFY_NEW.relative_to(ROOT).as_posix(),
        "fixed_sha256": sha256(VERIFY_NEW),
        "before_path": VERIFY_OLD.relative_to(ROOT).as_posix(),
        "before_sha256": sha256(VERIFY_OLD),
    }
    results["all_passed"] = True

    # Clean __pycache__ under RUN
    import shutil
    for pc in RUN.rglob("__pycache__"):
        shutil.rmtree(pc, ignore_errors=True)

    (LOGS / "fix-validation.json").write_text(
        json.dumps(results, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    (LOGS / "fix-validation.txt").write_text("\n".join(_LINES) + "\n", encoding="utf-8")
    emit("ALL FIX VALIDATION CHECKS PASSED")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
