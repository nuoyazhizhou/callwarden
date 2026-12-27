# -*- coding: utf-8 -*-
"""AC-A7 负例独立复核（验收工程师自写，scratch 内运行，候选树零写入）。

不依赖 Executor/Reviewer 结论：直接 import 候选树 tests/test_architecture_doc.py，
对 7 类内存变异逐一调用门禁入口，记录被哪条检查拦截（按断言消息归类）。
另做两项独立核算：① 自行解析文档 CLI 列 vs COMMAND_CATEGORIES 逐行比对；
② 文档 MCP 列与基线版（020d8a49 的 docs/architecture.md）逐行比对。
"""
import importlib.util
import json
import re
import sys

CAND = "C:/git_work/cw-a7-iso/callwarden"
BASELINE_DOC = "C:/git_work/cw-a7-scratch/tst_home/baseline_architecture.md"
OUT = "C:/git_work/callwarden/evidence/A7/r2-20261226-tester/a7_negative_recheck.json"

spec = importlib.util.spec_from_file_location(
    "tad", CAND + "/tests/test_architecture_doc.py"
)
tad = importlib.util.module_from_spec(spec)
sys.modules["tad"] = tad
spec.loader.exec_module(tad)

# --- 0) 正向锚点：真实文档必须通过 ---
real = tad._read_arch_doc()
expectation = tad._cli_category_expectation()
declared = tad._assert_doc_cli_category_counts_consistent(real)
pos_ok = declared == 87

# --- 1) 七类变异：各自被哪条检查拦截 ---
results = {}

def run_mut(label, fn, expect_msg_frag):
    try:
        fn()
        results[label] = {"rejected": False, "check": None, "msg": ""}
    except AssertionError as e:
        msg = str(e)
        hit = expect_msg_frag if expect_msg_frag in msg else None
        results[label] = {
            "rejected": True,
            "check": hit or "UNKNOWN",
            "msg": msg.splitlines()[0][:160],
        }
    except Exception as e:  # 非数字等解析层变异可能先抛解析断言
        results[label] = {
            "rejected": True,
            "check": "PARSE:" + type(e).__name__,
            "msg": str(e).splitlines()[0][:160],
        }

_, _, _, _, _, rows = tad._parse_mcp_tool_count_declarations(real)

# M1 同总数错行：row1 7→8, row2 13→12（总和仍 87）→ 检查4 每行 CLI 数
def m1():
    mrows = [list(r) for r in rows]
    mrows[0][2] = 8
    mrows[1][2] = 12
    tad._assert_doc_cli_category_counts_consistent(real, rows=[tuple(r) for r in mrows])
run_mut("M1_same_total_wrong_row", m1, "≠ COMMAND_CATEGORIES")

# M2 缺行：删末行（20≠21）→ 检查1 行数
def m2():
    tad._assert_doc_cli_category_counts_consistent(real, rows=rows[:-1])
run_mut("M2_missing_row", m2, "行数")

# M3 重复分类：末行替换为第 11 行 → 检查2 唯一性
def m3():
    drows = list(rows)
    drows[20] = rows[10]
    tad._assert_doc_cli_category_counts_consistent(real, rows=drows)
run_mut("M3_duplicate_category", m3, "重复")

# M4 未知分类：标题改为不存在的名字 → 检查2 键集合（不存在）
def m4():
    urows = list(rows)
    urows[10] = (rows[10][0], "NoSuchCategory", rows[10][2], rows[10][3])
    tad._assert_doc_cli_category_counts_consistent(real, rows=urows)
run_mut("M4_unknown_category", m4, "不存在")

# M5 声明突变：87→86（表格/代码仍 87）→ 检查6 三方一致
def m5():
    old = "Call Warden 把 87 个顶层 CLI 命令"
    tad._assert_doc_cli_category_counts_consistent(
        real.replace(old, "Call Warden 把 86 个顶层 CLI 命令", 1)
    )
run_mut("M5_declaration_mutation", m5, "三方不一致")

# M6 非数字单元格：CLI 列改文本 → 结构化解析失败（行数少 1）
_, table_lines = tad._category_table_lines(real)
cells1 = [c.strip() for c in table_lines[2].strip().strip("|").split("|")]
bad_row = "| " + " | ".join([cells1[0], cells1[1], "未知", cells1[3]]) + " |"
def m6():
    tad._assert_doc_cli_category_counts_consistent(real.replace(table_lines[2], bad_row, 1))
run_mut("M6_non_numeric_cell", m6, "数据行数")

# M7 历史 85 表：workspace_database 7→6、identity 2→1 → 检查4 每行（row1 先触发）
hist = real
for idx, old_count in ((0, 7), (16, 2)):
    line = table_lines[idx + 2]
    cells = [c.strip() for c in line.strip().strip("|").split("|")]
    new_line = "| " + " | ".join([cells[0], cells[1], str(old_count - 1), cells[3]]) + " |"
    hist = hist.replace(line, new_line, 1)
def m7():
    tad._assert_doc_cli_category_counts_consistent(hist)
run_mut("M7_historical_85_table", m7, "≠ COMMAND_CATEGORIES")

# M8 换皮反证：同总数错行变异下 MCP 门禁必须仍通过（证明 CLI 门禁非 MCP 换皮）
try:
    tad._assert_doc_mcp_tool_count_consistent(
        real.replace(table_lines[2],
                     "| " + " | ".join([cells1[0], cells1[1], "8", cells1[3]]) + " |", 1)
        .replace(table_lines[3],
                 "| " + " | ".join(
                     [c.strip() for c in table_lines[3].strip().strip("|").split("|")][:2]
                     + ["12"] + [c.strip() for c in table_lines[3].strip().strip("|").split("|")][3:]
                 ) + " |", 1)
    )
    mcp_gate_on_m1 = True
except AssertionError as e:
    mcp_gate_on_m1 = False

# --- 2) 独立核算①：自行解析文档 CLI 列 vs COMMAND_CATEGORIES ---
ROW_RE = re.compile(r"^\|\s*(\d+)\s*\|\s*(.+?)\s*\|\s*(\d+)\s*\|")
indep_rows = []
heading = tad._MAIN_CATEGORY_HEADING_RE.search(real)
section = real[heading.end():]
start = section.find("\n| #")
for line in section[start:].splitlines():
    if not line.lstrip().startswith("|"):
        if indep_rows:
            break
        continue
    m = ROW_RE.match(line)
    if m:
        indep_rows.append((int(m.group(1)), m.group(2).strip(), int(m.group(3))))
_CLI_ONLY_SUFFIX_RE = re.compile(r"（CLI 独有）\s*$")
def _norm(title):
    return _CLI_ONLY_SUFFIX_RE.sub("", title.strip()).strip().strip("*").strip()

by_title = {t: c for _, t, c in expectation}
indep_ok = (
    len(indep_rows) == 21
    and [_norm(r[1]) for r in indep_rows] == [t for _, t, _ in expectation]
    and all(r[2] == by_title[_norm(r[1])] for r in indep_rows)
)

# --- 3) 独立核算②：MCP 列与基线文档逐行比对 ---
def mcp_column(path):
    text = open(path, encoding="utf-8").read()
    h = tad._MAIN_CATEGORY_HEADING_RE.search(text)
    sec = text[h.end():]
    st = sec.find("\n| #")
    out = []
    for line in sec[st:].splitlines():
        if not line.lstrip().startswith("|"):
            if out:
                break
            continue
        cells = [c.strip() for c in line.strip().strip("|").split("|")]
        if len(cells) >= 4 and cells[0].isdigit():
            out.append((cells[0], cells[3]))
    return out

cur_mcp = mcp_column(CAND + "/docs/architecture.md")
base_mcp = mcp_column(BASELINE_DOC)
mcp_unchanged = cur_mcp == base_mcp and len(base_mcp) == 21

out = {
    "positive_anchor_passed": pos_ok,
    "declared_cli": declared,
    "expectation_categories": len(expectation),
    "expectation_total": sum(c for _, _, c in expectation),
    "workspace_database_cli": dict((k, c) for k, _, c in expectation)["workspace_database"],
    "identity_cli": dict((k, c) for k, _, c in expectation)["identity"],
    "mutations": results,
    "mcp_gate_still_passes_on_m1_mutation": mcp_gate_on_m1,
    "independent_cli_parse_ok": indep_ok,
    "independent_cli_rows": len(indep_rows),
    "mcp_column_unchanged_vs_baseline": mcp_unchanged,
    "mcp_rows": len(cur_mcp),
}
with open(OUT, "w", encoding="utf-8") as f:
    json.dump(out, f, ensure_ascii=False, indent=2)
print(json.dumps(out, ensure_ascii=False, indent=2))
