"""负向样例真实转红取证（不经 pytest.raises 掩盖，直接触发 AssertionError）。

以候选树中已落地的 tests/test_architecture_doc.py 为被测对象；把真实
docs/architecture.md 文本在内存中做突变后直接调用结构化断言函数，
使 AssertionError 原样冒泡，输出真实 traceback 与非零退出码。
"""

import importlib.util
import sys
from pathlib import Path

CANDIDATE = Path(r"C:/Users/wanpi/.codex/worktrees/obs003-4ed6f6f4/callwarden")
sys.path.insert(0, str(CANDIDATE))

spec = importlib.util.spec_from_file_location(
    "arch_doc_probe", str(CANDIDATE / "tests" / "test_architecture_doc.py")
)
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)

real = mod._read_arch_doc()
cli, declared, categories, cli_sum, mcp_sum, rows = mod._parse_mcp_tool_count_declarations(real)
print(f"POSITIVE: real doc parsed -> cli={cli}, mcp={declared}, categories={categories}, "
      f"cli_sum={cli_sum}, mcp_sum={mcp_sum}, rows={len(rows)}, sha256={__import__('hashlib').sha256(real.encode('utf-8')).hexdigest()}")
print("POSITIVE: _assert_doc_mcp_tool_count_consistent(real) ->", mod._assert_doc_mcp_tool_count_consistent(real))

_, table_lines = mod._category_table_lines(real)
row1, row2 = table_lines[2], table_lines[3]
cells1 = [c.strip() for c in row1.strip().strip("|").split("|")]
wrong_mcp_row = "| " + " | ".join([cells1[0], cells1[1], cells1[2], str(rows[0][3] + 1)]) + " |"

cases = [
    (
        "M1_主声明行工具数 +1",
        real.replace(
            f"Call Warden 把 {cli} 个顶层 CLI 命令和 {declared} 个 MCP 工具",
            f"Call Warden 把 {cli} 个顶层 CLI 命令和 {declared + 1} 个 MCP 工具", 1,
        ),
    ),
    (
        "M2_审计声明行工具数 +1",
        real.replace(
            f"{declared} 个 `@mcp.tool()` 全量审计",
            f"{declared + 1} 个 `@mcp.tool()` 全量审计", 1,
        ),
    ),
    (
        "M3_表格 MCP 单元格 +1",
        real.replace(row1, wrong_mcp_row, 1),
    ),
    (
        "M4_删除表格一行",
        real.replace(row2 + "\n", "", 1),
    ),
    (
        "M5_仅含裸数字 243 的文档",
        "本文档某处出现 243，但没有工具数声明行和主分类表",
    ),
]

for name, mutated in cases:
    assert mutated != real, f"负样例构造失败：{name} 未改变原文"
    print(f"\n--- NEGATIVE CASE {name} ---", flush=True)
    try:
        mod._assert_doc_mcp_tool_count_consistent(mutated)
    except AssertionError as exc:
        print(f"RED_CONFIRMED: {name} -> AssertionError: {exc}", flush=True)
    else:
        print(f"MASKED_FAILURE: {name} 未转红", flush=True)
        raise SystemExit(2)

print("\nALL_NEGATIVE_CASES_RED: 5/5", flush=True)
# 最后一个突变不捕获，直接让 AssertionError 冒泡，留下真实转红 traceback 与非零退出码
print("\n--- UNCAUGHT RED PROBE (M1_主声明行工具数 +1) ---", flush=True)
mod._assert_doc_mcp_tool_count_consistent(cases[0][1])
