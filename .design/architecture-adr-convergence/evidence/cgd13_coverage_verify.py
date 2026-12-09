#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""G-D1-3 verify：A1-A5 硬门禁逐项判定（只读）。

只读约束：graph.db / legacy / governance 均 mode=ro + query_only；
A3 通过 `cw graph-model migration compare`（daemon 只读 RPC）取权威偏差。

F1（reviewer finding，2026-12-09）：A1/A2 的基线由「当前 HEAD」改为
**snapshot 自身 `commit_sha`**（并用该 commit 反查 tree 校验），当前 HEAD 漂移
仅作 `info` 输出。理由：K 层 snapshot 按 commit 内容寻址，提交证据导致 HEAD
前移不应让已有判据失效，否则脚本在评审阶段必然 all_pass=false。
"""
from __future__ import annotations

import hashlib
import json
import os
import re
import sqlite3
import subprocess
import sys

ROOT = r"c:\git_work\callwarden"
HOME = os.path.expanduser("~")
CW = os.path.join(HOME, ".callwarden")
GRAPH = os.path.join(CW, "graph.db")
LEGACY = os.path.join(CW, "callwarden.db")
GOVERNANCE = os.path.join(CW, "governance.db")
BACKUP = os.path.join(CW, "backups", "graph.db.pre-gd13-20261209_092932")
BACKUP_SHA256 = "660b87040f266bf084db7fa89ebc80b7e130232e2ec4bf74b83ba29b129c611a"
LEGACY_SYMBOLS_BASELINE = 38961
LEGACY_LIVE_BASELINE = 2302
LEGACY_LAST_PARSED_BASELINE = 1796752436.5099835

SUPPORTED = {
    ".rs", ".ts", ".tsx", ".js", ".jsx", ".mjs", ".cjs", ".py", ".kt", ".kts",
    ".go", ".java", ".c", ".h", ".cpp", ".cc", ".cxx", ".hpp", ".hh", ".hxx",
    ".cs", ".rb", ".php", ".swift", ".scala", ".sc", ".tf", ".hcl", ".ex", ".exs",
}


def ro(path: str) -> sqlite3.Connection:
    conn = sqlite3.connect(f"file:{path}?mode=ro", uri=True)
    conn.execute("PRAGMA query_only=ON")
    return conn


def sha256(path: str) -> str:
    h = hashlib.sha256()
    with open(path, "rb") as fh:
        for chunk in iter(lambda: fh.read(8 * 1024 * 1024), b""):
            h.update(chunk)
    return h.hexdigest()


def git(*args: str) -> str:
    return subprocess.run(["git", "-C", ROOT, *args], capture_output=True, text=True,
                          encoding="utf-8", errors="replace").stdout.strip()


def norm(p: str) -> str:
    p = p.replace("\\", "/")
    low = p.lower()
    pre = "c:/git_work/callwarden/"
    return p[len(pre):] if low.startswith(pre) else p


def main() -> int:
    checks: dict = {}
    head = git("rev-parse", "HEAD")
    tree = git("rev-parse", "HEAD^{tree}")

    g = ro(GRAPH)
    snaps = list(g.execute("SELECT snapshot_id, repo_id, commit_sha, tree_sha FROM snapshots"))
    counts = {}
    for name, sql in [
        ("paths", "SELECT COUNT(*) FROM paths"),
        ("snapshot_entries", "SELECT COUNT(*) FROM snapshot_entries"),
        ("overlay_entries", "SELECT COUNT(*) FROM overlay_entries"),
        ("blob_parses_ok", "SELECT COUNT(*) FROM blob_parses WHERE status='ok'"),
        ("blob_symbols", "SELECT COUNT(*) FROM blob_symbols"),
        ("blob_raw_calls", "SELECT COUNT(*) FROM blob_raw_calls"),
        ("fts_rows", "SELECT COUNT(*) FROM blob_symbols_fts"),
        ("resolved_edges", "SELECT COUNT(*) FROM resolved_edges"),
        ("h_file_versions", "SELECT COUNT(*) FROM file_versions"),
    ]:
        counts[name] = g.execute(sql).fetchone()[0]
    gpaths = {norm(r[0]) for r in g.execute(
        "SELECT p.rel_path FROM snapshot_entries se JOIN paths p ON p.path_id = se.path_id "
        "UNION SELECT p.rel_path FROM overlay_entries oe JOIN paths p ON p.path_id = oe.path_id")}
    g_symbols_by_parse = dict(g.execute(
        "SELECT status, COUNT(*) FROM blob_parses GROUP BY status"))
    g.close()

    # F1 修复（reviewer finding）：校验基线固定为 snapshot 自身的 commit_sha，
    # 不再用当前 HEAD —— K 层 snapshot 按 commit 内容寻址，HEAD 前移（提交证据）不应
    # 让已通过的判据失效；HEAD 漂移仅作信息项输出。
    if len(snaps) != 1:
        print(json.dumps({"all_pass": False,
                          "error": f"snapshots 行数={len(snaps)}，须恰好 1 行"}, ensure_ascii=False))
        return 1
    baseline = snaps[0][2]
    baseline_tree = snaps[0][3]
    commit_exists = subprocess.run(["git", "-C", ROOT, "cat-file", "-e", f"{baseline}^{{commit}}"],
                                   capture_output=True).returncode == 0
    resolved_tree = git("rev-parse", f"{baseline}^{{tree}}") if commit_exists else ""

    baseline_tracked = git("ls-tree", "-r", "--name-only", baseline).splitlines() if commit_exists else []
    tpaths = {norm(p) for p in baseline_tracked
              if os.path.splitext(p)[1].lower() in SUPPORTED}
    head_all = {norm(p) for p in git("ls-tree", "-r", "--name-only", "HEAD").splitlines()}
    head_supported = {p for p in head_all if os.path.splitext(p)[1].lower() in SUPPORTED}
    untracked = {norm(line[3:].strip().strip('"')) for line in
                 git("status", "--porcelain").splitlines() if line.startswith("??")}
    missing = sorted(tpaths - gpaths)
    extra = sorted(gpaths - tpaths)

    # A1：真实 SHA（基线 = snapshot commit_sha，tree 用该 commit 反查）
    a1_ok = (bool(re.fullmatch(r"[0-9a-f]{40}", baseline)) and commit_exists
             and resolved_tree == baseline_tree)
    checks["A1_real_commit_sha"] = {
        "pass": a1_ok,
        "snapshots": snaps,
        "baseline_commit": baseline, "baseline_tree_resolved": resolved_tree,
        "commit_exists": commit_exists,
        "literal_head_absent": baseline != "HEAD",
        "info": {"current_head": head, "current_head_tree": tree,
                 "head_matches_baseline": head == baseline,
                 "note": "基线=snapshot commit；HEAD 漂移为信息项（提交证据所致），不影响判据"},
    }

    # A2：文件集合（对照 baseline commit 的 tree；extra 需可归因为「基线后新增/未提交」）
    missing_attributed = all(("/bin/" in p or p.startswith("bin/")) for p in missing)
    extra_attributed = all(p in head_all or p in untracked for p in extra)
    missing_ratio = round(len(missing) / max(1, len(tpaths)), 4)
    checks["A2_file_set"] = {
        "pass": missing_attributed and extra_attributed and missing_ratio <= 0.01,
        "baseline_commit": baseline,
        "tracked_supported": len(tpaths), "graph_paths": len(gpaths),
        "git_minus_graph": missing, "graph_minus_git": extra,
        "git_minus_graph_ratio": missing_ratio,
        "missing_all_under_bin_baseline": missing_attributed,
        "extra_all_added_after_baseline_or_untracked": extra_attributed,
        "info": {"head_supported": len(head_supported),
                 "head_drift_vs_baseline": sorted(head_supported - tpaths)},
    }

    # A3：migration.compare（daemon 只读 RPC）
    proc = subprocess.run(
        [sys.executable, os.path.join(ROOT, "cw.py"), "graph-model", "migration", "compare",
         "--legacy", LEGACY, "--graph", GRAPH, "--governance", GOVERNANCE, "--json"],
        cwd=ROOT, capture_output=True, text=True, encoding="utf-8", errors="replace")
    try:
        cmp = json.loads(proc.stdout)
    except json.JSONDecodeError:
        cmp = {"parse_error": proc.stdout[-500:], "stderr": proc.stderr[-500:]}
    repo1 = next((r for r in cmp.get("repos", []) if r.get("repo_id") == 1), None)
    checks["A3_symbol_deviation"] = {
        "pass": bool(cmp.get("within_tolerance")) and repo1 is not None
                and repo1.get("status") == "within_tolerance",
        "tolerance": cmp.get("tolerance"),
        "repo1": repo1,
        "exceeded_count": cmp.get("exceeded_count"),
        "cli_rc": proc.returncode,
    }

    # A4：FTS 同步
    checks["A4_fts_sync"] = {
        "pass": counts["fts_rows"] == counts["blob_symbols"],
        "fts_rows": counts["fts_rows"], "blob_symbols": counts["blob_symbols"],
    }

    # A5：备份可用
    backup_ok = os.path.exists(BACKUP) and sha256(BACKUP) == BACKUP_SHA256
    checks["A5_backup_rollback"] = {"pass": backup_ok, "backup": BACKUP,
                                    "sha256": BACKUP_SHA256 if backup_ok else None}

    # 附：legacy codegraph 面零写入（文件级哈希会因任务库共用而变动，故按 codegraph 计数与 last_parsed 判定）
    l = ro(LEGACY)
    live = l.execute("SELECT COUNT(*) FROM file_instances WHERE workspace_id=1 AND status!='archived'").fetchone()[0]
    sym = l.execute("SELECT COUNT(*) FROM symbols s JOIN file_instances fi ON fi.id=s.file_instance_id "
                    "WHERE fi.workspace_id=1 AND fi.status!='archived'").fetchone()[0]
    last_parsed = l.execute("SELECT MAX(last_parsed) FROM file_instances WHERE workspace_id=1").fetchone()[0]
    l.close()
    checks["B_legacy_codegraph_untouched"] = {
        "pass": live == LEGACY_LIVE_BASELINE and sym == LEGACY_SYMBOLS_BASELINE
                and last_parsed == LEGACY_LAST_PARSED_BASELINE,
        "live": live, "symbols": sym, "last_parsed_max": last_parsed,
        "baseline": {"live": LEGACY_LIVE_BASELINE, "symbols": LEGACY_SYMBOLS_BASELINE,
                     "last_parsed_max": LEGACY_LAST_PARSED_BASELINE},
    }
    checks["graph_counts"] = counts
    checks["parse_status_dist"] = g_symbols_by_parse

    all_pass = all(v["pass"] for k, v in checks.items() if isinstance(v, dict) and "pass" in v)
    print(json.dumps({"all_pass": all_pass, "checks": checks}, ensure_ascii=False, indent=1))
    return 0 if all_pass else 1


if __name__ == "__main__":
    sys.exit(main())
