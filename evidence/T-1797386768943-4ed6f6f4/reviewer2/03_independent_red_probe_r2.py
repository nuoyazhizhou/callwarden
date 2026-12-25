"""Reviewer R2 独立负向转红探针（全新会话自主设计，不复用 Executor 脚本）。

直接加载候选树冻结提交 a0363216 的 tests/test_architecture_doc.py，
对真实 docs/architecture.md 文本在内存做结构化突变后调用
_assert_doc_mcp_tool_count_consistent，逐例捕获 AssertionError 证明必转红；
全程不经 pytest.raises 包裹。最后对 R2_2 不捕获，让真实 traceback 冒泡、
以非零退出码结束，证明 AssertionError 真实抛出而非被吞。
"""

import hashlib
import importlib.util
import pathlib
import sys

CANDIDATE = pathlib.Path(r"C:/Users/wanpi/.codex/worktrees/obs003-4ed6f6f4/callwarden")
sys.path.insert(0, str(CANDIDATE))
spec = importlib.util.spec_from_file_location(
    "reviewer2_arch_doc_probe", str(CANDIDATE / "tests" / "test_architecture_doc.py")
)
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)

real = mod._read_arch_doc()
cli, declared, categories, cli_sum, mcp_sum, rows = mod._parse_mcp_tool_count_declarations(real)
print("R2_POSITIVE_PARSED:", {
    "declared_cli": cli, "declared_mcp": declared,
    "declared_categories": categories, "cli_sum": cli_sum,
    "mcp_sum": mcp_sum, "rows": len(rows),
    "arch_doc_sha256": hashlib.sha256(real.encode("utf-8")).hexdigest(),
}, flush=True)
print("R2_POSITIVE_ASSERT_RETURN:", mod._assert_doc_mcp_tool_count_consistent(real), flush=True)

_, table_lines = mod._category_table_lines(real)
row1, row2 = table_lines[2], table_lines[3]
cells1 = [c.strip() for c in row1.strip().strip("|").split("|")]
cells2 = [c.strip() for c in row2.strip().strip("|").split("|")]
# 表格首行 MCP 单元格改为 "—"（CLI 独有占位，按 0 计，求和少 rows[0][3]）
dash_mcp_row = "| " + " | ".join([cells1[0], cells1[1], cells1[2], "—"]) + " |"
# 表格第 2 行序号改为 3（跳号，破坏 1..N 连续性）
skip_num_row = "| " + " | ".join(["3"] + cells2[1:]) + " |"

cases = [
    ("R2_1_裸数字无结构", "附录提到 243 这一数字，但全文没有声明行与主分类表"),
    ("R2_2_主声明MCP数-1", real.replace(
        f"Call Warden 把 {cli} 个顶层 CLI 命令和 {declared} 个 MCP 工具",
        f"Call Warden 把 {cli} 个顶层 CLI 命令和 {declared - 1} 个 MCP 工具", 1)),
    ("R2_3_表格MCP单元格改破折号", real.replace(row1, dash_mcp_row, 1)),
    ("R2_4_旁证声明工具数+7", real.replace(
        f"[MCP 工具参考](mcp_tools.md)：{declared} 个工具详情",
        f"[MCP 工具参考](mcp_tools.md)：{declared + 7} 个工具详情", 1)),
    ("R2_5_表格行号跳号", real.replace(row2, skip_num_row, 1)),
    ("R2_6_删除主分类标题", real.replace("### 21 主分类设计\n", "", 1)),
]

red = 0
for name, mutated in cases:
    assert mutated != real, f"负样例构造失败：{name} 未改变原文"
    print(f"\n--- R2 NEGATIVE {name} ---", flush=True)
    try:
        mod._assert_doc_mcp_tool_count_consistent(mutated)
    except AssertionError as exc:
        red += 1
        print(f"RED_CONFIRMED: {name} -> AssertionError: {exc}", flush=True)
    else:
        print(f"MASKED_FAILURE: {name} 未转红", flush=True)
        raise SystemExit(2)

print(f"\nALL_R2_NEGATIVE_CASES_RED: {red}/{len(cases)}", flush=True)
print("\n--- UNCAUGHT RED PROBE (R2_2_主声明MCP数-1) ---", flush=True)
mod._assert_doc_mcp_tool_count_consistent(cases[1][1])
