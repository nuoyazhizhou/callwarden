#!/usr/bin/env python3
"""AC-B5a 验收取证：从 junit 原件脚本生成 nodeid 逐名完成表与集合差集（禁止手写）。"""
import hashlib
import sys
import xml.etree.ElementTree as ET
from pathlib import Path

EV = Path(sys.argv[1])
collected = [l.strip() for l in (EV / "nodeids/collected.txt").read_text(encoding="utf-8").splitlines() if l.strip()]
junits = sorted((EV / "junit").glob("junit-AC-B5a-*.xml"))
results = {}
per_file = {}
for jf in junits:
    root = ET.parse(jf).getroot()
    suite = {
        "file": jf.name,
        "sha256": hashlib.sha256(jf.read_bytes()).hexdigest(),
        "tests": int(root.get("tests", "0")),
        "failures": int(root.get("failures", "0")),
        "errors": int(root.get("errors", "0")),
        "skipped": int(root.get("skipped", "0")),
        "cases": [],
    }
    for tc in root.iter("testcase"):
        nid = tc.get("name")
        outcome = "passed"
        for ch in tc:
            if ch.tag == "failure":
                outcome = "failed"
            elif ch.tag == "error":
                outcome = "error"
            elif ch.tag == "skipped":
                outcome = "skipped"
        suite["cases"].append((nid, outcome))
        prev = results.get(nid)
        if prev is not None and prev != outcome:
            raise SystemExit(f"CONFLICT nodeid {nid}: {prev} vs {outcome}")
        results[nid] = outcome
    per_file[jf.name] = suite

lines = ["## 必需 nodeid 逐名完成表（脚本从 junit 原件生成）", "", "| nodeid | outcome |", "|---|---|"]
for nid in collected:
    lines.append(f"| `{nid}` | {results.get(nid, 'missing')} |")
lines += ["", "## 集合核对（脚本生成）", ""]
lines.append(f"- collected={len(collected)} executed_union={len(results)}")
lines.append(f"- missing={sorted(set(collected) - set(results))}")
lines.append(f"- extra={sorted(set(results) - set(collected))}")
lines.append(f"- zero_hits={sorted(n for n in collected if n not in results)}")
lines.append(f"- skipped_or_failed={sorted(n for n, o in results.items() if o != 'passed')}")
lines += ["", "## junit 原件摘要", ""]
for name, s in per_file.items():
    lines.append(f"- `{name}` sha256={s['sha256']} tests={s['tests']} failures={s['failures']} errors={s['errors']} skipped={s['skipped']}")
    for nid, outcome in s["cases"]:
        lines.append(f"  - `{nid}` -> {outcome}")
(EV / "nodeids/completion_table.md").write_text("\n".join(lines) + "\n", encoding="utf-8")
print("\n".join(lines))
missing = set(collected) - set(results)
extra = set(results) - set(collected)
bad = [n for n, o in results.items() if o != "passed"]
raise SystemExit(0 if not (missing or extra or bad) else 1)
