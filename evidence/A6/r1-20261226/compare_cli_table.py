"""A6 逐行对照：docs/architecture.md 21 主分类表 CLI 列 ↔ cli/categories.py COMMAND_CATEGORIES。

用法:
    python compare_cli_table.py <architecture.md 路径> <cli/categories.py 路径> <输出 json 路径>

退出码: 0 = 21 行逐行一致且总和一致; 1 = 存在错行/总数不符/结构异常。
错行负例: 对基线版或同总数突变版运行本脚本，必须非零退出并逐行报告差异。
"""
import importlib.util
import json
import re
import sys

HEADING_RE = re.compile(r"^###\s+(\d+)\s+主分类设计\s*$", re.MULTILINE)
ROW_RE = re.compile(
    r"^\|\s*(\d+)\s*\|\s*([^|]+?)\s*\|\s*(\d+)\s*\|\s*(\d+|—)\s*\|", re.MULTILINE
)


def parse_doc_table(text):
    """返回 (declared_categories, rows)；rows = [(序号, 分类名, CLI 数, MCP 数)]。"""
    heading = HEADING_RE.search(text)
    assert heading, "文档未找到 '### N 主分类设计' 标题"
    declared = int(heading.group(1))
    section = text[heading.end():]
    start = section.find("\n| #")
    assert start != -1, "主分类设计章节缺少分类表表头"
    rows = []
    for line in section[start:].splitlines():
        if not line.lstrip().startswith("|"):
            if rows:
                break
            continue
        m = ROW_RE.match(line)
        if m:
            rows.append((
                int(m.group(1)), m.group(2).strip(), int(m.group(3)),
                0 if m.group(4) == "—" else int(m.group(4)),
            ))
    return declared, rows


def load_categories(path):
    spec = importlib.util.spec_from_file_location("_a6_cli_categories", path)
    mod = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = mod
    try:
        spec.loader.exec_module(mod)
    finally:
        sys.modules.pop(spec.name, None)
    return mod.COMMAND_CATEGORIES


def main():
    doc_path, cat_path, out_path = sys.argv[1], sys.argv[2], sys.argv[3]
    with open(doc_path, encoding="utf-8") as f:
        text = f.read()
    declared, rows = parse_doc_table(text)
    cats = load_categories(cat_path)
    actual = [(i, c.key, len(c.commands)) for i, c in enumerate(cats, 1)]

    report = {
        "doc": doc_path,
        "declared_categories": declared,
        "doc_row_count": len(rows),
        "actual_category_count": len(cats),
        "doc_cli_sum": sum(r[2] for r in rows),
        "actual_cli_total": sum(a[2] for a in actual),
        "doc_mcp_sum": sum(r[3] for r in rows),
        "rows": [],
        "wrong_rows": [],
        "ok": False,
    }
    struct_ok = (
        declared == len(cats) == len(rows)
        and [r[0] for r in rows] == list(range(1, declared + 1))
    )
    for (num, title, doc_cli, doc_mcp), (anum, akey, acli) in zip(rows, actual):
        match = doc_cli == acli
        report["rows"].append({
            "num": num, "title": title, "category_key": akey,
            "doc_cli": doc_cli, "actual_cli": acli, "match": match,
            "doc_mcp": doc_mcp,
        })
        if not match:
            report["wrong_rows"].append({
                "num": num, "title": title, "category_key": akey,
                "doc_cli": doc_cli, "actual_cli": acli,
            })
    report["ok"] = bool(struct_ok and not report["wrong_rows"]
                        and report["doc_cli_sum"] == report["actual_cli_total"])
    with open(out_path, "w", encoding="utf-8", newline="\n") as f:
        json.dump(report, f, ensure_ascii=False, indent=2)
    print(json.dumps({
        "ok": report["ok"],
        "declared_categories": declared,
        "rows": len(rows),
        "doc_cli_sum": report["doc_cli_sum"],
        "actual_cli_total": report["actual_cli_total"],
        "wrong_rows": report["wrong_rows"],
    }, ensure_ascii=False, indent=2))
    sys.exit(0 if report["ok"] else 1)


if __name__ == "__main__":
    main()
