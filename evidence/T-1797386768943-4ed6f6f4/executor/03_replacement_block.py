# ---------------------------------------------------------------------------
# MCP 工具数结构化声明比对（OBS003-R1 后续）
# ---------------------------------------------------------------------------
# 观察事实（不在本卡单文件白名单内修复）：server/mcp_server.py 的 @mcp.tool()
# 计数为 0（工具已迁移到 server/tools/*.py，AST 精确统计为 257，与
# tests/test_category_source.py::test_mcp_tool_count_257 及 docs/mcp_tools.md
# 一致）；docs/architecture.md 的 5 处声明与 21 主分类表仍为 243（14 个工具的
# 历史漂移）。另观察到主分类段落声明 87 个顶层 CLI 命令，而表格 CLI 列逐行求和为 85
# （本卡目标仅针对 MCP 工具数，CLI 漂移同样作为观察事实记录）。
# 本用例在冻结白名单内把原来的弱存在性数字检查
# （仅判断数字字符串是否出现在文档任意位置）强化为严格结构化声明比对：定位主分类段落的
# MCP 工具数声明行与 21 行分类表，逐项精确比对（声明值 ↔ 表格 MCP 列求和、
# 主分类数 ↔ 标题/行数、全部 5 处 MCP 工具数声明互相一致）。
# 声明缺失、任一数字矛盾、表格单元格突变、行数/行号异常一律 AssertionError；
# 不静默跳过、不因 243 vs 257 漂移而放宽断言（漂移作为独立观察另立文档修复卡）。

# "### 21 主分类设计" 标题
_MAIN_CATEGORY_HEADING_RE = re.compile(r"^###\s+(\d+)\s+主分类设计\s*$", re.MULTILINE)

# 主分类段落声明行："Call Warden 把 87 个顶层 CLI 命令和 243 个 MCP 工具按功能聚合为 21 个主分类"
_MAIN_TOOL_DECL_RE = re.compile(
    r"^Call Warden 把\s*(\d+)\s*个顶层 CLI 命令和\s*(\d+)\s*个 MCP 工具"
    r"按功能聚合为\s*(\d+)\s*个主分类",
    re.MULTILINE,
)

# 21 主分类表数据行："| 1 | **Workspace & Database** | 6 | 16 |"（CLI 独有分类的 MCP 列为 "—"）
_CATEGORY_ROW_RE = re.compile(
    r"^\|\s*(\d+)\s*\|\s*([^|]+?)\s*\|\s*(\d+)\s*\|\s*(\d+|—)\s*\|",
    re.MULTILINE,
)

# 其余 4 处明确的工具数声明（缺任一处或数值不等即失败）
_OTHER_TOOL_DECL_RES = (
    re.compile(r"(\d+)\s*个\s*`@mcp\.tool\(\)`\s*全量审计"),
    re.compile(r"\*\*决策\*\*：(\d+)\s*个 MCP 工具的命名保持不变"),
    re.compile(r"（\d+\s*分类，(\d+)\s*工具）"),
    re.compile(r"\[MCP 工具参考\]\(mcp_tools\.md\)：(\d+)\s*个工具详情"),
)


def _category_table_lines(text):
    """定位 "### N 主分类设计" 章节内的第一张 Markdown 表，返回 (heading_match, 表格原文行)。"""
    heading = _MAIN_CATEGORY_HEADING_RE.search(text)
    assert heading, "文档未找到 '### N 主分类设计' 标题"
    section = text[heading.end():]
    table_start = section.find("\n| #")
    assert table_start != -1, "主分类设计章节缺少分类表表头"
    lines = []
    for line in section[table_start:].splitlines():
        if not line.lstrip().startswith("|"):
            if lines:
                break
            continue
        lines.append(line)
    return heading, lines


def _parse_mcp_tool_count_declarations(text):
    """解析架构文档中的 MCP 工具数结构化声明与 21 主分类表。

    返回 (declared_cli, declared_mcp, declared_categories, cli_sum, mcp_sum, rows)；
    rows 为 [(序号, 分类名, CLI 命令数, MCP 工具数)]。
    标题/声明行/表格缺失或格式不符即 AssertionError，禁止静默跳过。
    """
    heading, table_lines = _category_table_lines(text)
    heading_categories = int(heading.group(1))

    decl = _MAIN_TOOL_DECL_RE.search(text)
    assert decl, (
        "文档未找到 'Call Warden 把 N 个顶层 CLI 命令和 M 个 MCP 工具"
        "按功能聚合为 K 个主分类' 声明行"
    )
    declared_cli, declared_mcp, declared_categories = (int(g) for g in decl.groups())

    rows = []
    for line in table_lines:
        m = _CATEGORY_ROW_RE.match(line)
        if m:
            rows.append(
                (
                    int(m.group(1)),
                    m.group(2).strip(),
                    int(m.group(3)),
                    0 if m.group(4) == "—" else int(m.group(4)),
                )
            )
    assert len(rows) == heading_categories, (
        f"主分类表数据行数 {len(rows)} 与标题声明 {heading_categories} 个主分类不一致"
    )
    nums = [r[0] for r in rows]
    assert nums == list(range(1, heading_categories + 1)), (
        f"主分类表行号不连续或重复：{nums}"
    )
    assert declared_categories == heading_categories == len(rows), (
        "主分类数声明不一致："
        f"段落 {declared_categories} / 标题 {heading_categories} / 表格 {len(rows)}"
    )
    cli_sum = sum(r[2] for r in rows)
    mcp_sum = sum(r[3] for r in rows)
    # 注：本用例只门禁 MCP 工具数声明；CLI 声明 87 与表格求和 85 的漂移另作观察记录。
    assert declared_mcp == mcp_sum, (
        f"主分类段落声明 {declared_mcp} 个 MCP 工具，与表格逐行求和 {mcp_sum} 不一致"
    )
    for idx, rx in enumerate(_OTHER_TOOL_DECL_RES, start=2):
        matches = rx.findall(text)
        assert matches, f"文档缺少第 {idx} 处 MCP 工具数声明（{rx.pattern}）"
        assert all(int(v) == declared_mcp for v in matches), (
            f"文档第 {idx} 处 MCP 工具数声明 {matches} 与主声明 {declared_mcp} 不一致"
        )
    return declared_cli, declared_mcp, declared_categories, cli_sum, mcp_sum, rows


def _assert_doc_mcp_tool_count_consistent(text):
    """严格结构化声明比对：所有工具数声明与主分类表精确自洽。

    返回已核实的结构化工具数；任意声明缺失/矛盾、表格突变一律 AssertionError。
    """
    _, declared_mcp, _, _, mcp_sum, rows = _parse_mcp_tool_count_declarations(text)
    assert declared_mcp > 0, f"文档声明的 MCP 工具数必须为正数，实际 {declared_mcp}"
    assert sum(r[3] for r in rows) == mcp_sum == declared_mcp, (
        f"结构化表格 MCP 工具列求和 {mcp_sum} 与声明 {declared_mcp} 不一致"
    )
    return declared_mcp


def test_doc_mcp_tool_count_consistent():
    """文档 MCP 工具数声明行与 21 主分类表结构化精确比对（OBS003-R1 后续）。"""
    text = _read_arch_doc()
    _assert_doc_mcp_tool_count_consistent(text)


def test_doc_mcp_tool_count_rejects_bare_digit_only():
    """负向样例：旧弱断言会被任意位置的数字欺骗，新结构化断言必须失败。"""
    with pytest.raises(AssertionError):
        _assert_doc_mcp_tool_count_consistent(
            "本文档某处出现 243，但没有工具数声明行和主分类表"
        )


def test_doc_mcp_tool_count_rejects_declaration_mutation():
    """负向样例：篡改或删除任一工具数声明行时必须失败。"""
    real = _read_arch_doc()
    # 正向：真实文档必须先通过；声明值从结构化解析动态取得，文档对齐后仍适用
    declared_cli, declared_mcp, _, _, _, _ = _parse_mcp_tool_count_declarations(real)
    _assert_doc_mcp_tool_count_consistent(real)
    wrong = declared_mcp + 1
    mutations = (
        (
            f"Call Warden 把 {declared_cli} 个顶层 CLI 命令和 {declared_mcp} 个 MCP 工具",
            f"Call Warden 把 {declared_cli} 个顶层 CLI 命令和 {wrong} 个 MCP 工具",
        ),
        (
            f"{declared_mcp} 个 `@mcp.tool()` 全量审计",
            f"{wrong} 个 `@mcp.tool()` 全量审计",
        ),
        (
            f"**决策**：{declared_mcp} 个 MCP 工具的命名保持不变",
            f"**决策**：{wrong} 个 MCP 工具的命名保持不变",
        ),
        (f"（17 分类，{declared_mcp} 工具）", f"（17 分类，{wrong} 工具）"),
        (
            f"[MCP 工具参考](mcp_tools.md)：{declared_mcp} 个工具详情",
            f"[MCP 工具参考](mcp_tools.md)：{wrong} 个工具详情",
        ),
    )
    for old, new in mutations:
        assert old in real, f"负样例构造失败：未定位到 {old}"
        with pytest.raises(AssertionError):
            _assert_doc_mcp_tool_count_consistent(real.replace(old, new, 1))
    # 删除主声明行的工具数（仅剩散落数字）也必须失败
    removed = real.replace(
        mutations[0][0],
        f"Call Warden 把 {declared_cli} 个顶层 CLI 命令和若干 MCP 工具",
        1,
    )
    assert removed != real, "负样例构造失败：未删除主声明行数字"
    with pytest.raises(AssertionError):
        _assert_doc_mcp_tool_count_consistent(removed)


def test_doc_mcp_tool_count_rejects_table_cell_mutation():
    """负向样例：篡改/删除主分类表单元格或行号时必须失败。"""
    real = _read_arch_doc()
    # 正向：真实文档必须先通过；单元格数值从结构化解析动态取得
    _, _, _, _, _, rows = _parse_mcp_tool_count_declarations(real)
    _assert_doc_mcp_tool_count_consistent(real)
    _, table_lines = _category_table_lines(real)
    assert len(table_lines) >= 4, "负样例构造失败：主分类表行数不足"
    row1, row2 = table_lines[2], table_lines[3]
    cells1 = [c.strip() for c in row1.strip().strip("|").split("|")]
    assert len(cells1) == 4, f"负样例构造失败：首行单元格数异常 {cells1}"
    # 1) MCP 工具数单元格 +1（表格求和与主声明矛盾）
    wrong_mcp_row = "| " + " | ".join(
        [cells1[0], cells1[1], cells1[2], str(rows[0][3] + 1)]
    ) + " |"
    with pytest.raises(AssertionError):
        _assert_doc_mcp_tool_count_consistent(real.replace(row1, wrong_mcp_row, 1))
    # 2) MCP 工具数单元格改为非法文本（结构化解析失败）
    bad_cell_row = "| " + " | ".join([cells1[0], cells1[1], cells1[2], "未知"]) + " |"
    with pytest.raises(AssertionError):
        _assert_doc_mcp_tool_count_consistent(real.replace(row1, bad_cell_row, 1))
    # 3) 删除一行（行数少 1 且 MCP 求和变化）
    with pytest.raises(AssertionError):
        _assert_doc_mcp_tool_count_consistent(real.replace(row2 + "\n", "", 1))
    # 4) 行号重复（行号连续性被破坏）
    cells2 = [c.strip() for c in row2.strip().strip("|").split("|")]
    dup_num_row = "| " + " | ".join([cells1[0]] + cells2[1:]) + " |"
    with pytest.raises(AssertionError):
        _assert_doc_mcp_tool_count_consistent(real.replace(row2, dup_num_row, 1))


