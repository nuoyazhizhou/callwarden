# -*- coding: utf-8 -*-
"""Generate per-AC required nodeid tables from the script-produced nodeid dumps."""
import io, os

R = r"C:/git_work/callwarden/evidence/T-1795947804163-364dfa60/reports"

def load(name):
    rows = []
    with io.open(f"{R}/nodeids-{name}.txt", encoding="utf-8") as f:
        for line in f:
            nid, o = line.rstrip("\n").split("\t")
            rows.append((nid, o))
    return rows

core = load("core")
f4 = load("f4")

def dump(fname, rows, title):
    with io.open(f"{R}/{fname}", "w", encoding="utf-8") as f:
        f.write(f"# {title}（脚本生成自 junit 解析产物）\n\n| nodeid | outcome |\n|---|---|\n")
        for nid, o in rows:
            f.write(f"| `{nid}` | {o} |\n")
    return len(rows)

ac1 = [(n, o) for n, o in core if "::test_f4_" in n]
ac2 = [(n, o) for n, o in core
       if "test_daemon_autostart_windows" in n and "::test_f4_" not in n]
ac3 = [(n, o) for n, o in core if n.startswith("tests.test_daemon_autostart.")]
ac4 = [(n, o) for n, o in core
       if n.endswith("::test_refresh_script_broker_and_logpath_wiring")]

assert len(ac1) == 39 and len(ac2) == 18 and len(ac3) == 31 and len(ac4) == 1, \
    (len(ac1), len(ac2), len(ac3), len(ac4))
assert all(o == "passed" for _, o in ac1 + ac2 + ac3 + ac4)
assert len(f4) == 39 and all(o == "passed" for _, o in f4)

print("AC-1:", dump("required-AC-1.md", ac1, "AC-1 required（39 条 F-4 边界矩阵，core 批）"))
print("AC-2:", dump("required-AC-2.md", ac2, "AC-2 required（18 条既有 windows 用例，core 批）"))
print("AC-3:", dump("required-AC-3.md", ac3, "AC-3 required（31 条 test_daemon_autostart.py，core 批）"))
print("AC-4:", dump("required-AC-4.md", ac4, "AC-4 required（wiring 用例，core 批）"))
print("AC-1(f4批):", dump("required-AC-1-f4batch.md", f4, "AC-1 required（-k f4 专项批交叉验证）"))
