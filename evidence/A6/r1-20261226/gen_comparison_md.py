"""生成 A6 人类可读 21 行对照证据 category_comparison.md。"""
import json
import os

os.chdir(os.path.dirname(os.path.abspath(__file__)))


def load(name):
    with open(name, encoding="utf-8") as f:
        return json.load(f)


post = load("compare_postfix.json")
base = load("compare_baseline.json")
mut = load("compare_mutation.json")

lines = []
lines.append("# A6 21 行对照 — docs/architecture.md 主分类表 CLI 列 vs cli/categories.py COMMAND_CATEGORIES")
lines.append("")
lines.append("- task: T-1798254669713-d5f873e3 / step S-1798254744318-92c6a32c / AC-A6")
lines.append("- 代码基线: 05f1a7f6956a95a31866df0f981db19bd54798d1（隔离候选树 C:/git_work/cw-a6-iso/callwarden，detached）")
lines.append("- 候选提交: d15731f780996860725695aaa60c48b50d6df131")
lines.append("- 对照脚本: compare_cli_table.py（本目录，逐行绑定分类 key）")
lines.append("")
lines.append("| # | 主分类 | key | 文档 CLI 数 | COMMAND_CATEGORIES 实测 | 判定 |")
lines.append("| --- | --- | --- | --- | --- | --- |")
for r in post["rows"]:
    lines.append(
        f"| {r['num']} | {r['title'].replace('*', '')} | {r['category_key']} | "
        f"{r['doc_cli']} | {r['actual_cli']} | {'一致' if r['match'] else '错行'} |"
    )
lines.append("")
lines.append(f"- 文档行数: {post['doc_row_count']}；实测分类数: {post['actual_category_count']}；声明分类数: {post['declared_categories']}")
lines.append(f"- 文档 CLI 求和: {post['doc_cli_sum']}；实测总和: {post['actual_cli_total']}；MCP 列求和（未改动）: {post['doc_mcp_sum']}")
lines.append("")
lines.append("## 错行负例")
lines.append("")
lines.append("### 负例 1：基线版（修复前，历史漂移）")
lines.append("- 输入: git show 05f1a7f6956a95a31866df0f981db19bd54798d1:docs/architecture.md（SHA256 05ad3f1506a1fd3d5e9f7df3103c5ca16b76d83623605a930fe8ccde83db3411）")
wrong1 = "; ".join(
    f"[{w['num']}] {w['category_key']} doc={w['doc_cli']} vs actual={w['actual_cli']}"
    for w in base["wrong_rows"]
)
lines.append(f"- 结果: ok={base['ok']}（退出码 1），doc_cli_sum={base['doc_cli_sum']} != actual={base['actual_cli_total']}，错行: {wrong1}")
lines.append("")
lines.append("### 负例 2：同总数错行突变（总和保持 87，逐行仍拦截）")
lines.append("- 输入: 修复后文档将 row1 7→8、row2 13→12（总和保持 87）")
wrong2 = "; ".join(
    f"[{w['num']}] {w['category_key']} doc={w['doc_cli']} vs actual={w['actual_cli']}"
    for w in mut["wrong_rows"]
)
lines.append(f"- 结果: ok={mut['ok']}（退出码 1），doc_cli_sum={mut['doc_cli_sum']} == actual={mut['actual_cli_total']} 但错行: {wrong2}")
lines.append("")
lines.append("结论: 逐行比对绑定分类 key，非总计换皮；同总数错行仍被拦截。")

with open("category_comparison.md", "w", encoding="utf-8", newline="\n") as f:
    f.write("\n".join(lines) + "\n")
print("written", len(lines), "lines")
