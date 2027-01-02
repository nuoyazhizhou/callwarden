# -*- coding: utf-8 -*-
"""REQ-05 Adjudicator R1 remediation verification: SHA-256SUMS LF hardening.

Scope:
- release.yml single-line edit: write_text(..., encoding="utf-8", newline="\n")
- release.yml itself stays pure CRLF (CR count == LF count, bare LF == 0)
- yaml.safe_load + structure unchanged (except Verify run block) + 40-hex SHA pins
- no-macos-artifacts-guard needle `macos-latest|macos-1[0-9]` 0 hits + negative probe
- REAL Git Bash (C:\\Program Files\\Git\\bin\\bash.exe) executes workflow `sha256sum -t`
  sidecar generation run block; inline Python extracted verbatim from YAML and run on
  Windows native Python (and full Verify workflow run block verbatim in Git Bash)
  WITHOUT any LF normalization of generated SHA-256SUMS:
    1) after script: rc=0, CR=0 / LF=3, `sha256sum -c` (plain and --status) rc=0
    2) before script (commit 7a3223da): script rc=0 but SHA-256SUMS CR=3 and
       Git Bash `sha256sum -c` (plain and --status) rc=1 (CRLF root cause reproduced)
    3) raw Git Bash '*' sidecar positive on new script: rc=0 and sha256sum -c rc=0
    4) 11 negative cases (missing/empty asset, tampered sidecar hash, tampered asset
       bytes, empty sidecar, missing sidecar, wrong filename): rc=1, no Traceback

Local structure + real Git Bash simulation only; remote GitHub Actions NOT triggered.
"""
from __future__ import annotations

import copy
import hashlib
import json
import re
import shlex
import shutil
import subprocess
import sys
import tempfile
import textwrap
from pathlib import Path

import yaml

ROOT = Path(__file__).resolve().parents[4]
RUN = ROOT / "evidence" / "REQ05" / "20270102-exec-crlf-r1"
LOGS = RUN / "logs"
ARTIFACTS = RUN / "artifacts"
SCRIPTS = RUN / "scripts"
VERIFY_AFTER = SCRIPTS / "extracted_verify_after.py"
VERIFY_BEFORE = SCRIPTS / "extracted_verify_before.py"
BASELINE_COMMIT = "7a3223dab7d1cd5945b8784a7b173b93374bb1fe"
BASH_EXE = r"C:\Program Files\Git\bin\bash.exe"
PY_EXE = sys.executable
REQUIRED = ("cw-daemon-windows-amd64.exe", "cw-daemon-linux-amd64", "cw-daemon-linux-arm64")
PINNED_OWNERS = {
    "actions/checkout", "actions/setup-python", "dtolnay/rust-toolchain",
    "actions/upload-artifact", "actions/download-artifact", "softprops/action-gh-release",
    "actions/setup-node",
}
OLD_WRITE = '(base / "SHA-256SUMS").write_text("\\n".join(sums) + "\\n", encoding="utf-8")'
NEW_WRITE = '(base / "SHA-256SUMS").write_text("\\n".join(sums) + "\\n", encoding="utf-8", newline="\\n")'

_LINES: list[str] = []


def emit(s: str = "") -> None:
    _LINES.append(str(s))
    print(s, flush=True)


def sha256_bytes(b: bytes) -> str:
    return hashlib.sha256(b).hexdigest()


def sha256(path: Path) -> str:
    return sha256_bytes(Path(path).read_bytes())


def run_cmd(argv: list[str], cwd: Path) -> dict:
    p = subprocess.run(argv, cwd=str(cwd), capture_output=True, text=True,
                       encoding="utf-8", errors="replace", timeout=120)
    return {"argv": argv, "cwd": str(cwd), "returncode": p.returncode,
            "stdout": p.stdout or "", "stderr": p.stderr or ""}


def extract_verify_block(yaml_text: str) -> tuple[str, str]:
    yml = yaml.safe_load(yaml_text)
    gh = yml["jobs"]["github-release"]
    steps = {s.get("name", ""): s for s in gh["steps"]}
    run_block = steps["Verify daemon assets and write SHA-256SUMS"]["run"]
    lines = run_block.splitlines()
    i0 = next(i for i, ln in enumerate(lines) if ln.strip() == "python - <<'PY'")
    i1 = next(i for i in range(i0 + 1, len(lines)) if lines[i].strip() == "PY")
    code = textwrap.dedent("\n".join(lines[i0 + 1:i1])) + "\n"
    return code, run_block


def main() -> int:
    if not Path(BASH_EXE).is_file():
        raise RuntimeError(f"Git Bash not found: {BASH_EXE}")
    LOGS.mkdir(parents=True, exist_ok=True)
    ARTIFACTS.mkdir(parents=True, exist_ok=True)
    scratch = Path(tempfile.mkdtemp(prefix="req05-crlf-sim-"))
    emit(f"scratch_dir={scratch}")

    rel_path = ROOT / ".github" / "workflows" / "release.yml"
    rel_bytes = rel_path.read_bytes()
    text_after = rel_bytes.decode("utf-8")
    text_before = subprocess.run(
        ["git", "show", f"{BASELINE_COMMIT}:.github/workflows/release.yml"],
        cwd=str(ROOT), capture_output=True, check=True,
    ).stdout.decode("utf-8")

    results: dict = {
        "scope": "local YAML structure + real Git Bash sha256sum -t sidecars + verbatim inline "
                 "Python / workflow run block on Windows; NO LF normalization of SHA-256SUMS; "
                 "remote GitHub Actions CI NOT triggered",
        "git_bash_path": BASH_EXE,
        "python_exe": PY_EXE,
        "python_version": sys.version,
        "baseline_commit": BASELINE_COMMIT,
        "scratch_dir": str(scratch),
    }

    # 0. CRLF + diff scope checks
    emit("=== 0. release.yml pure CRLF + 1-line diff scope ===")
    cr_count = rel_bytes.count(b"\r")
    lf_count = rel_bytes.count(b"\n")
    bare_lf = lf_count - text_after.count("\r\n")
    assert cr_count == 391 and lf_count == 391 and bare_lf == 0, (cr_count, lf_count, bare_lf)
    numstat = run_cmd(["git", "diff", "--numstat", "--", ".github/workflows/release.yml"], cwd=ROOT)
    assert numstat["stdout"].split()[:2] == ["1", "1"], numstat
    diff_names = run_cmd(["git", "diff", "--name-only"], cwd=ROOT)["stdout"].split()
    assert diff_names == [".github/workflows/release.yml"], diff_names
    diff_text = run_cmd(["git", "diff", "--", ".github/workflows/release.yml"], cwd=ROOT)["stdout"]
    (LOGS / "release-crlf-fix.diff").write_text(diff_text, encoding="utf-8", newline="\n")
    assert text_after.count(NEW_WRITE) == 1 and text_after.count(OLD_WRITE) == 0
    results["release_yml"] = {
        "after_worktree_sha256": sha256(rel_path),
        "crlf_count": cr_count, "lf_count": lf_count, "bare_lf_count": bare_lf,
        "numstat": numstat["stdout"].strip(), "tracked_diff_files": diff_names,
        "docs_and_ci_unchanged": True,
    }
    emit(f"CRLF=391 LF=391 bare_LF=0; numstat={numstat['stdout'].strip()!r}; tracked_diff={diff_names}")

    # 1. YAML structure + pins
    emit("\n=== 1. yaml.safe_load + structure + 40-hex SHA pin ===")
    yml_after = yaml.safe_load(text_after)
    yml_before = yaml.safe_load(text_before)
    jobs = yml_after["jobs"]
    assert set(jobs) >= {"build-wheels", "build-daemon-assets", "publish-pypi", "build-npm", "github-release"}
    matrix = jobs["build-daemon-assets"]["strategy"]["matrix"]["include"]
    assert [m["platform"] for m in matrix] == ["windows-amd64", "linux-amd64", "linux-arm64"]
    assert tuple(m["asset"] for m in matrix) == REQUIRED
    gh = jobs["github-release"]
    assert "build-daemon-assets" in gh["needs"] and gh["permissions"]["contents"] == "write"
    steps = {s.get("name", ""): s for s in gh["steps"]}
    files = steps["Create Release"]["with"]["files"].splitlines()
    for name in REQUIRED:
        assert f"release-assets/{name}" in files
        assert f"release-assets/{name}.sha256" in files
    assert "release-assets/SHA-256SUMS" in files
    uses = sorted({s["uses"] for j in jobs.values() for s in j["steps"] if isinstance(s, dict) and "uses" in s})
    bad_uses = [u for u in uses if "@" not in u or not re.fullmatch(r"[0-9a-f]{40}", u.split("@", 1)[1])]
    assert not bad_uses and all(u.split("@", 1)[0] in PINNED_OWNERS for u in uses), uses
    yml_before_equiv = copy.deepcopy(yml_before)
    for s in yml_before_equiv["jobs"]["github-release"]["steps"]:
        if s.get("name") == "Verify daemon assets and write SHA-256SUMS":
            s["run"] = steps["Verify daemon assets and write SHA-256SUMS"]["run"]
    assert yml_before_equiv == yml_after, "YAML structure changed beyond Verify run block"
    gen_step = next(s for s in jobs["build-daemon-assets"]["steps"] if s.get("name") == "Generate per-asset SHA-256")
    gen_run = gen_step["run"]
    assert 'sha256sum -t "${{ matrix.asset }}" > "${{ matrix.asset }}.sha256"' in gen_run
    results["yaml_structure"] = {"jobs": sorted(jobs), "pinned_actions_count": len(uses),
                                 "all_40hex_pins": True, "only_verify_run_block_changed": True}
    emit(f"jobs={sorted(jobs)}; pinned_actions={len(uses)} all 40-hex SHA; structure identical except Verify run")

    # 2. Guard needle 0 hits + negative probe
    emit("\n=== 2. no-macos-artifacts-guard needle check + negative probe ===")
    needle = "macos" + "-latest|macos-1[0-9]"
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
    probe_dir = scratch / "guard-negative-probe"
    (probe_dir / ".github" / "workflows").mkdir(parents=True)
    (probe_dir / ".github" / "workflows" / "probe.yml").write_text(
        "jobs:\n  a:\n    runs-on: macos-latest\n  b:\n    runs-on: macos-14\n", encoding="utf-8")
    grep_probe = run_cmd([BASH_EXE, "-c", grep_sh], cwd=probe_dir)
    assert "macos-latest" in grep_probe["stdout"] and "macos-14" in grep_probe["stdout"], grep_probe
    results["guard"] = {"needle": needle, "hits_real_workflows": 0, "python_re_hits": 0,
                        "negative_probe_hits": len(grep_probe["stdout"].splitlines()),
                        "negative_probe_stdout": grep_probe["stdout"].strip()}
    emit(f"guard_hits=0; negative_probe detected {len(grep_probe['stdout'].splitlines())} injected hits")

    # 3. Extract verbatim inline scripts (bytes written with no newline translation)
    emit("\n=== 3. Verbatim inline script extraction ===")
    code_after, verify_run_block = extract_verify_block(text_after)
    code_before, verify_run_block_before = extract_verify_block(text_before)
    assert code_before.count(OLD_WRITE) == 1 and code_after.count(NEW_WRITE) == 1
    assert code_before.replace(OLD_WRITE, NEW_WRITE, 1) == code_after
    VERIFY_AFTER.write_bytes(code_after.encode("utf-8"))
    VERIFY_BEFORE.write_bytes(code_before.encode("utf-8"))
    compile(VERIFY_AFTER.read_bytes(), str(VERIFY_AFTER), "exec")
    compile(VERIFY_BEFORE.read_bytes(), str(VERIFY_BEFORE), "exec")
    emit(f"after script sha256={sha256(VERIFY_AFTER)}; before script sha256={sha256(VERIFY_BEFORE)}")

    payloads = {
        "cw-daemon-windows-amd64.exe": b"SIM_WIN_AMD64_CRLF_FIX_" + b"W" * 4096,
        "cw-daemon-linux-amd64": b"SIM_LINUX_X86_64_CRLF_FIX_" + b"L" * 4096,
        "cw-daemon-linux-arm64": b"SIM_LINUX_ARM64_CRLF_FIX_" + b"A" * 4096,
    }

    def build_fixture(name: str, default_star_win: bool = False) -> Path:
        ws = scratch / name
        base = ws / "release-assets"
        base.mkdir(parents=True, exist_ok=False)
        for n in REQUIRED:
            (base / n).write_bytes(payloads[n])
        # Execute exact workflow Generate per-asset SHA-256 run block via real Git Bash
        for n in REQUIRED:
            cmd = gen_run.replace("${{ matrix.asset }}", n)
            r = run_cmd([BASH_EXE, "-c", cmd], cwd=ws)
            assert r["returncode"] == 0, r
        if default_star_win:
            win = REQUIRED[0]
            r = run_cmd([BASH_EXE, "-c",
                         f'cd release-assets && sha256sum "{win}" > "{win}.sha256"'], cwd=ws)
            assert r["returncode"] == 0, r
            sc = (base / (win + ".sha256")).read_bytes()
            assert b" *" in sc, sc
        for n in REQUIRED:
            raw_sc = (base / (n + ".sha256")).read_bytes()
            assert raw_sc.endswith(b"\n"), raw_sc
            if not default_star_win:
                assert b"*" not in raw_sc, raw_sc
        return ws

    def copy_artifacts(ws: Path, tag: str) -> None:
        dst = ARTIFACTS / tag
        dst.mkdir(parents=True, exist_ok=True)
        (dst / "SHA-256SUMS").write_bytes((ws / "release-assets" / "SHA-256SUMS").read_bytes())
        for n in REQUIRED:
            (dst / (n + ".sha256")).write_bytes((ws / "release-assets" / (n + ".sha256")).read_bytes())

    def gnu_check(ws: Path, extra: str = "") -> dict:
        flag = " --status" if extra == "--status" else ""
        return run_cmd([BASH_EXE, "-c", f"cd release-assets && sha256sum -c SHA-256SUMS{flag}"], cwd=ws)

    # 4. PRIMARY POSITIVE: after script run verbatim on Windows native Python, NO LF postprocessing
    emit("\n=== 4. Positive: after script verbatim on Windows Python (no LF postprocessing) ===")
    ws_pos1 = build_fixture("positive_windows_native")
    run_pos1 = run_cmd([PY_EXE, str(VERIFY_AFTER)], cwd=ws_pos1)
    sums_pos1 = (ws_pos1 / "release-assets" / "SHA-256SUMS").read_bytes()
    cr_pos1, lf_pos1 = sums_pos1.count(b"\r"), sums_pos1.count(b"\n")
    expected_lines = [f"{sha256_bytes(payloads[n])}  {n}" for n in REQUIRED]
    assert run_pos1["returncode"] == 0 and "Traceback" not in run_pos1["stderr"], run_pos1
    assert cr_pos1 == 0 and lf_pos1 == 3, (cr_pos1, lf_pos1, sums_pos1)
    assert sums_pos1.decode("utf-8").splitlines() == expected_lines
    chk_plain_pos1 = gnu_check(ws_pos1)
    chk_status_pos1 = gnu_check(ws_pos1, "--status")
    assert chk_plain_pos1["returncode"] == 0 and chk_status_pos1["returncode"] == 0, (chk_plain_pos1, chk_status_pos1)
    copy_artifacts(ws_pos1, "positive_windows_native")
    emit(f"after native Python rc=0, SHA-256SUMS CR={cr_pos1} LF={lf_pos1}; "
         f"Git Bash sha256sum -c rc={chk_plain_pos1['returncode']}, --status rc={chk_status_pos1['returncode']}")

    # 5. Positive 2: ENTIRE Verify workflow run block verbatim in Git Bash (includes sha256sum -c --status)
    emit("\n=== 5. Positive: entire Verify workflow run block verbatim in Git Bash ===")
    ws_pos2 = build_fixture("positive_workflow_block_gitbash")
    run_pos2 = run_cmd([BASH_EXE, "-c", verify_run_block], cwd=ws_pos2)
    sums_pos2 = (ws_pos2 / "release-assets" / "SHA-256SUMS").read_bytes()
    assert run_pos2["returncode"] == 0 and "SHA-256SUMS verified" in run_pos2["stdout"], run_pos2
    assert sums_pos2.count(b"\r") == 0 and sums_pos2.count(b"\n") == 3
    emit(f"verbatim Verify bash run block rc={run_pos2['returncode']}; stdout_tail={run_pos2['stdout'].strip().splitlines()[-1]!r}")

    # 6. Positive 3: new script on raw Git Bash '*' sidecar (regression from r1)
    emit("\n=== 6. Positive: new script on raw Git Bash '*' sidecar ===")
    ws_pos3 = build_fixture("positive_raw_star", default_star_win=True)
    run_pos3 = run_cmd([PY_EXE, str(VERIFY_AFTER)], cwd=ws_pos3)
    sums_pos3 = (ws_pos3 / "release-assets" / "SHA-256SUMS").read_bytes()
    chk_pos3 = gnu_check(ws_pos3)
    assert run_pos3["returncode"] == 0 and sums_pos3.count(b"\r") == 0 and chk_pos3["returncode"] == 0
    emit(f"raw '*' sidecar: new script rc=0, CR=0, sha256sum -c rc={chk_pos3['returncode']}")

    # 7. CONTROL: before script (7a3223da) verbatim on Windows Python -> CRLF -> GNU sha256sum -c rc=1
    emit("\n=== 7. Control: before (7a3223da) script on Windows Python reproduces CRLF failure ===")
    ws_ctl = build_fixture("control_before_7a3223da")
    run_ctl = run_cmd([PY_EXE, str(VERIFY_BEFORE)], cwd=ws_ctl)
    sums_ctl = (ws_ctl / "release-assets" / "SHA-256SUMS").read_bytes()
    cr_ctl, lf_ctl = sums_ctl.count(b"\r"), sums_ctl.count(b"\n")
    assert run_ctl["returncode"] == 0 and "Traceback" not in run_ctl["stderr"], run_ctl
    assert cr_ctl == 3 and lf_ctl == 3, (cr_ctl, lf_ctl, sums_ctl)
    chk_plain_ctl = gnu_check(ws_ctl)
    chk_status_ctl = gnu_check(ws_ctl, "--status")
    assert chk_plain_ctl["returncode"] == 1 and chk_status_ctl["returncode"] == 1, (chk_plain_ctl, chk_status_ctl)
    copy_artifacts(ws_ctl, "control_before_crlf")
    emit(f"before script python rc={run_ctl['returncode']}, SHA-256SUMS CR={cr_ctl} LF={lf_ctl}; "
         f"Git Bash sha256sum -c rc={chk_plain_ctl['returncode']} (stderr={chk_plain_ctl['stderr'].strip()!r}), "
         f"--status rc={chk_status_ctl['returncode']}")

    results["positive_and_control"] = {
        "positive_after_native_python": {
            "run": run_pos1, "sums_cr": cr_pos1, "sums_lf": lf_pos1,
            "sums_sha256": sha256_bytes(sums_pos1), "lines_exact_match": True,
            "gitbash_sha256sum_c_plain": chk_plain_pos1,
            "gitbash_sha256sum_c_status": chk_status_pos1,
            "lf_postprocessing_applied": False,
        },
        "positive_full_workflow_run_block_gitbash": {
            "run": run_pos2, "sums_cr": sums_pos2.count(b"\r"), "sums_lf": sums_pos2.count(b"\n"),
            "lf_postprocessing_applied": False,
        },
        "positive_new_script_raw_star_sidecar": {
            "run": run_pos3, "sums_cr": sums_pos3.count(b"\r"), "gitbash_sha256sum_c_plain": chk_pos3,
        },
        "control_before_7a3223da_native_python": {
            "run": run_ctl, "sums_cr": cr_ctl, "sums_lf": lf_ctl,
            "sums_sha256": sha256_bytes(sums_ctl),
            "gitbash_sha256sum_c_plain": chk_plain_ctl,
            "gitbash_sha256sum_c_status": chk_status_ctl,
            "lf_postprocessing_applied": False,
        },
    }

    # 8. Negatives: 11 cases, all rc=1 and no Traceback
    emit("\n=== 8. Negative cases (all must rc=1 without Traceback) ===")
    negatives: list[dict] = []

    def run_neg(case: str, ws: Path, expect_substr: str) -> None:
        r = run_cmd([PY_EXE, str(VERIFY_AFTER)], cwd=ws)
        ok = r["returncode"] == 1 and expect_substr in r["stderr"] and "Traceback" not in r["stderr"]
        negatives.append({"case": case, "returncode": r["returncode"],
                          "expected_substr": expect_substr, "stdout": r["stdout"],
                          "stderr": r["stderr"], "has_traceback": "Traceback" in r["stderr"],
                          "passed": ok})
        emit(f"  [{'PASS' if ok else 'FAIL'}] {case} rc={r['returncode']} traceback={'Traceback' in r['stderr']}")

    for n in REQUIRED:
        ws_n = build_fixture(f"negative_missing_asset_{n}")
        (ws_n / "release-assets" / n).unlink()
        run_neg(f"missing_asset:{n}", ws_n, "missing or empty asset")

    ws_ea = build_fixture("negative_empty_asset")
    (ws_ea / "release-assets" / REQUIRED[1]).write_bytes(b"")
    run_neg("empty_asset_zero_bytes", ws_ea, "missing or empty asset")

    win = REQUIRED[0]
    good_hash = sha256_bytes(payloads[win])
    bad_hash = ("0" if good_hash[0] != "0" else "1") + good_hash[1:]

    ws_th = build_fixture("negative_tampered_sidecar_hash")
    (ws_th / "release-assets" / (win + ".sha256")).write_bytes(f"{bad_hash}  {win}\n".encode())
    run_neg("tampered_sidecar_hash", ws_th, "checksum mismatch")

    ws_ths = build_fixture("negative_tampered_sidecar_hash_star")
    (ws_ths / "release-assets" / (win + ".sha256")).write_bytes(f"{bad_hash} *{win}\n".encode())
    run_neg("tampered_sidecar_hash_with_star", ws_ths, "checksum mismatch")

    ws_ta = build_fixture("negative_tampered_asset_bytes")
    (ws_ta / "release-assets" / win).write_bytes(payloads[win] + b"TAMPER")
    run_neg("tampered_asset_bytes", ws_ta, "checksum mismatch")

    ws_es = build_fixture("negative_empty_sidecar")
    (ws_es / "release-assets" / (win + ".sha256")).write_bytes(b"")
    run_neg("empty_sidecar_file", ws_es, "checksum mismatch")

    ws_es2 = build_fixture("negative_newline_only_sidecar")
    (ws_es2 / "release-assets" / (win + ".sha256")).write_bytes(b"\n")
    run_neg("newline_only_sidecar_file", ws_es2, "checksum mismatch")

    ws_ms = build_fixture("negative_missing_sidecar")
    (ws_ms / "release-assets" / (REQUIRED[2] + ".sha256")).unlink()
    run_neg("missing_sidecar_file", ws_ms, "missing sidecar")

    ws_fn = build_fixture("negative_wrong_filename")
    (ws_fn / "release-assets" / (win + ".sha256")).write_bytes(f"{good_hash}  other-name.exe\n".encode())
    run_neg("wrong_filename_in_sidecar", ws_fn, "checksum mismatch")

    assert len(negatives) >= 5 and all(n["passed"] for n in negatives), [n for n in negatives if not n["passed"]]
    results["negatives"] = negatives

    results["string_counts"] = {
        NEW_WRITE: text_after.count(NEW_WRITE),
        'sha256sum -t "${{ matrix.asset }}"': text_after.count('sha256sum -t "${{ matrix.asset }}"'),
        "lstrip(\"*\")": text_after.count('lstrip("*")'),
    }
    results["extracted_scripts"] = {
        "after_path": VERIFY_AFTER.relative_to(ROOT).as_posix(),
        "after_sha256": sha256(VERIFY_AFTER),
        "before_path": VERIFY_BEFORE.relative_to(ROOT).as_posix(),
        "before_sha256": sha256(VERIFY_BEFORE),
    }
    results["all_passed"] = True
    (LOGS / "crlf-validation.json").write_text(
        json.dumps(results, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    _LINES.append("ALL CRLF REMEDIATION VALIDATION CHECKS PASSED")
    (LOGS / "crlf-validation.txt").write_text("\n".join(_LINES) + "\n", encoding="utf-8", newline="\n")
    print("ALL CRLF REMEDIATION VALIDATION CHECKS PASSED", flush=True)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
