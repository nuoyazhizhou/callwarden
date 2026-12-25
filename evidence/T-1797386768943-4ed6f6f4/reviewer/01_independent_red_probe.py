"""Reviewer 独立负向转红探针（不复用 Executor 脚本，不经 pytest.raises 掩盖）。

直接加载候选树中冻结提交的 tests/test_architecture_doc.py，
对真实 docs/architecture.md 文本在内存中做结构化突变后调用 _assert_doc_mcp_tool_count_consistent。
先逐例捕获 AssertionError 证明必转红，最后对 M1 不捕获，使真实 traceback 冒泡并以非零退出码结束。
"""

import hashlib
import importlib.util
import pathlib
import sys

CANDIDATE = pathlib.Path(r"C:/Users/wanpi/.codex/worktrees/obs003-4ed6f6f4/callwarden")
sys.path.insert(0, str(CANDIDATE))
spec = importlib.util.spec_from_file_location(
    "reviewer_arch_doc_probe", str(CANDIDATE / "tests" / "test_architecture_doc.py")
)
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)

real = mod._read_arch_doc()
cli, declared, categories, cli_sum, mcp_sum, rows = mod._parse_mcp_tool_count_declarations(real)
print("REVIEWER_POSITIVE_PARSED:", {
    "declared_cli": cli, "declared_mcp": declared,
    "declared_categories": categories, "cli_sum": cli_sum,
    "mcp_sum": mcp_sum, "rows": len(rows),
    "arch_doc_sha256": hashlib.sha256(real.encode("utf-8")).hexdigest(),
}, flush=True)
print("REVIEWER_POSITIVE_ASSERT_RETURN:", mod._assert_doc_mcp_tool_count_consistent(real), flush=True)

_, table_lines = mod._category_table_lines(real)
row1 = table_lines[2]
cells1 = [c.strip() for c in row1.strip().strip("|").split("|")]
wrong_mcp_row = "| " + " | ".join([cells1[0], cells1[1], cells1[2], str(rows[0][3] + 1)]) + " |"

cases = [
    ("R1_主声明行工具数 +1", real.replace(
        f"Call Warden 把 {cli} 个顶层 CLI 命令和 {declared} 个 MCP 工具",
        f"Call Warden 把 {cli} 个顶层 CLI 命令和 {declared + 1} 个 MCP 工具", 1)),
    ("R2_审计声明行工具数 +1", real.replace(
        f"{declared} 个 `@mcp.tool()` 全量审计",
        f"{declared + 1} 个 `@mcp.tool()` 全量审计", 1)),
    ("R3_表格 MCP 单元格 +1", real.replace(row1, wrong_mcp_row, 1)),
    ("R4_删除主分类表一行", real.replace(table_lines[3] + "\n", "", 1)),
    ("R5_仅裸数字 243 无结构", "本文档任意位置出现 243，但没有声明行与表格"),
    ("R6_删除一处其他声明", real.replace(
        f"[MCP 工具参考](mcp_tools.md)：{declared} 个工具详情",
        "[MCP 工具参考](mcp_tools.md)：若干工具详情", 1)),
]

for name, mutated in cases:
    assert mutated != real, f"负样例构造失败：{name} 未改变原文"
    print(f"\n--- REVIEWER NEGATIVE {name} ---", flush=True)
    try:
        mod._assert_doc_mcp_tool_count_consistent(mutated)
    except AssertionError as exc:
        print(f"RED_CONFIRMED: {name} -> AssertionError: {exc}", flush=True)
    else:
        print(f"MASKED_FAILURE: {name} 未转红", flush=True)
        raise SystemExit(2)

print("\nALL_REVIEWER_NEGATIVE_CASES_RED: 6/6", flush=True)
print("\n--- UNCAUGHT RED PROBE (R1_主声明行工具数 +1) ---", flush=True)
mod._assert_doc_mcp_tool_count_consistent(cases[0][1])
