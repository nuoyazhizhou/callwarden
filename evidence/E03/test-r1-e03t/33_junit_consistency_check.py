# -*- coding: utf-8 -*-
"""E03-T junit 一致性核验（树外双跑 + collect 三方对账；E01-T 教训核对 classname）。"""
from __future__ import annotations

import hashlib
import json
import shutil
import xml.etree.ElementTree as ET
from datetime import datetime, timezone
from pathlib import Path

CAND = Path(r"C:/Users/wanpi/cw-build/e03t-T-1798498670419-0b603cdc/callwarden")
EV = Path(r"C:/git_work/callwarden/evidence/E03/test-r1-e03t")
TMP = Path(r"C:/git_work/callwarden/.sandbox-tmp")
RUNS = [
    (TMP / "e03t-exec-r1-junit.xml", EV / "30_junit.xml"),
    (TMP / "e03t-exec-r1-junit-r2.xml", EV / "31_junit-r2.xml"),
]
TARGET_FILE = "tests/test_task_entry_query.py"


def sha256_file(p: Path) -> str:
    return hashlib.sha256(p.read_bytes()).hexdigest()


def parse_junit(p: Path):
    root = ET.parse(p).getroot()
    suite = root if root.tag == "testsuite" else root.find("testsuite")
    cases = []
    for tc in suite.iter("testcase"):
        cases.append({
            "classname": tc.get("classname"),
            "name": tc.get("name"),
            "file": tc.get("file"),
            "failed": tc.find("failure") is not None,
            "error": tc.find("error") is not None,
            "skipped": tc.find("skipped") is not None,
        })
    return {
        "tests": int(suite.get("tests")),
        "failures": int(suite.get("failures")),
        "errors": int(suite.get("errors")),
        "skipped": int(suite.get("skipped")),
        "cases": cases,
    }


def main() -> int:
    EV.mkdir(parents=True, exist_ok=True)
    parsed = []
    for src, dst in RUNS:
        shutil.copyfile(src, dst)
        parsed.append(parse_junit(dst))
    a, b = parsed
    keys = ("tests", "failures", "errors", "skipped")
    counters_equal = all(a[k] == b[k] for k in keys)
    names_a = sorted((c["classname"], c["name"]) for c in a["cases"])
    names_b = sorted((c["classname"], c["name"]) for c in b["cases"])
    names_equal = names_a == names_b
    none_failed = (a["failures"] == 0 and a["errors"] == 0 and a["skipped"] == 0
                   and b["failures"] == 0 and b["errors"] == 0 and b["skipped"] == 0)
    query_classnames = sorted({c["classname"] for c in a["cases"]
                               if c["name"].startswith(("test_q0", "test_ast_", "test_runtime_", "test_no_", "test_consumed_"))})
    classname_ok = query_classnames == ["tests.test_task_entry_query"]
    collect_lines = [ln.strip() for ln in (EV / "32_collect_only.txt").read_text(
        encoding="utf-8").splitlines() if ln.strip().startswith("tests/")] if (EV / "32_collect_only.txt").exists() else []
    report = {
        "schema": "e03t-junit-consistency/v1",
        "generated_at_utc": datetime.now(timezone.utc).isoformat(),
        "runs": [{"junitxml_tree_external": str(src), "archived": str(dst),
                  "sha256": sha256_file(dst), "stats": {k: p[k] for k in keys}}
                 for (src, dst), p in zip(RUNS, parsed)],
        "counters_equal": counters_equal,
        "nodeid_sets_equal": names_equal,
        "both_runs_all_passed": none_failed,
        "query_file_classnames": query_classnames,
        "classname_matches_tests_dot_dotted_path": classname_ok,
        "collect_only_lines": len(collect_lines),
        "collect_equals_run": (len(collect_lines) == a["tests"] == 11),
        "case_names": [n for _, n in names_a],
    }
    out = EV / "33_junit_consistency.json"
    out.write_text(json.dumps(report, ensure_ascii=False, indent=1) + "\n",
                   encoding="utf-8")
    print(json.dumps({k: report[k] for k in (
        "counters_equal", "nodeid_sets_equal", "both_runs_all_passed",
        "classname_matches_tests_dot_dotted_path", "collect_equals_run",
        "case_names")}, ensure_ascii=False))
    ok = (counters_equal and names_equal and none_failed and classname_ok
          and report["collect_equals_run"])
    return 0 if ok else 1


if __name__ == "__main__":
    raise SystemExit(main())
