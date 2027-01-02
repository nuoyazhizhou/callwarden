# -*- coding: utf-8 -*-
"""Verification harness for REQ-05 dispatch/registry decoupling (T-1798817233287-3df94e58).

Checks:
1. yaml.safe_load (on / True key compatible), workflow_dispatch inputs release_tag (string,
   default "") and publish_registries (boolean, default False, required False).
2. Upload step `if` conditions only on steps (job-level `if` absent so publish-pypi and
   build-npm jobs still succeed and github-release is NOT skipped without always()).
3. Create Release `tag_name: ${{ inputs.release_tag || github.ref_name }}`, `if` unchanged,
   needs 3 jobs, permissions.contents == write, dist/* + 7 daemon asset refs present.
4. All uses: pinned to 40-hex SHA; macOS guard needle 0 hits in .github/workflows/ (+ negative probe).
5. Truth-matrix evaluation of parsed expressions across scenarios (tag push, dispatch
   publish_registries=false, dispatch publish_registries=true, plus release_tag fallback).
6. Regression of inline Verify daemon assets script AND full Verify `run` block in real Git Bash:
   positive (`-t` + Linux sidecars, plus raw `*` sidecar) with CR=0/LF=3 SHA-256SUMS, and 9 negatives
   all rc=1 with `::error::` and no Traceback. Also verifies Verify run block & build jobs unchanged
   vs baseline commit.
"""
from __future__ import annotations

import argparse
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

BASELINE_DEFAULT = "704fe48f43d0dfc32c79f65a3d701c3746affbf5"
BASH_EXE = r"C:\Program Files\Git\bin\bash.exe"
REQUIRED = ("cw-daemon-windows-amd64.exe", "cw-daemon-linux-amd64", "cw-daemon-linux-arm64")
PINNED_OWNERS = {
    "actions/checkout", "actions/setup-python", "dtolnay/rust-toolchain",
    "actions/upload-artifact", "actions/download-artifact", "softprops/action-gh-release",
    "actions/setup-node",
}
EXPECTED_UPLOAD_IF = "startsWith(github.ref, 'refs/tags/v') || inputs.publish_registries"
EXPECTED_REL_IF = "startsWith(github.ref, 'refs/tags/v') || github.event_name == 'workflow_dispatch'"
EXPECTED_TAG_NAME = "${{ inputs.release_tag || github.ref_name }}"

_LINES: list[str] = []


def emit(s: str = "") -> None:
    _LINES.append(str(s))
    print(s, flush=True)


def sha256_bytes(b: bytes) -> str:
    return hashlib.sha256(b).hexdigest()


def sha256(p: Path) -> str:
    return sha256_bytes(Path(p).read_bytes())


def run_cmd(argv: list[str], cwd: Path) -> dict:
    p = subprocess.run(argv, cwd=str(cwd), capture_output=True, text=True,
                       encoding="utf-8", errors="replace", timeout=120)
    return {"argv": argv, "cwd": str(cwd), "returncode": p.returncode,
            "stdout": p.stdout or "", "stderr": p.stderr or ""}


def eval_gh(expr: str, ctx: dict):
    """Minimal evaluator for GitHub expressions used by this workflow's guards/tag_name."""
    s = expr.strip()
    if s.startswith("${{") and s.endswith("}}"):
        s = s[3:-2].strip()
    # Split top-level `||` (none of our expressions nest parentheses around `||`)
    parts = [p.strip() for p in s.split("||")]
    val = ""
    for part in parts:
        val = eval_term(part, ctx)
        if val:
            return val
    return val


def eval_term(term: str, ctx: dict):
    if "==" in term:
        lhs, rhs = term.split("==", 1)
        return eval_term(lhs.strip(), ctx) == eval_term(rhs.strip(), ctx)
    term = term.strip()
    if term.startswith("startsWith(") and term.endswith(")"):
        inner = term[len("startsWith("):-1]
        a, b = [x.strip() for x in inner.split(",", 1)]
        return str(eval_term(a, ctx)).startswith(str(eval_term(b, ctx)))
    if (term.startswith("'") and term.endswith("'")) or (term.startswith('"') and term.endswith('"')):
        return term[1:-1]
    if term == "true":
        return True
    if term == "false":
        return False
    cur = ctx
    for k in term.split("."):
        if isinstance(cur, dict) and k in cur:
            cur = cur[k]
        else:
            return "" if k != "publish_registries" else False
    return cur


def extract_verify(yml: dict) -> tuple[str, str]:
    steps = {s.get("name", ""): s for s in yml["jobs"]["github-release"]["steps"]}
    run_block = steps["Verify daemon assets and write SHA-256SUMS"]["run"]
    lines = run_block.splitlines()
    i0 = next(i for i, ln in enumerate(lines) if ln.strip() == "python - <<'PY'")
    i1 = next(i for i in range(i0 + 1, len(lines)) if lines[i].strip() == "PY")
    return textwrap.dedent("\n".join(lines[i0 + 1:i1])) + "\n", run_block


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--root", default=None)
    ap.add_argument("--work", default=None, help="Directory for logs/sim/probe outputs")
    ap.add_argument("--baseline-file", default=None, help="Baseline release.yml text file")
    ap.add_argument("--baseline", default=BASELINE_DEFAULT)
    args = ap.parse_args()

    script_p = Path(__file__).resolve()
    default_root = script_p.parents[4]
    root = Path(args.root).resolve() if args.root else default_root
    run_ev = default_root / "evidence" / "REQ05" / "20270102-exec-disp-r1"
    work = Path(args.work).resolve() if args.work else (run_ev / "logs")
    logs_dir = work / "validation-artifacts"
    logs_dir.mkdir(parents=True, exist_ok=True)
    scratch = Path(tempfile.mkdtemp(prefix="req05-disp-sim-"))
    sim_root = scratch / "sim-release"
    probe_dir = scratch / "guard-negative-probe"

    if not Path(BASH_EXE).is_file():
        raise RuntimeError(f"Git Bash missing: {BASH_EXE}")

    rel_path = root / ".github" / "workflows" / "release.yml"
    rel_bytes = rel_path.read_bytes()
    text = rel_bytes.decode("utf-8")
    bare_lf = text.count("\n") - text.count("\r\n")
    assert bare_lf == 0, f"bare LF count={bare_lf}"

    results: dict = {
        "scope": "local YAML structure + expression truth matrix + real Git Bash inline/full Verify regression; remote GitHub Actions NOT triggered",
        "root": str(root),
        "release_yml": {
            "after_sha256": sha256(rel_path),
            "bare_lf": bare_lf,
            "crlf_count": text.count("\r\n"),
        },
    }

    # 1. YAML structure
    emit("=== 1. YAML parse + structure assertions ===")
    yml = yaml.safe_load(text)
    on_block = yml.get("on", yml.get(True))
    assert isinstance(on_block, dict), on_block
    wd = on_block["workflow_dispatch"]
    assert isinstance(wd, dict) and "inputs" in wd, wd
    inputs = wd["inputs"]
    rt = inputs["release_tag"]
    pr = inputs["publish_registries"]
    assert rt["type"] == "string" and rt.get("required") is False and rt.get("default", "") == "", rt
    assert pr["type"] == "boolean" and pr.get("default") is False and pr.get("required") is False, pr

    jobs = yml["jobs"]
    for jname in ("publish-pypi", "build-npm", "github-release"):
        assert "if" not in jobs[jname], f"job-level if must NOT exist on {jname}"
    pypi_steps = {s.get("name", ""): s for s in jobs["publish-pypi"]["steps"]}
    npm_steps = {s.get("name", ""): s for s in jobs["build-npm"]["steps"]}
    gh = jobs["github-release"]
    gh_steps = {s.get("name", ""): s for s in gh["steps"]}
    pypi_if = pypi_steps["Publish to PyPI"]["if"]
    npm_if = npm_steps["Publish to npm"]["if"]
    rel_if = gh_steps["Create Release"]["if"]
    assert pypi_if == EXPECTED_UPLOAD_IF, pypi_if
    assert npm_if == EXPECTED_UPLOAD_IF, npm_if
    assert rel_if == EXPECTED_REL_IF, rel_if
    cr_with = gh_steps["Create Release"]["with"]
    assert cr_with.get("tag_name") == EXPECTED_TAG_NAME, cr_with.get("tag_name")
    assert gh["needs"] == ["publish-pypi", "build-npm", "build-daemon-assets"], gh["needs"]
    assert gh["permissions"]["contents"] == "write", gh["permissions"]
    files = cr_with["files"].splitlines()
    assert "dist/*" in files, files
    for n in REQUIRED:
        assert f"release-assets/{n}" in files and f"release-assets/{n}.sha256" in files, n
    assert "release-assets/SHA-256SUMS" in files
    uses = sorted({s["uses"] for j in jobs.values() for s in j["steps"] if isinstance(s, dict) and "uses" in s})
    bad_uses = [u for u in uses if "@" not in u or not re.fullmatch(r"[0-9a-f]{40}", u.split("@", 1)[1])]
    assert not bad_uses, bad_uses
    assert all(u.split("@", 1)[0] in PINNED_OWNERS for u in uses), uses
    matrix = jobs["build-daemon-assets"]["strategy"]["matrix"]["include"]
    assert [m["platform"] for m in matrix] == ["windows-amd64", "linux-amd64", "linux-arm64"]
    assert tuple(m["asset"] for m in matrix) == REQUIRED
    gen_step = next(s for s in jobs["build-daemon-assets"]["steps"] if s.get("name") == "Generate per-asset SHA-256")
    assert 'sha256sum -t "${{ matrix.asset }}" > "${{ matrix.asset }}.sha256"' in gen_step["run"]

    if args.baseline_file:
        base_text = Path(args.baseline_file).read_bytes().decode("utf-8")
    else:
        base_text = subprocess.run(["git", "show", f"{args.baseline}:.github/workflows/release.yml"],
                                   cwd=str(root), capture_output=True, check=True).stdout.decode("utf-8")
    base_yml = yaml.safe_load(base_text)
    code_new, run_block_new = extract_verify(yml)
    code_old, run_block_old = extract_verify(base_yml)
    assert code_new == code_old, "inline Verify Python changed vs baseline"
    assert run_block_new == run_block_old, "full Verify run block changed vs baseline"
    for unchanged_job in ("build-wheels", "build-daemon-assets"):
        assert jobs[unchanged_job] == base_yml["jobs"][unchanged_job], f"{unchanged_job} changed"
    # Non-target parts of publish jobs unchanged except step `if` and on/Create Release with
    pypi_old_steps = {s.get("name", ""): s for s in base_yml["jobs"]["publish-pypi"]["steps"]}
    npm_old_steps = {s.get("name", ""): s for s in base_yml["jobs"]["build-npm"]["steps"]}
    for k in pypi_steps["Publish to PyPI"]:
        if k != "if":
            assert pypi_steps["Publish to PyPI"][k] == pypi_old_steps["Publish to PyPI"][k]
    for k in npm_steps["Publish to npm"]:
        if k != "if":
            assert npm_steps["Publish to npm"][k] == npm_old_steps["Publish to npm"][k]
    for k in cr_with:
        if k != "tag_name":
            assert cr_with[k] == {s.get("name", ""): s for s in base_yml["jobs"]["github-release"]["steps"]}["Create Release"]["with"][k]

    emit(f"inputs OK; pypi/npm if={pypi_if!r}; release tag_name={cr_with['tag_name']!r}; uses={len(uses)} all 40-hex")
    results["structure"] = {
        "inputs": inputs, "pypi_if": pypi_if, "npm_if": npm_if, "release_if": rel_if,
        "tag_name": cr_with["tag_name"], "needs": gh["needs"], "permissions": gh["permissions"],
        "job_level_if_absent": True, "verify_unchanged_vs_baseline": True,
        "build_jobs_unchanged_vs_baseline": True, "uses": uses,
    }

    # 2. macOS guard needle
    emit("\n=== 2. macOS guard needle ===")
    needle = "macos" + "-latest|macos-1[0-9]"
    grep_sh = f"grep -rEn {shlex.quote(needle)} .github/workflows/ || true"
    grep_real = run_cmd([BASH_EXE, "-c", grep_sh], cwd=root)
    real_hits = [ln for ln in grep_real["stdout"].splitlines() if ln.strip()]
    assert not real_hits, real_hits
    py_hits = []
    for p in sorted((root / ".github" / "workflows").rglob("*")):
        if p.is_file():
            for i, ln in enumerate(p.read_text(encoding="utf-8", errors="replace").splitlines(), 1):
                if re.search(needle, ln):
                    py_hits.append(f"{p.relative_to(root)}:{i}")
    assert not py_hits, py_hits
    if probe_dir.exists():
        shutil.rmtree(probe_dir)
    (probe_dir / ".github" / "workflows").mkdir(parents=True)
    (probe_dir / ".github" / "workflows" / "probe.yml").write_text(
        "jobs:\n  a:\n    runs-on: macos-latest\n  b:\n    runs-on: macos-14\n", encoding="utf-8")
    grep_probe = run_cmd([BASH_EXE, "-c", grep_sh], cwd=probe_dir)
    assert "macos-latest" in grep_probe["stdout"] and "macos-14" in grep_probe["stdout"], grep_probe
    emit(f"guard hits=0; negative probe lines={len(grep_probe['stdout'].splitlines())} (macos-latest & macos-14)")
    results["guard"] = {"needle": needle, "real_hits": 0, "negative_probe_stdout": grep_probe["stdout"]}

    # 3. Expression truth matrix
    emit("\n=== 3. Expression truth-matrix evaluation ===")
    scenarios = [
        ("s1_tag_push_no_inputs", {"github": {"ref": "refs/tags/v0.3.28", "ref_name": "v0.3.28", "event_name": "push"}, "inputs": {}},
         True, True, True, "v0.3.28"),
        ("s1b_tag_push_explicit_false", {"github": {"ref": "refs/tags/v0.3.28", "ref_name": "v0.3.28", "event_name": "push"}, "inputs": {"publish_registries": False, "release_tag": ""}},
         True, True, True, "v0.3.28"),
        ("s2_dispatch_default_false_with_release_tag", {"github": {"ref": "refs/heads/alm/req05-T-1798817233287-3df94e58", "ref_name": "alm/req05-T-1798817233287-3df94e58", "event_name": "workflow_dispatch"}, "inputs": {"publish_registries": False, "release_tag": "v0.3.28"}},
         False, False, True, "v0.3.28"),
        ("s2b_dispatch_default_false_empty_tag_fallback", {"github": {"ref": "refs/heads/alm/req05-T-1798817233287-3df94e58", "ref_name": "alm/req05-T-1798817233287-3df94e58", "event_name": "workflow_dispatch"}, "inputs": {"publish_registries": False, "release_tag": ""}},
         False, False, True, "alm/req05-T-1798817233287-3df94e58"),
        ("s3_dispatch_true", {"github": {"ref": "refs/heads/alm/req05-T-1798817233287-3df94e58", "ref_name": "alm/req05-T-1798817233287-3df94e58", "event_name": "workflow_dispatch"}, "inputs": {"publish_registries": True, "release_tag": "v0.3.28"}},
         True, True, True, "v0.3.28"),
    ]
    matrix_out = []
    for name, ctx, exp_pypi, exp_npm, exp_rel, exp_tag in scenarios:
        got_pypi = bool(eval_gh(pypi_if, ctx))
        got_npm = bool(eval_gh(npm_if, ctx))
        got_rel = bool(eval_gh(rel_if, ctx))
        got_tag = eval_gh(cr_with["tag_name"], ctx)
        job_pypi_runs = True  # no job-level if; skipped step => job conclusion success
        job_npm_runs = True
        gh_needs_satisfied = True  # needs jobs all non-skipped => github-release runs when rel_if true
        ok = (got_pypi, got_npm, got_rel, got_tag) == (exp_pypi, exp_npm, exp_rel, exp_tag)
        assert ok, (name, got_pypi, got_npm, got_rel, got_tag)
        rec = {"scenario": name, "pypi_step_if": got_pypi, "npm_step_if": got_npm,
               "release_step_if": got_rel, "tag_name": got_tag,
               "publish_pypi_job_conclusion": "success (runs; upload step skipped only when if=false)",
               "build_npm_job_conclusion": "success (runs; publish step skipped only when if=false)",
               "github_release_skipped": False}
        matrix_out.append(rec)
        emit(f"  [PASS] {name}: pypi={got_pypi} npm={got_npm} release={got_rel} tag={got_tag}")
    results["truth_matrix"] = matrix_out

    # 4. Inline script & full Verify run regression in real Git Bash
    emit("\n=== 4. Verify daemon assets regression (real Git Bash + extracted Python) ===")
    verify_py = logs_dir / "extracted_verify_daemon_assets.py"
    verify_py.write_text(code_new, encoding="utf-8", newline="\n")
    compile(code_new, str(verify_py), "exec")
    payloads = {
        "cw-daemon-windows-amd64.exe": b"SIM_WIN_DISP_" + b"W" * 2048,
        "cw-daemon-linux-amd64": b"SIM_LINUX_DISP_" + b"L" * 2048,
        "cw-daemon-linux-arm64": b"SIM_ARM64_DISP_" + b"A" * 2048,
    }

    def build_fixture(name: str) -> Path:
        ws = sim_root / name
        if ws.exists():
            shutil.rmtree(ws)
        (ws / "release-assets").mkdir(parents=True)
        for n, b in payloads.items():
            (ws / "release-assets" / n).write_bytes(b)
        return ws

    def write_sidecars(ws: Path, dash_t_win: bool = True) -> None:
        win = REQUIRED[0]
        cmd = f'cd release-assets && sha256sum {"-t " if dash_t_win else ""}"{win}" > "{win}.sha256"'
        r = run_cmd([BASH_EXE, "-c", cmd], cwd=ws)
        assert r["returncode"] == 0, r
        for n in REQUIRED[1:]:
            h = sha256_bytes((ws / "release-assets" / n).read_bytes())
            (ws / "release-assets" / (n + ".sha256")).write_bytes(f"{h}  {n}\n".encode("utf-8"))

    def run_full_bash(ws: Path) -> dict:
        return run_cmd([BASH_EXE, "-c", run_block_new], cwd=ws)

    def run_inline(ws: Path) -> dict:
        return run_cmd([sys.executable, str(verify_py)], cwd=ws)

    def assert_positive(ws: Path, label: str) -> dict:
        ri = run_inline(ws)
        assert ri["returncode"] == 0, (label, ri)
        raw1 = (ws / "release-assets" / "SHA-256SUMS").read_bytes()
        exp_bytes = ("".join(f"{sha256_bytes(payloads[n])}  {n}\n" for n in REQUIRED)).encode("utf-8")
        assert raw1 == exp_bytes, (label, raw1, exp_bytes)
        assert raw1.count(b"\r") == 0 and raw1.count(b"\n") == 3
        # Run full bash Verify block (rewrites SHA-256SUMS then sha256sum -c --status)
        rb = run_full_bash(ws)
        assert rb["returncode"] == 0, (label, rb)
        raw2 = (ws / "release-assets" / "SHA-256SUMS").read_bytes()
        assert raw2 == exp_bytes, (label, raw2)
        chk = run_cmd([BASH_EXE, "-c", "cd release-assets && sha256sum -c SHA-256SUMS --status"], cwd=ws)
        assert chk["returncode"] == 0, chk
        emit(f"  [PASS] positive {label}: inline & full Git Bash rc=0, CR=0 LF=3, sha256sum -c --status OK")
        return {"label": label, "inline_rc": ri["returncode"], "full_bash_rc": rb["returncode"],
                "sums_cr": raw2.count(b"\r"), "sums_lf": raw2.count(b"\n"), "exact_bytes": True}

    positives = []
    ws1 = build_fixture("pos_dash_t"); write_sidecars(ws1, True)
    positives.append(assert_positive(ws1, "yaml_dash_t_windows_plus_linux_sidecars"))
    ws2 = build_fixture("pos_raw_star"); write_sidecars(ws2, False)
    positives.append(assert_positive(ws2, "raw_default_gitbash_star_sidecars"))
    results["positives"] = positives

    negatives = []

    def neg(case: str, ws: Path) -> None:
        ri = run_inline(ws)
        rb = run_full_bash(ws)
        ok = (ri["returncode"] == 1 and rb["returncode"] != 0
              and "::error::" in ri["stderr"] and "Traceback" not in ri["stderr"])
        negatives.append({"case": case, "inline_rc": ri["returncode"], "full_bash_rc": rb["returncode"],
                          "stderr_last": (ri["stderr"].strip().splitlines() or [""])[-1], "passed": ok})
        emit(f"  [{'PASS' if ok else 'FAIL'}] neg {case} inline_rc={ri['returncode']} full_bash_rc={rb['returncode']}")
        assert ok, negatives[-1]

    for i, m in enumerate(REQUIRED):
        ws = build_fixture(f"neg_missing_{i}"); write_sidecars(ws)
        (ws / "release-assets" / m).unlink()
        neg(f"missing_asset:{m}", ws)
    ws = build_fixture("neg_missing_sc"); write_sidecars(ws)
    (ws / "release-assets" / (REQUIRED[1] + ".sha256")).unlink()
    neg("missing_sidecar", ws)
    ws = build_fixture("neg_empty"); write_sidecars(ws)
    (ws / "release-assets" / REQUIRED[2]).write_bytes(b"")
    neg("empty_asset", ws)
    ws = build_fixture("neg_tamper_sc"); write_sidecars(ws)
    good_h = sha256_bytes(payloads[REQUIRED[0]])
    bad_h = ("0" if good_h[0] != "0" else "1") + good_h[1:]
    (ws / "release-assets" / (REQUIRED[0] + ".sha256")).write_bytes(f"{bad_h} *{REQUIRED[0]}\n".encode("utf-8"))
    neg("tampered_sidecar_hash_with_star", ws)
    ws = build_fixture("neg_tamper_asset"); write_sidecars(ws)
    (ws / "release-assets" / REQUIRED[1]).write_bytes(payloads[REQUIRED[1]] + b"TAMPER")
    neg("tampered_asset_bytes", ws)
    ws = build_fixture("neg_wrong_fn"); write_sidecars(ws)
    (ws / "release-assets" / (REQUIRED[0] + ".sha256")).write_text(f"{good_h}  wrong-name.exe\n", encoding="utf-8")
    neg("wrong_filename_in_sidecar", ws)
    ws = build_fixture("neg_empty_sc"); write_sidecars(ws)
    (ws / "release-assets" / (REQUIRED[0] + ".sha256")).write_bytes(b"\n")
    neg("empty_sidecar", ws)
    assert len(negatives) == 9 and all(n["passed"] for n in negatives)
    results["negatives"] = negatives

    # Keep raw sample artifacts (sidecars + SHA-256SUMS bytes) compactly in evidence; clean scratch
    sample_dir = logs_dir / "positive-sidecars-and-sums"
    sample_dir.mkdir(parents=True, exist_ok=True)
    for n in REQUIRED:
        shutil.copy2(ws1 / "release-assets" / (n + ".sha256"), sample_dir / (n + ".sha256"))
    shutil.copy2(ws1 / "release-assets" / "SHA-256SUMS", sample_dir / "SHA-256SUMS.dash_t")
    shutil.copy2(ws2 / "release-assets" / (REQUIRED[0] + ".sha256"), sample_dir / (REQUIRED[0] + ".raw-star.sha256"))
    shutil.copy2(ws2 / "release-assets" / "SHA-256SUMS", sample_dir / "SHA-256SUMS.raw_star")
    shutil.rmtree(scratch, ignore_errors=True)
    for pc in work.rglob("__pycache__"):
        shutil.rmtree(pc, ignore_errors=True)
    results["all_passed"] = True
    (logs_dir / "disp-validation.json").write_text(
        json.dumps(results, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    (logs_dir / "disp-validation.txt").write_text("\n".join(_LINES) + "\n", encoding="utf-8")
    emit("ALL DISPATCH DECOUPLING VALIDATION CHECKS PASSED")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
