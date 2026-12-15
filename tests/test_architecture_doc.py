"""architecture.md 文档完整性测试。

覆盖 A1 任务（T-1783349079753-99bc）：验证架构设计文档与代码现状一致；
OBS-003（T-1797347832876-cc6ef220）恢复严格文档验收。

测试内容：
- Schema 版本号与代码一致（db/schema.py SCHEMA_VERSION ↔
  rust_ext/src/abi_contract.rs 镜像常量 ↔ 文档声明，三方数值比对）
- v14-v25 共 12 个版本的变更记录都出现在文档中
- Mixin 清单以 AST 静态解析 db/db.py 的 class CodeGraphDB 直接基类为唯一权威，
  逐项核对文档表格的序号/名称/来源文件与组装示例（不新建数据库、不导入
  callwarden.db.db 运行时）；章节/表格缺失、重复、声明数与行数不符、
  同数错名、重复或漏项一律失败，禁止静默跳过
- 关键表分组章节齐全（v14/v16/v17/v19/v20/v21/v22/v23/v25）
- MCP 工具数与文档声称的数量一致
"""

import ast
import os
import re

import pytest

# 从 schema.py 读取当前版本号
from callwarden.db.schema import SCHEMA_VERSION


# architecture.md 路径
ARCH_DOC = os.path.normpath(
    os.path.join(os.path.dirname(__file__), "..", "docs", "architecture.md")
)

# rust_ext/src/abi_contract.rs 路径（Rust 侧权威 SCHEMA_VERSION）
ABI_CONTRACT_RS = os.path.normpath(
    os.path.join(os.path.dirname(__file__), "..", "rust_ext", "src", "abi_contract.rs")
)

# db/db.py 路径（CodeGraphDB 直接基类的 AST 权威源）
DB_PY = os.path.normpath(os.path.join(os.path.dirname(__file__), "..", "db", "db.py"))


def _read_arch_doc():
    """读取 architecture.md 全文。"""
    with open(ARCH_DOC, encoding="utf-8") as f:
        return f.read()


def _extract_doc_version(text):
    """从架构文档文本提取「当前 Schema 版本：**vNN**」数值。

    缺字段即失败——门禁不允许静默跳过（C9：禁止退化为仅存在性检查）。
    """
    m = re.search(r"当前 Schema 版本[：:]\s*\*\*v(\d+)\*\*", text)
    assert m, "文档中未找到 '当前 Schema 版本：**vNN**' 声明"
    return int(m.group(1))


def _assert_doc_version_matches(text, expected):
    """文档声明的 Schema 版本必须与代码权威源数值相等（C9 门禁）。"""
    doc_ver = _extract_doc_version(text)
    assert doc_ver == expected, (
        f"docs/architecture.md 声明 v{doc_ver} 与 "
        f"db/schema.py SCHEMA_VERSION=v{expected} 不一致"
    )


def test_doc_schema_version_matches_code():
    """Schema 版本门禁：代码↔代码 + 文档↔代码 双重数值比对（C9 恢复）。

    历史：该用例曾因 docs/architecture.md 滞后（v50）被弱化为「文档仅校验仍声明
    版本字段」。C9 修复时文档对齐 v61；OBS-003（T-1797347832876-cc6ef220）时
    文档滞后到 v61 而代码已到 v62，本用例按预期失败并驱动文档对齐 v62。若文档
    再次滞后，本用例必须失败，而不是靠人工发现。
    """
    # 1. 权威源比对：代码↔代码
    with open(ABI_CONTRACT_RS, encoding="utf-8") as f:
        abi_rs = f.read()
    m_rust = re.search(r"SCHEMA_VERSION:\s*u32\s*=\s*(\d+)", abi_rs)
    assert m_rust, "rust_ext/src/abi_contract.rs 缺少 SCHEMA_VERSION 常量"
    rust_ver = int(m_rust.group(1))
    assert rust_ver == SCHEMA_VERSION, (
        f"Rust abi_contract SCHEMA_VERSION=v{rust_ver} 与 "
        f"db/schema.py SCHEMA_VERSION=v{SCHEMA_VERSION} 不一致"
    )

    # 2. docs 数值必须与代码权威源相等
    _assert_doc_version_matches(_read_arch_doc(), SCHEMA_VERSION)


def test_doc_schema_version_gate_rejects_stale_doc():
    """负向：文档版本滞后或缺字段时门禁必须失败（防止再次弱化）。"""
    with pytest.raises(AssertionError):
        _assert_doc_version_matches("当前 Schema 版本：**v50**", SCHEMA_VERSION)
    with pytest.raises(AssertionError):
        _assert_doc_version_matches("（文档未声明版本）", SCHEMA_VERSION)


def test_doc_covers_v14_to_v25_versions():
    """文档应覆盖 v14-v25 每个版本的变更说明。"""
    text = _read_arch_doc()
    expected_versions = list(range(14, 26))  # v14 .. v25
    missing = []
    for v in expected_versions:
        # 每个版本应出现 vN 前缀行（如 "v14 归档文件表..."）
        pattern = rf"^v{v}\s+\S"
        if not re.search(pattern, text, re.MULTILINE):
            missing.append(f"v{v}")
    assert not missing, f"文档缺少以下版本的变更说明: {', '.join(missing)}"


# ---------------------------------------------------------------------------
# Mixin 清单严格核对（OBS-003）：AST 静态解析 db/db.py 直接基类为唯一权威
# ---------------------------------------------------------------------------

# 文档表格标题格式：### Mixin 列表（N 个功能 Mixin + 1 基类 = M 项）
_MIXIN_HEADING_RE = re.compile(
    r"###\s+Mixin 列表（(\d+)\D*?\+\s*1[^=]*?=\s*(\d+)\s*项）"
)

# 表格数据行：| 序号 | 名称 | 文件 | 职责 |
_MIXIN_ROW_RE = re.compile(
    r"^\|\s*(\d+)\s*\|\s*([A-Za-z][A-Za-z0-9_]*)\s*\|\s*([^|]+?)\s*\|",
    re.MULTILINE,
)


def _parse_db_imports(tree):
    """db/db.py 顶层 import 映射：name -> (level, module)。

    level 0 = 绝对导入；level 1 = 包内相对导入（db/）；level 2 = 上一级包
    （仓库根，如 ..analyzers）。仅用 AST，不触发任何模块导入。
    """
    mapping = {}
    for node in tree.body:
        if isinstance(node, ast.ImportFrom):
            mod = node.module or ""
            for alias in node.names:
                name = alias.asname or alias.name
                mapping[name] = (node.level, mod)
    return mapping


def _resolve_base_file(imports, name):
    """把 (level, module) 解析为仓库相对文件路径（仅 AST，不导入运行时）。"""
    level, mod = imports[name]
    if level == 1:
        # from .db_x import Y -> db/db_x.py
        return f"db/{mod}.py" if mod else "db/__init__.py"
    if level >= 2:
        # from ..analyzers import Y -> 解析 analyzers/__init__.py 的再导出
        if mod:
            init_path = os.path.join(
                os.path.dirname(DB_PY), "..", *mod.split("."), "__init__.py"
            )
            if os.path.exists(init_path):
                with open(init_path, encoding="utf-8") as f:
                    init_tree = ast.parse(f.read())
                for node in init_tree.body:
                    if (
                        isinstance(node, ast.ImportFrom)
                        and node.level == 1
                        and node.module
                    ):
                        for alias in node.names:
                            if (alias.asname or alias.name) == name:
                                return f"{mod}/{node.module}.py"
        return f"{mod}/__init__.py" if mod else "__init__.py"
    return f"{mod.replace('.', '/')}.py"


def _extract_codegraphdb_bases():
    """AST 静态提取 db/db.py 中 class CodeGraphDB 的直接基类 [(name, file)]。

    权威源只有 db/db.py 本身：不新建数据库、不导入 callwarden.db.db 运行时。
    """
    with open(DB_PY, encoding="utf-8") as f:
        tree = ast.parse(f.read(), filename=DB_PY)
    imports = _parse_db_imports(tree)
    for node in tree.body:
        if isinstance(node, ast.ClassDef) and node.name == "CodeGraphDB":
            bases = []
            for b in node.bases:
                if isinstance(b, ast.Name):
                    name = b.id
                    assert name in imports, (
                        f"db/db.py 中 CodeGraphDB 基类 {name} 缺少对应 import，"
                        "无法静态解析来源文件"
                    )
                    bases.append((name, _resolve_base_file(imports, name)))
            assert bases, "db/db.py 中 CodeGraphDB 没有基类"
            return bases
    raise AssertionError("db/db.py 中未找到 class CodeGraphDB")


def _parse_doc_mixin_table(text):
    """解析文档 Mixin 章节，返回 (mixin_count, total, rows)。

    rows 为 [(序号, 名称, 文件)]。章节或表格缺失、标题格式不符即 AssertionError，
    禁止静默跳过。
    """
    m = _MIXIN_HEADING_RE.search(text)
    assert m, (
        "文档未找到 '### Mixin 列表（N + 1 = M 项）' 标题（章节缺失或格式不符）"
    )
    mixin_count, total = int(m.group(1)), int(m.group(2))
    section = text[m.end():]
    # 章节在下一个 ### 标题处结束（如「### 退役或未继承项」「### 组装方式」）
    next_heading = re.search(r"^### ", section, re.MULTILINE)
    if next_heading:
        section = section[: next_heading.start()]
    rows = [
        (int(num), name, file_cell.strip())
        for num, name, file_cell in _MIXIN_ROW_RE.findall(section)
    ]
    assert rows, "Mixin 章节内未找到任何表格数据行（表格缺失）"
    return mixin_count, total, rows


def _file_cell_matches(doc_file, resolved_file):
    """文档文件列与 AST 解析路径等价：全路径或短名（basename）均可。"""
    return doc_file in (resolved_file, os.path.basename(resolved_file))


def _assert_doc_mixin_list_matches_source(text, bases=None):
    """文档 Mixin 清单必须与 db/db.py 的 AST 直接基类逐项一致。

    覆盖失败面：章节/表格缺失、声明数与行数不符、行号重复/跳号、
    同数错名、名称重复、漏项、来源文件不符。
    """
    if bases is None:
        bases = _extract_codegraphdb_bases()
    mixin_count, total, rows = _parse_doc_mixin_table(text)

    # 1. 标题声明内部自洽：N 个功能 Mixin + 1 基类 = M 项
    assert mixin_count + 1 == total, (
        f"Mixin 标题声明不自洽：{mixin_count} 个功能 Mixin + 1 基类 ≠ {total} 项"
    )
    # 2. 标题声明总数必须等于 AST 直接基类数（禁止硬编码换皮）
    assert total == len(bases), (
        f"Mixin 标题声明 {total} 项，与 db/db.py AST 直接基类数 {len(bases)} 不一致"
    )
    # 3. 行数必须等于声明总数（声明数与行数不符即失败）
    assert len(rows) == total, (
        f"Mixin 表格声明 {total} 行，实际 {len(rows)} 行"
    )
    # 4. 行号必须严格为 1..total（跳号/重复序号即失败）
    nums = [r[0] for r in rows]
    assert nums == list(range(1, total + 1)), (
        f"Mixin 表格行号不连续或重复：{nums}"
    )
    # 5. 名称不得重复（重复行即失败）
    names = [r[1] for r in rows]
    dupes = sorted({n for n in names if names.count(n) > 1})
    assert not dupes, f"Mixin 表格存在重复名称：{dupes}"
    # 6. 名称与来源文件必须与 AST 直接基类逐项（按声明顺序）一致：
    #    同数错名、漏项、多项、文件不符均在此失败
    for idx, ((base_name, base_file), (num, doc_name, doc_file)) in enumerate(
        zip(bases, rows)
    ):
        assert doc_name == base_name, (
            f"Mixin 表格第 {num} 行名称为 {doc_name}，"
            f"与 db/db.py 第 {idx + 1} 个直接基类 {base_name} 不一致"
        )
        assert _file_cell_matches(doc_file, base_file), (
            f"Mixin 表格第 {num} 行 {doc_name} 来源文件为 {doc_file}，"
            f"与 db/db.py AST 解析的 {base_file} 不一致"
        )


def _extract_assembly_example(text):
    """提取「### 组装方式」章节的 python 代码块文本。"""
    parts = text.split("### 组装方式", 1)
    assert len(parts) == 2, "文档未找到 '### 组装方式' 章节"
    m = re.search(r"```python\s*\n(.*?)```", parts[1], re.DOTALL)
    assert m, "组装方式章节缺少 python 代码块"
    return m.group(1)


def _assert_doc_assembly_example_matches_source(text, bases=None):
    """文档组装示例中 class CodeGraphDB 的基类必须与 db/db.py AST 一致。"""
    if bases is None:
        bases = _extract_codegraphdb_bases()
    example = _extract_assembly_example(text)
    tree = ast.parse(example)
    example_bases = []
    for node in tree.body:
        if isinstance(node, ast.ClassDef) and node.name == "CodeGraphDB":
            example_bases = [b.id for b in node.bases if isinstance(b, ast.Name)]
            break
    assert example_bases, "组装示例中未找到 class CodeGraphDB 定义"
    expected_names = [name for name, _ in bases]
    assert example_bases == expected_names, (
        "组装示例基类与 db/db.py AST 直接基类不一致："
        f"示例 {example_bases} vs 源码 {expected_names}"
    )


def test_doc_lists_all_mixins():
    """文档 Mixin 清单与 db/db.py AST 直接基类逐项一致（OBS-003 恢复）。

    历史：该用例曾因标题格式不匹配正则被 pytest.skip 静默跳过，文档 35/43/48
    三种口径混杂无人发现。现恢复为严格门禁：以 AST 静态解析 db/db.py 的
    class CodeGraphDB 直接基类（43 个功能 Mixin + CodeGraphBase）为唯一权威，
    逐项核对标题声明数、表格行号/名称/来源文件与组装示例。任何不一致
    （章节/表格缺失、重复、声明数与行数不符、同数错名、重复漏项）必须失败，
    不再静默跳过。不新建数据库、不导入生产运行时。
    """
    text = _read_arch_doc()
    _assert_doc_mixin_list_matches_source(text)
    _assert_doc_assembly_example_matches_source(text)


def _make_mixin_doc(rows, mixin_count=43, total=44):
    """按文档表格格式构造最小 Mixin 章节文本（供负向样例突变使用）。"""
    lines = [
        f"### Mixin 列表（{mixin_count} 个功能 Mixin + 1 基类 = {total} 项）",
        "",
        "| #   | Mixin | 文件 | 职责 |",
        "| --- | ----- | ---- | ---- |",
    ]
    for i, (name, file_cell) in enumerate(rows, 1):
        lines.append(f"| {i} | {name} | {file_cell} | 描述 |")
    return "\n".join(lines)


def test_doc_lists_all_mixins_rejects_missing_section():
    """负向样例：章节或表格缺失时必须失败，不得静默跳过。"""
    bases = _extract_codegraphdb_bases()
    with pytest.raises(AssertionError):
        _assert_doc_mixin_list_matches_source("（文档无 Mixin 章节）", bases)
    heading_only = "### Mixin 列表（43 个功能 Mixin + 1 基类 = 44 项）\n\n无表格"
    with pytest.raises(AssertionError):
        _assert_doc_mixin_list_matches_source(heading_only, bases)


def test_doc_lists_all_mixins_rejects_count_mismatch():
    """负向样例：声明数与表格行数不符、或与 AST 基类数不符时必须失败。"""
    bases = _extract_codegraphdb_bases()
    # 行数少于声明数（漏行）
    with pytest.raises(AssertionError):
        _assert_doc_mixin_list_matches_source(_make_mixin_doc(bases[:-1]), bases)
    # 行数符合但标题声明总数与 AST 基类数不符（换皮硬编码）
    with pytest.raises(AssertionError):
        _assert_doc_mixin_list_matches_source(
            _make_mixin_doc(bases, mixin_count=44, total=45), bases
        )
    # 标题内部不自洽（43 + 1 ≠ 45）
    with pytest.raises(AssertionError):
        _assert_doc_mixin_list_matches_source(
            _make_mixin_doc(bases, mixin_count=43, total=45), bases
        )


def test_doc_lists_all_mixins_rejects_duplicate_rows():
    """负向样例：重复行/重复序号/重复名称时必须失败。"""
    bases = _extract_codegraphdb_bases()
    duplicated = [bases[0]] + bases  # 首行重复（行数 45 ≠ 44）
    with pytest.raises(AssertionError):
        _assert_doc_mixin_list_matches_source(_make_mixin_doc(duplicated), bases)
    # 行数与序号保持 44，但首名重复、末项漏项（同数重复漏项，
    # 行数/序号/内部自洽检查全部通过，必须由重复名称检查拦截）
    dup_rows = [bases[0]] + list(bases[1:-1]) + [bases[0]]
    assert len(dup_rows) == len(bases)
    with pytest.raises(AssertionError):
        _assert_doc_mixin_list_matches_source(_make_mixin_doc(dup_rows), bases)


def test_doc_lists_all_mixins_rejects_same_count_wrong_name():
    """负向样例：同数错名（行数、序号均正确但名称错误）时必须失败。"""
    bases = _extract_codegraphdb_bases()
    wrong_name = list(bases)
    wrong_name[10] = ("FakeMixin", wrong_name[10][1])  # 同位置换成不存在的名字
    with pytest.raises(AssertionError):
        _assert_doc_mixin_list_matches_source(_make_mixin_doc(wrong_name), bases)
    # 真实文档文本的同数错名突变也必须失败（防止检查只对合成文档有效）
    real = _read_arch_doc()
    mutated = re.sub(
        r"(\| 11\s*\|\s*)CallChainMixin(\s*\|)",
        r"\g<1>CallChainWrongMixin\g<2>",
        real,
        count=1,
    )
    assert mutated != real, "负样例构造失败：未在真实文档中定位到 CallChainMixin 行"
    with pytest.raises(AssertionError):
        _assert_doc_mixin_list_matches_source(mutated)


def test_doc_lists_all_mixins_rejects_wrong_file():
    """负向样例：名称正确但来源文件不符时必须失败。"""
    bases = _extract_codegraphdb_bases()
    wrong_file = list(bases)
    name, _ = wrong_file[0]
    wrong_file[0] = (name, "db/db_somewhere_else.py")
    with pytest.raises(AssertionError):
        _assert_doc_mixin_list_matches_source(_make_mixin_doc(wrong_file), bases)


def test_doc_lists_all_mixins_rejects_stale_assembly_example():
    """负向样例：组装示例与源码基类不一致（少列/错名）时必须失败。"""
    bases = _extract_codegraphdb_bases()
    text = _read_arch_doc()
    # 正样例：真实文档组装示例必须先通过
    _assert_doc_assembly_example_matches_source(text, bases)
    # 负样例：删掉示例最后一个基类（LeaseMixin）
    parts = text.split("### 组装方式", 1)
    assert len(parts) == 2
    mutated_head = parts[0] + "### 组装方式"
    mutated_block = parts[1].replace("    LeaseMixin,\n", "", 1)
    assert mutated_block != parts[1], "负样例构造失败：未找到 LeaseMixin 行"
    with pytest.raises(AssertionError):
        _assert_doc_assembly_example_matches_source(mutated_head + mutated_block, bases)


def test_doc_has_all_table_group_sections():
    """文档应包含所有 v14-v25 对应的表分组章节。"""
    text = _read_arch_doc()
    expected_sections = [
        "归档与 GC 表",          # v14 + v19 + v20
        "外部依赖表",            # v16 + v18
        "任务-符号变更归因表",   # v17
        "任务质量门禁表",        # v21
        "审计签名链表",          # v22
        "Agent Rule Memory 表",  # v23
        "自举闭环与代码克隆表",  # v25 + v27
        "守护者架构表",          # v10
        "任务与编辑审计表",      # v7 + v12 + v15 + v24
    ]
    missing = [s for s in expected_sections if s not in text]
    assert not missing, f"文档缺少以下表分组章节: {', '.join(missing)}"


def test_doc_mcp_tool_count_consistent():
    """文档中 MCP 工具数声明应与实际 @mcp.tool() 数量一致。"""
    import re
    # 动态统计 server/mcp_server.py 中 @mcp.tool() 数量
    mcp_server = os.path.normpath(
        os.path.join(os.path.dirname(__file__),
                     "..", "server", "mcp_server.py")
    )
    with open(mcp_server, encoding="utf-8") as f:
        source = f.read()
    actual_count = len(re.findall(r"@mcp\.tool\(\)", source))
    text = _read_arch_doc()
    # 文档中应声明与实际一致的工具数
    assert str(actual_count) in text, (
        f"文档未声明 {actual_count} 个 MCP 工具（实际 @mcp.tool() 数量）"
    )


def test_doc_archived_files_documented():
    """v14 archived_files 表应有字段说明。"""
    text = _read_arch_doc()
    assert "archived_files" in text, "文档未提及 archived_files 表"
    assert "归档" in text, "文档未说明归档机制"


def test_doc_gc_tables_documented():
    """v19/v20 gc_policies/gc_runs 表应有说明。"""
    text = _read_arch_doc()
    assert "gc_policies" in text, "文档未提及 gc_policies 表"
    assert "gc_runs" in text, "文档未提及 gc_runs 表"


def test_doc_external_symbols_documented():
    """v16 external_symbols/package_versions 表应有说明。"""
    text = _read_arch_doc()
    assert "external_symbols" in text, "文档未提及 external_symbols 表"
    assert "package_versions" in text, "文档未提及 package_versions 表"


def test_doc_task_symbol_changes_documented():
    """v17 task_symbol_changes 表应有说明。"""
    text = _read_arch_doc()
    assert "task_symbol_changes" in text, "文档未提及 task_symbol_changes 表"


def test_doc_task_quality_findings_documented():
    """v21 task_quality_findings 表应有说明。"""
    text = _read_arch_doc()
    assert "task_quality_findings" in text, "文档未提及 task_quality_findings 表"


def test_doc_audit_chain_documented():
    """v22 audit_chain 表应有说明。"""
    text = _read_arch_doc()
    assert "audit_chain" in text, "文档未提及 audit_chain 表"


if __name__ == "__main__":
    pytest.main([__file__, "-v"])
