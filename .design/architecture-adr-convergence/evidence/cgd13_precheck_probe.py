#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""G-D1-3 precheck 只读探针（T-1796779655930-cb5fc214 / S-1796779655956-ccea2174）。

三源基数 + 同口径集合差 + legacy 新鲜度 + runtime 构建时间：
- `~/.callwarden/graph.db`（K 层，mode=ro + query_only）
- `~/.callwarden/callwarden.db`（legacy 权威，mode=ro + query_only，零写入）
- `git ls-tree -r HEAD`（16 语言扩展名集合）

输出：单份 JSON 到 stdout，供 evidence/cgd13-precheck.md 引用。
"""
from __future__ import annotations

import datetime
import hashlib
import json
import os
import sqlite3
import subprocess
import sys

HOME = os.path.expanduser("~")
GRAPH = os.path.join(HOME, ".callwarden", "graph.db")
LEGACY = os.path.join(HOME, ".callwarden", "callwarden.db")
RUNTIME_EXE = os.path.join(HOME, ".callwarden", "runtime", "current", "cw-daemon.exe")
ROOT = r"c:\git_work\callwarden"
WS_ID = 1

# 与 rust_ext/src/daemon/replicator.rs::detect_language_from_path 的 16 语言扩展名表逐项一致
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


def ext_lower(p: str) -> str:
    return os.path.splitext(p)[1].lower()


def norm_rel(p: str) -> str:
    """统一 rel_path 口径：反斜杠转正斜杠，剥离 workspace 绝对前缀，保留原始大小写。"""
    p = p.replace("\\", "/")
    low = p.lower()
    for pre in ("c:/git_work/callwarden/", "c:/git_work/callwarden"):
        if low.startswith(pre):
            return p[len(pre):].lstrip("/")
    return p


def is_utf8_name(p: str) -> bool:
    try:
        p.encode("utf-8")
        return True
    except UnicodeEncodeError:
        return False


def git(*args: str) -> str:
    return subprocess.run(["git", "-C", ROOT, *args], capture_output=True, text=True,
                          encoding="utf-8", errors="replace").stdout.strip()


def graph_facts(out: dict) -> dict:
    g = ro(GRAPH)
    tables = [r[0] for r in g.execute(
        "SELECT name FROM sqlite_master WHERE type='table' ORDER BY name")]
    out["graph"] = {
        "size_mb": round(os.path.getsize(GRAPH) / 1048576, 1),
        "sha256": sha256(GRAPH),
        "table_count": len(tables),
        "tables": tables,
        "fts_tables": [t for t in tables if "fts" in t.lower()],
        "has_file_instance_map": "file_instance_map" in tables,
    }
    out["graph"]["snapshots"] = [dict(zip(
        ("snapshot_id", "repo_id", "commit_sha", "tree_sha", "created_at"), r)) for r in g.execute(
        "SELECT snapshot_id, repo_id, commit_sha, tree_sha, created_at FROM snapshots "
        "ORDER BY snapshot_id")]
    counts = {}
    for name, sql in [
        ("paths", "SELECT COUNT(*) FROM paths"),
        ("snapshot_entries", "SELECT COUNT(*) FROM snapshot_entries"),
        ("overlay_entries", "SELECT COUNT(*) FROM overlay_entries"),
        ("blob_parses_ok", "SELECT COUNT(*) FROM blob_parses WHERE status='ok'"),
        ("blob_parses_all", "SELECT COUNT(*) FROM blob_parses"),
        ("blob_symbols", "SELECT COUNT(*) FROM blob_symbols"),
        ("blob_raw_calls", "SELECT COUNT(*) FROM blob_raw_calls"),
        ("resolved_edges", "SELECT COUNT(*) FROM resolved_edges"),
        ("h_file_versions", "SELECT COUNT(*) FROM file_versions"),
        ("fts_rows", "SELECT COUNT(*) FROM blob_symbols_fts"),
    ]:
        try:
            counts[name] = g.execute(sql).fetchone()[0]
        except sqlite3.Error as exc:  # 缺表时如实记录，不吞错
            counts[name] = f"ERR: {type(exc).__name__}: {exc}"
    out["graph"]["counts"] = counts
    path_set = set()
    for (rel,) in g.execute(
            "SELECT p.rel_path FROM snapshot_entries se JOIN paths p ON p.path_id = se.path_id "
            "UNION SELECT p.rel_path FROM overlay_entries oe JOIN paths p ON p.path_id = oe.path_id"):
        path_set.add(norm_rel(rel))
    out["graph"]["path_set_size"] = len(path_set)
    out["_graph_paths"] = path_set
    g.close()
    return out


def legacy_facts(out: dict) -> dict:
    l = ro(LEGACY)
    out["legacy"] = {"size_mb": round(os.path.getsize(LEGACY) / 1048576, 1),
                     "sha256_prefix": sha256(LEGACY)[:16]}
    status = {}
    for st, cnt in l.execute(
            "SELECT status, COUNT(*) FROM file_instances WHERE workspace_id=? GROUP BY status", (WS_ID,)):
        status[st] = cnt
    out["legacy"]["status_dist"] = status
    mx = l.execute(
        "SELECT MAX(last_parsed), MIN(last_parsed) FROM file_instances WHERE workspace_id=?",
        (WS_ID,)).fetchone()
    out["legacy"]["last_parsed"] = {
        "max": mx[0],
        "max_iso": datetime.datetime.fromtimestamp(mx[0]).strftime("%Y-%m-%d %H:%M:%S") if mx[0] else None,
        "min": mx[1],
    }
    rows = l.execute(
        "SELECT id, rel_path, abs_path, mtime, status FROM file_instances WHERE workspace_id=?",
        (WS_ID,)).fetchall()
    live = [r for r in rows if r[4] != "archived"]
    abs_rows = [r for r in live if r[1].replace("\\", "/").lower().startswith("c:/")]
    rel_paths = [norm_rel(r[1]) for r in live]
    dup = len(rel_paths) - len(set(rel_paths))
    sup = [r for r in live if ext_lower(norm_rel(r[1])) in SUPPORTED]
    out["legacy"]["live"] = len(live)
    out["legacy"]["abs_prefixed_rows"] = len(abs_rows)
    out["legacy"]["duplicate_rel_paths"] = dup
    out["legacy"]["supported_live"] = len(sup)
    out["legacy"]["unsupported_ext_dist"] = {}
    for r in live:
        e = ext_lower(norm_rel(r[1])) or "(noext)"
        if e not in SUPPORTED:
            out["legacy"]["unsupported_ext_dist"][e] = \
                out["legacy"]["unsupported_ext_dist"].get(e, 0) + 1
    sym_by_fid = {fid: c for fid, c in l.execute(
        "SELECT s.file_instance_id, COUNT(*) FROM symbols s JOIN file_instances fi "
        "ON fi.id = s.file_instance_id WHERE fi.workspace_id=? AND fi.status != 'archived' "
        "GROUP BY s.file_instance_id", (WS_ID,))}
    out["legacy"]["symbols_live"] = sum(sym_by_fid.values())
    out["_legacy_sym"] = {}
    same = diff = 0
    for fid, rel, absp, mt, st in live:
        out["_legacy_sym"][norm_rel(rel)] = sym_by_fid.get(fid, 0)
        fp = absp if absp and os.path.isabs(absp) else os.path.join(ROOT, rel)
        if os.path.exists(fp) and mt is not None and abs(os.path.getmtime(fp) - float(mt)) < 1.5:
            same += 1
        else:
            diff += 1
    out["legacy"]["mtime_fresh"] = same
    out["legacy"]["mtime_stale_or_missing"] = diff
    out["_legacy_paths"] = {norm_rel(r[1]) for r in live}
    l.close()
    return out


def git_facts(out: dict) -> dict:
    tracked = git("ls-tree", "-r", "--name-only", "HEAD").splitlines()
    tracked = [p for p in tracked if is_utf8_name(p)]
    sup = {norm_rel(p) for p in tracked if ext_lower(p) in SUPPORTED}
    out["git"] = {
        "head_sha": git("rev-parse", "HEAD"),
        "head_tree": git("rev-parse", "HEAD^{tree}"),
        "head_sha_source_branch": "_".join(git("rev-parse", "--abbrev-ref", "HEAD").split()),
        "tracked_total": len(tracked),
        "tracked_supported": len(sup),
    }
    out["_git_paths"] = sup
    return out


def runtime_facts(out: dict) -> dict:
    if not os.path.exists(RUNTIME_EXE):
        out["runtime"] = {"exists": False, "path": RUNTIME_EXE}
        return out
    st = os.stat(RUNTIME_EXE)
    out["runtime"] = {
        "exists": True,
        "path": RUNTIME_EXE,
        "size_mb": round(st.st_size / 1048576, 1),
        "mtime": datetime.datetime.fromtimestamp(st.st_mtime).strftime("%Y-%m-%d %H:%M:%S"),
        "sha256": sha256(RUNTIME_EXE),
    }
    return out


def main() -> int:
    out: dict = {"generated_at": datetime.datetime.now().strftime("%Y-%m-%d %H:%M:%S"),
                 "workspace_id": WS_ID, "repo_root": ROOT}
    graph_facts(out)
    legacy_facts(out)
    git_facts(out)
    runtime_facts(out)

    gpaths = out.pop("_graph_paths")
    lpaths = out.pop("_legacy_paths")
    lsym = out.pop("_legacy_sym")
    tpaths = out.pop("_git_paths")

    out["same_universe"] = {
        "git_tracked_supported": len(tpaths),
        "graph_paths": len(gpaths),
        "legacy_live_supported": len([p for p in lpaths if ext_lower(p) in SUPPORTED]),
        "graph_minus_git": len(gpaths - tpaths),
        "git_minus_graph": len(tpaths - gpaths),
        "graph_minus_git_sample": sorted(gpaths - tpaths)[:10],
        "git_minus_graph_sample": sorted(tpaths - gpaths)[:10],
        "graph_missing_ratio": round(len(tpaths - gpaths) / max(1, len(tpaths)), 4),
        "legacy_symbols_on_git_subset": sum(lsym.get(p, 0) for p in tpaths),
    }
    out["conclusion"] = {
        "coverage_files_graph_over_git": round(len(gpaths & tpaths) / max(1, len(tpaths)), 4),
        "snapshot_commit_is_literal_head": any(
            s.get("commit_sha") == "HEAD" for s in out["graph"]["snapshots"]),
        "note": "同口径分母 = git tracked ∩ 16 语言；legacy 侧含绝对路径前缀行与已删除文件，仅作披露",
    }
    print(json.dumps(out, ensure_ascii=False, indent=1))
    return 0


if __name__ == "__main__":
    sys.exit(main())
