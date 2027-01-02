# -*- coding: utf-8 -*-
"""Static symbol-resolution and scope self-check for Linux cw_daemon.rs E0425 fix.

Verifies (without cross-compiling):
1. `resources_reload_diff_message` is defined as a top-level (brace depth 0) `fn` in crate root.
2. `#[cfg(unix)] mod unix { ... }` range located via Rust-aware brace pairing; `use super::{...}`
   inside `mod unix` includes `resources_reload_diff_message`.
3. Call site `resources_reload_diff_message(startup_resources, &current_resources)` lies strictly
   inside `mod unix` (after the `use` import).
4. All diff hunks of `rust_ext/src/bin/cw_daemon.rs` are strictly inside `#[cfg(unix)] mod unix`
   (Windows build unaffected by construction) and numstat is minimal (1 insertion, 1 deletion).
5. Root-cause cross-check against saved CI log job-164990312182-linux-amd64-daemon.log.
6. Optional non-blocking `rustfmt --check` on an isolated import block snippet.
"""
from __future__ import annotations

import json
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(r"C:\Users\wanpi\cw-build\req05-T-1798817233287-3df94e58\callwarden")
SRC = ROOT / "rust_ext" / "src" / "bin" / "cw_daemon.rs"
OUT_JSON = Path(__file__).resolve().parents[1] / "logs" / "static-verification.json"
CI_LOG = Path(r"C:\git_work\callwarden\evidence\REQ05\20270102-ci-run-1-820575b1\job-164990312182-linux-amd64-daemon.log")


def mask_rust_noncode(text: str) -> str:
    """Replace comments/strings/char literals with spaces, preserving offsets and newlines."""
    out = list(text)
    i, n = 0, len(text)

    def blank(a: int, b: int) -> None:
        for k in range(a, b):
            if out[k] != "\n":
                out[k] = " "

    while i < n:
        ch = text[i]
        if ch == "/" and i + 1 < n and text[i + 1] == "/":
            j = text.find("\n", i + 2)
            j = n if j == -1 else j
            blank(i, j)
            i = j
            continue
        if ch == "/" and i + 1 < n and text[i + 1] == "*":
            depth = 1
            j = i + 2
            while j < n and depth > 0:
                if text.startswith("/*", j):
                    depth += 1
                    j += 2
                elif text.startswith("*/", j):
                    depth -= 1
                    j += 2
                else:
                    j += 1
            blank(i, j)
            i = j
            continue
        # raw strings: r"...", r#"..."#, br"...", br#"..."#
        m_raw = re.match(r"(?:br|r)(#+)?\"", text[i:])
        if m_raw and (i == 0 or not (text[i - 1].isalnum() or text[i - 1] == "_")):
            hashes = m_raw.group(1) or ""
            closer = '"' + hashes
            j = text.find(closer, i + m_raw.end())
            j = n if j == -1 else j + len(closer)
            blank(i, j)
            i = j
            continue
        if ch == '"':
            j = i + 1
            while j < n:
                if text[j] == "\\":
                    j += 2
                    continue
                if text[j] == '"':
                    j += 1
                    break
                j += 1
            blank(i, min(j, n))
            i = j
            continue
        if ch == "'":
            m_ch = re.match(r"'(?:\\.|[^'\\\n])'", text[i:])
            if m_ch:
                j = i + len(m_ch.group(0))
                blank(i, j)
                i = j
                continue
        i += 1
    return "".join(out)


def line_of(text: str, pos: int) -> int:
    return text.count("\n", 0, pos) + 1


def find_matching_brace(masked: str, open_pos: int) -> int:
    depth = 0
    for pos in range(open_pos, len(masked)):
        c = masked[pos]
        if c == "{":
            depth += 1
        elif c == "}":
            depth -= 1
            if depth == 0:
                return pos
    raise AssertionError("unmatched opening brace at offset " + str(open_pos))


def main() -> int:
    raw_bytes = SRC.read_bytes()
    raw = raw_bytes.decode("utf-8")
    crlf_count = raw.count("\r\n")
    lf_count = raw.count("\n")
    masked = mask_rust_noncode(raw)

    # 1. Top-level definition of resources_reload_diff_message at brace depth 0
    depths = [0] * (len(masked) + 1)
    d = 0
    for idx, c in enumerate(masked):
        depths[idx] = d
        if c == "{":
            d += 1
        elif c == "}":
            d -= 1
    depths[len(masked)] = d
    assert d == 0, f"file brace depth did not return to 0: {d}"

    def_matches = list(re.finditer(r"\bfn\s+resources_reload_diff_message\s*\(", masked))
    top_defs = [m for m in def_matches if depths[m.start()] == 0]
    assert len(top_defs) == 1, f"expected 1 top-level fn definition, found {len(top_defs)}"
    def_line = line_of(masked, top_defs[0].start())

    # 2. Locate `mod unix {` preceded by #[cfg(unix)] at depth 0
    unix_matches = [m for m in re.finditer(r"\bmod\s+unix\s*\{", masked) if depths[m.start()] == 0]
    assert len(unix_matches) == 1, f"expected 1 top-level mod unix, found {len(unix_matches)}"
    um = unix_matches[0]
    open_brace = masked.index("{", um.start(), um.end())
    close_brace = find_matching_brace(masked, open_brace)
    unix_start_line = line_of(masked, um.start())
    unix_end_line = line_of(masked, close_brace)
    cfg_before = raw[max(0, um.start() - 80):um.start()]
    assert "#[cfg(unix)]" in cfg_before, f"missing #[cfg(unix)] near mod unix: {cfg_before!r}"

    # `use super::{ ... }` inside mod unix containing resources_reload_diff_message
    use_super_matches = list(re.finditer(r"\buse\s+super::\s*\{([^}]*)\}", masked[um.start():close_brace], re.S))
    importing_blocks = [
        (um.start() + m.start(), um.start() + m.end(), m.group(1))
        for m in use_super_matches
        if "resources_reload_diff_message" in m.group(1)
    ]
    assert len(importing_blocks) == 1, f"expected 1 use super block importing target, got {len(importing_blocks)}"
    use_line_start = line_of(masked, importing_blocks[0][0])
    use_items = sorted(
        s.strip() for s in importing_blocks[0][2].split(",") if s.strip()
    )

    # 3. Call site inside mod unix
    call_matches = list(re.finditer(r"\bresources_reload_diff_message\s*\(\s*startup_resources\s*,\s*&current_resources\s*\)", masked))
    assert len(call_matches) >= 1, "call site not found"
    call_lines = [line_of(masked, m.start()) for m in call_matches]
    in_unix_calls = [ln for ln in call_lines if unix_start_line < ln < unix_end_line and ln > use_line_start]
    assert 2355 in in_unix_calls or len(in_unix_calls) >= 1, (call_lines, unix_start_line, unix_end_line)
    assert all(unix_start_line < ln < unix_end_line for ln in in_unix_calls), (in_unix_calls, unix_start_line, unix_end_line)

    # 4. Diff scope & minimality checks
    diff_p = subprocess.run(["git", "diff", "--", "rust_ext/src/bin/cw_daemon.rs"], cwd=str(ROOT),
                            capture_output=True, text=True, encoding="utf-8", errors="replace", check=True)
    diff_text = diff_p.stdout
    numstat_p = subprocess.run(["git", "diff", "--numstat", "--", "rust_ext/src/bin/cw_daemon.rs"], cwd=str(ROOT),
                               capture_output=True, text=True, check=True).stdout.strip()
    numstat_parts = numstat_p.split("\t")
    assert numstat_parts[0] == "1" and numstat_parts[1] == "1", f"unexpected numstat: {numstat_p}"
    hunk_headers = re.findall(r"^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@", diff_text, re.M)
    assert len(hunk_headers) == 1, f"expected single diff hunk, got {len(hunk_headers)}"
    hunk_old_start = int(hunk_headers[0][0])
    assert unix_start_line < hunk_old_start < unix_end_line, (hunk_old_start, unix_start_line, unix_end_line)
    assert "resources_reload_diff_message" in diff_text and "fn resources_reload_diff_message" not in diff_text

    # 5. CI log cross-check (root-cause reference, read-only)
    ci_ref = {"log_path": str(CI_LOG), "exists": CI_LOG.is_file()}
    if CI_LOG.is_file():
        ci_text = CI_LOG.read_text(encoding="utf-8", errors="replace")
        e0425_lines = [ln.strip() for ln in ci_text.splitlines() if "E0425" in ln or "2355" in ln]
        ci_ref["matching_excerpt_lines"] = e0425_lines[:12]
        ci_ref["contains_target_fn"] = "resources_reload_diff_message" in ci_text
        assert ci_ref["contains_target_fn"], "CI log did not mention resources_reload_diff_message"

    # 6. Optional rustfmt check on isolated import snippet (non-blocking)
    rustfmt_check: dict = {"attempted": False}
    snippet = (
        "mod unix {\n"
        "    use super::{\n"
        "        assemble_resources_at, classify_startup_recover, format_startup_recover_summary_line,\n"
        "        format_startup_recover_ws_line, resources_reload_diff_message,\n"
        "    };\n"
        "    pub fn touch() { let _ = (assemble_resources_at, classify_startup_recover, format_startup_recover_summary_line, format_startup_recover_ws_line, resources_reload_diff_message); }\n"
        "}\n"
        "fn assemble_resources_at() {}\nfn classify_startup_recover() {}\n"
        "fn format_startup_recover_summary_line() {}\nfn format_startup_recover_ws_line() {}\n"
        "fn resources_reload_diff_message() {}\n"
    )
    try:
        rf = subprocess.run(["rustfmt", "--version"], capture_output=True, text=True, timeout=15)
        if rf.returncode == 0:
            rustfmt_check["attempted"] = True
            rustfmt_check["version"] = rf.stdout.strip()
            chk = subprocess.run(["rustfmt", "--check", "--edition", "2021"], input=snippet,
                                 capture_output=True, text=True, timeout=20)
            rustfmt_check["returncode"] = chk.returncode
            rustfmt_check["stdout"] = chk.stdout[:2000]
            rustfmt_check["stderr"] = chk.stderr[:1000]
    except Exception as exc:  # noqa: BLE001
        rustfmt_check["error"] = f"{type(exc).__name__}: {exc}"

    result = {
        "pass": True,
        "file": "rust_ext/src/bin/cw_daemon.rs",
        "line_endings": {"lf_count": lf_count, "crlf_count": crlf_count, "pure_lf": crlf_count == 0},
        "definition": {"line": def_line, "brace_depth": 0, "visibility": "private fn (visible to child modules via super::)"},
        "mod_unix": {
            "start_line": unix_start_line, "end_line": unix_end_line,
            "brace_pairing": "verified matching open/close braces on masked Rust source",
            "preceded_by_cfg_unix": True,
        },
        "import_block": {
            "start_line": use_line_start,
            "end_line": line_of(masked, importing_blocks[0][1]),
            "items_sorted": use_items,
            "contains_resources_reload_diff_message": True,
        },
        "call_sites_inside_mod_unix_lines": in_unix_calls,
        "all_call_lines": call_lines,
        "diff": {
            "numstat": numstat_p, "hunk_count": len(hunk_headers),
            "hunk_old_start": hunk_old_start, "all_hunks_inside_cfg_unix_mod": True,
            "diff_text": diff_text,
        },
        "ci_log_reference": ci_ref,
        "rustfmt_isolated_snippet_check": rustfmt_check,
    }
    OUT_JSON.parent.mkdir(parents=True, exist_ok=True)
    OUT_JSON.write_text(json.dumps(result, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    print(json.dumps({k: result[k] for k in ("pass", "line_endings", "definition", "mod_unix", "call_sites_inside_mod_unix_lines")}, ensure_ascii=False))
    print("STATIC_VERIFICATION_PASS")
    return 0


if __name__ == "__main__":
    sys.exit(main())
