#!/usr/bin/env python3
"""Parse cargo test output into nodeid completion table + stats (generated, not hand-written)."""
import re, sys, json

def parse(path):
    tests = []
    summary = {}
    with open(path, encoding="utf-8", errors="replace") as f:
        for line in f:
            m = re.match(r"^test (\S+) \.\.\. (\w+)", line)
            if m:
                tests.append({"nodeid": m.group(1), "status": m.group(2)})
                continue
            m = re.match(r"^test result: (\S+)\. (\d+) passed; (\d+) failed; (\d+) ignored; (\d+) measured; (\d+) filtered out; finished in ([\d.]+)s", line)
            if m:
                summary = {"result": m.group(1), "passed": int(m.group(2)), "failed": int(m.group(3)),
                           "ignored": int(m.group(4)), "measured": int(m.group(5)),
                           "filtered_out": int(m.group(6)), "seconds": float(m.group(7))}
    return tests, summary

v1_tests, v1_sum = parse(r"C:\git_work\callwarden\evidence\T-1795682155369-08477048\tester\v1-run-raw.txt")
v2_tests, v2_sum = parse(r"C:\git_work\callwarden\evidence\T-1795682155369-08477048\tester\v2-run-raw.txt")

# required set = all tests run in v2 (both modules) ; V1 test is a subset of fs_handlers module
required = {t["nodeid"]: t["status"] for t in v2_tests}
# merge v1 (same nodeid, must also be ok)
for t in v1_tests:
    if t["nodeid"] in required:
        required[t["nodeid"]] = "ok(v1+v2)" if t["status"] == "ok" and required[t["nodeid"]] == "ok" else f"v1={t['status']},v2={required[t['nodeid']]}"
    else:
        required[t["nodeid"]] = t["status"]

by_mod = {}
for n, s in sorted(required.items()):
    mod = "daemon::fs_handlers" if "fs_handlers" in n else ("daemon::build_journal" if "build_journal" in n else "other")
    by_mod.setdefault(mod, []).append((n, s))

lines = []
lines.append("## 必需 nodeid 完成表（脚本生成 parse_cargo_output.py，非手工编辑）\n")
lines.append(f"- V1 run: {v1_sum}")
lines.append(f"- V2 run: {v2_sum}\n")
total = len(required)
n_ok = sum(1 for s in required.values() if s.startswith("ok"))
n_bad = total - n_ok
lines.append(f"- required 集合计: {total}（其中 ok: {n_ok}, 非 ok: {n_bad}）\n")
for mod, items in by_mod.items():
    lines.append(f"### {mod}（{len(items)} 条）\n")
    lines.append("| # | nodeid | 状态 |")
    lines.append("|---|---|---|")
    for i, (n, s) in enumerate(items, 1):
        lines.append(f"| {i} | `{n}` | {s} |")
    lines.append("")

# V3 arithmetic check
amdahl = 1 / (0.75 + 0.25 / 4)
s239 = 33.4983451 / 29.2292062
s2530 = 201.6907511 / 159.498924
lines.append("## V3 算术复核（脚本计算）\n")
lines.append(f"- Amdahl: 1/(0.75+0.25/4) = {amdahl:.6f} ≈ 1.23x（与 log 声称一致）")
lines.append(f"- 239 文件: 33.4983451/29.2292062 = {s239:.6f} ≈ 1.15x")
lines.append(f"- 2530 文件: 201.6907511/159.498924 = {s2530:.6f} ≈ 1.26x")
lines.append(f"- 2530/239 规模趋势: {s2530/s239:.4f}（随规模略升，方向与 log 描述一致）")

out = "\n".join(lines)
with open(r"C:\git_work\callwarden\evidence\T-1795682155369-08477048\tester\nodeid-table.md", "w", encoding="utf-8") as f:
    f.write(out)
print(out)
print("\nJSON_SUMMARY:", json.dumps({"v1": v1_sum, "v2": v2_sum, "required_total": total, "required_ok": n_ok}))
