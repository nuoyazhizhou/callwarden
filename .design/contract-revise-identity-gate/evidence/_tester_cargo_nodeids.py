"""从 tester-cargo-task-collab.log 提取 cargo 测试完成表（脚本生成，不手写）。

输出：tester-cargo-nodeids.txt（每行 `<test-path> <status>`）+ 统计摘要。
"""
import re
import sys

LOG = r"C:/git_work/callwarden/.design/contract-revise-identity-gate/evidence/tester-cargo-task-collab.log"
OUT = r"C:/git_work/callwarden/.design/contract-revise-identity-gate/evidence/tester-cargo-nodeids.txt"

pat = re.compile(r"^test (\S+) \.\.\. (\S+)$")
rows = []
with open(LOG, encoding="utf-8", errors="replace") as f:
    for line in f:
        m = pat.match(line.strip())
        if m:
            rows.append((m.group(1), m.group(2)))

passed = [r for r in rows if r[1] == "ok"]
failed = [r for r in rows if r[1] == "FAILED"]
ignored = [r for r in rows if r[1] == "ignored"]
other = [r for r in rows if r[1] not in ("ok", "FAILED", "ignored")]

lines = [f"{name} {status}" for name, status in rows]
with open(OUT, "w", encoding="utf-8") as f:
    f.write("\n".join(lines) + "\n")

print(f"total completed rows: {len(rows)}")
print(f"passed(ok): {len(passed)}")
print(f"FAILED: {len(failed)}")
print(f"ignored: {len(ignored)}")
print(f"other status: {len(other)}: {other[:5]}")
gate = [r for r in rows if "identity_policy_slot_gate" in r[0]]
print("gate test:", gate)
