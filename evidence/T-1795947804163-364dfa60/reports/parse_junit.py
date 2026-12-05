# -*- coding: utf-8 -*-
"""Parse junit XML into per-AC nodeid completion tables and stats.

Generated artifacts only -- nodeid tables are produced by this script, never
hand-written (test-cw hard rule).
"""
import xml.etree.ElementTree as ET
import sys, json

REPORTS = r"C:/git_work/callwarden/evidence/T-1795947804163-364dfa60/reports"

def nodeid(tc):
    return f'{tc.get("classname")}::{tc.get("name")}'

def outcome(tc):
    o = "passed"
    for ch in tc:
        if ch.tag == "failure":
            o = "failed"
        elif ch.tag == "error":
            o = "error"
        elif ch.tag == "skipped":
            o = "xfail" if (ch.get("type") or "").startswith("pytest.xfail") else "skipped"
    return o

def parse(path):
    root = ET.parse(path).getroot()
    suite = root if root.tag == "testsuite" else root.find("testsuite")
    rows = []
    for tc in root.iter("testcase"):
        rows.append((nodeid(tc), outcome(tc)))
    stats = {
        "collected": len(rows),
        "passed": sum(1 for _, o in rows if o == "passed"),
        "failed": sum(1 for _, o in rows if o == "failed"),
        "error": sum(1 for _, o in rows if o == "error"),
        "skipped": sum(1 for _, o in rows if o == "skipped"),
        "xfail": sum(1 for _, o in rows if o == "xfail"),
        "suite_errors": int(suite.get("errors") or 0),
        "suite_failures": int(suite.get("failures") or 0),
        "suite_skipped": int(suite.get("skipped") or 0),
        "suite_tests": int(suite.get("tests") or 0),
        "time": suite.get("time"),
    }
    return stats, rows

def table(rows):
    return "\n".join(f"| `{nid}` | {o} |" for nid, o in rows)

if __name__ == "__main__":
    out = {}
    for name in ("core", "f4", "smoke"):
        stats, rows = parse(f"{REPORTS}/junit-{name}.xml")
        out[name] = stats
        with open(f"{REPORTS}/nodeids-{name}.md", "w", encoding="utf-8") as f:
            f.write(f"# nodeid 完成表（junit-{name}.xml，脚本生成）\n\n"
                    f"| nodeid | outcome |\n|---|---|\n{table(rows)}\n")
        with open(f"{REPORTS}/nodeids-{name}.txt", "w", encoding="utf-8") as f:
            for nid, o in rows:
                f.write(f"{nid}\t{o}\n")
    print(json.dumps(out, ensure_ascii=False, indent=1))
