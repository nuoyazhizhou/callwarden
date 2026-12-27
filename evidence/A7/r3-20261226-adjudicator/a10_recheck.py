"""A7 Adjudicator independent recheck (r3) — own parser, own expectations.

Parses docs/architecture.md main category table independently and compares
row-by-row against cli/categories.py COMMAND_CATEGORIES (loaded by path, the
only expectation source), then simulates the seven negative mutation classes
in memory and asserts each is rejected by the per-name binding logic.
Read-only: candidate tree untouched.
"""

import importlib.util
import json
import re
import sys
from pathlib import Path

CAND = Path(r"C:/git_work/cw-a7-iso/callwarden")
DOC = CAND / "docs/architecture.md"
EV = Path(r"C:/git_work/callwarden/evidence/A7/r3-20261226-adjudicator")

spec = importlib.util.spec_from_file_location("cli_categories", CAND / "cli/categories.py")
mod = importlib.util.module_from_spec(spec)
sys.modules["cli_categories"] = mod
spec.loader.exec_module(mod)
EXPECT = mod.COMMAND_CATEGORIES  # list of CommandCategory: key/title/cli_only/commands
EXPECT = [{"title": e.title, "cli": len(e.commands)} for e in EXPECT]

text = DOC.read_text(encoding="utf-8")

# --- independent parse of the main category table (## 21 主分类设计 section) ---
sec = text.split("### 21 主分类设计", 1)[1].split("\n##", 1)[0]
rows = []
for line in sec.splitlines():
    m = re.match(r"^\|\s*(\d+)\s*\|\s*(.+?)\s*\|\s*(\d+)\s*\|\s*([\d—–-]+)\s*\|", line)
    if m:
        mcp_raw = m.group(4).strip()
        rows.append({"no": int(m.group(1)), "title": m.group(2).strip(),
                     "cli": int(m.group(3)),
                     "mcp": int(mcp_raw) if mcp_raw.isdigit() else None})
declared_cli_total = int(re.search(r"把\s*(\d+)\s*个顶层 CLI 命令", text).group(1))

results = {}
results["expectation_categories"] = len(EXPECT)
results["table_rows"] = len(rows)
results["declared_cli_total"] = declared_cli_total

# per-name binding: titles (annotation stripped) must equal COMMAND_CATEGORIES titles in order
def norm(t):
    t = re.sub(r"（CLI 独有）", "", t)
    t = re.sub(r"\*\*", "", t)
    return t.strip()

exp_titles = [norm(e["title"]) for e in EXPECT]
doc_titles = [norm(r["title"]) for r in rows]
results["titles_match_in_order"] = exp_titles == doc_titles
results["cli_counts_match"] = [r["cli"] for r in rows] == [e["cli"] for e in EXPECT]
results["cli_sum"] = sum(r["cli"] for r in rows)
results["mcp_sum"] = sum(r["mcp"] for r in rows if r["mcp"] is not None)
results["workspace_database"] = rows[0]["cli"]  # row 1 = workspace_database
results["identity"] = rows[16]["cli"]  # row 17 = identity

# positive anchor
anchor_ok = (
    results["titles_match_in_order"]
    and results["cli_counts_match"]
    and results["cli_sum"] == declared_cli_total == sum(e["cli"] for e in EXPECT)
    and results["workspace_database"] == 7
    and results["identity"] == 2
)
results["positive_anchor_passed"] = anchor_ok

# --- negative mutation classes (in-memory) ---
def per_name_reject(rows_mut):
    """The gate's core: per-name binding against COMMAND_CATEGORIES."""
    titles = [norm(r["title"]) for r in rows_mut]
    if titles != exp_titles:
        return True, "逐名≠COMMAND_CATEGORIES"
    if len(rows_mut) != len(EXPECT):
        return True, "行数≠21"
    if len(set(titles)) != len(titles):
        return True, "重复"
    if [r["cli"] for r in rows_mut] != [e["cli"] for e in EXPECT]:
        return True, "逐行 CLI 数≠COMMAND_CATEGORIES"
    if any(not isinstance(r["cli"], int) or r["cli"] < 0 for r in rows_mut):
        return True, "非数字"
    cli_sum = sum(r["cli"] for r in rows_mut)
    if cli_sum != declared_cli_total or cli_sum != sum(e["cli"] for e in EXPECT):
        return True, "三方不一致"
    return False, ""

m1 = rows[:]; m1[0] = dict(m1[0], cli=m1[0]["cli"] + 1); m1[1] = dict(m1[1], cli=m1[1]["cli"] - 1)
m2 = rows[:-1]
m3 = rows[:]; m3[-1] = dict(m3[0])
m4 = rows[:]; m4[0] = dict(m4[0], title="NoSuchCategory")
m5 = rows[:]; m5[0] = dict(m5[0], cli=m5[0]["cli"] - 1)  # declaration mutation: sum 86
m6 = rows[:-1]  # non-numeric cell makes the row unparseable → 20 rows
m6b = rows[:]; m6b[0] = dict(m6b[0]); m6b[0]["cli"] = "未知"  # non-numeric cli cell
m7 = rows[:]; m7[0] = dict(m7[0], cli=6); m7[16] = dict(m7[16], cli=1)  # historical 85 table

neg = {}
for name, mut in [("M1_same_total_wrong_row", m1), ("M2_missing_row", m2),
                  ("M3_duplicate", m3), ("M4_unknown_category", m4),
                  ("M5_declaration_mutation", m5), ("M6_non_numeric_cell", m6),
                  ("M6b_non_numeric_cli", m6b),
                  ("M7_historical_85_table", m7)]:
    rejected, why = per_name_reject(mut)
    neg[name] = {"rejected": rejected, "why": why}
results["negative"] = neg
results["m1_keeps_cli_sum_87"] = sum(r["cli"] for r in m1) == 87  # same-total mutation stays 87

(EV / "a10_recheck.json").write_text(json.dumps(results, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
print(json.dumps({k: v for k, v in results.items() if k != "negative"}, ensure_ascii=False))
print("NEGATIVE:", json.dumps(neg, ensure_ascii=False))
ok = anchor_ok and all(v["rejected"] for v in neg.values())
print("VERDICT:", "OK" if ok else "FAIL")
sys.exit(0 if ok else 1)
