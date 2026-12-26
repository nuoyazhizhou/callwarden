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
- MCP 工具数：文档声明 ↔ 21 主分类表 ↔ 代码 AST 实测三方一致（OBS003-F1）
"""

import ast
import os
import re
import sys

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

# server/tools 目录与分类真相源路径（MCP 工具数 AST 实测权威源，OBS003-F1）
SERVER_TOOLS_DIR = os.path.normpath(
    os.path.join(os.path.dirname(__file__), "..", "server", "tools")
)
CATEGORIES_PY = os.path.join(SERVER_TOOLS_DIR, "_categories.py")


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


# ---------------------------------------------------------------------------
# MCP 工具数结构化声明比对 + 代码实测比对（OBS003-R1 后续；OBS003-F1 本卡收口）
# ---------------------------------------------------------------------------
# 演进：OBS003-R1 后续把弱存在性数字检查强化为文档内部自洽的结构化声明比对
# （声明值 ↔ 表格 MCP 列求和、主分类数 ↔ 标题/行数、全部 5 处 MCP 工具数声明
# 互相一致），当时 docs/architecture.md 仍为 243 而代码 AST 实测 257，漂移按
# 观察记录另立文档修复卡。本卡（OBS003-F1 遗留）已把文档对齐到实测值 258，并把
# 断言再加严一层「文档 ↔ 代码」比对：
# 1) 文档内部自洽（原有）：全部 5 处声明 + 21 主分类表精确一致；
# 2) 文档 ↔ 代码：声明总数 == server/tools/*.py AST @mcp.tool() 实测数
#    （新增工具漏改文档在此拦截——正是 OBS003-F1 的漂移形态）；
# 3) 逐分类：主分类表 [1]-[17] 行 MCP 工具数按分类标题绑定
#    server/tools/_categories.py TOOL_CATEGORIES 逐项实测数；[18]-[21] CLI
#    独有行 MCP 列必须为 "—"。
# 声明缺失、任一数字矛盾、表格单元格突变、行数/行号异常、文档漂移、分类错位
# 一律 AssertionError；不静默跳过、不放宽断言。
# 遗留观察（不在本卡白名单内修复）：主分类段落声明 87 个顶层 CLI 命令，而表格
# CLI 列逐行求和为 85（CLI 漂移按观察项登记，不强行对齐）；docs/mcp_tools.md
# 概览仍写 257 个工具（本卡白名单仅 architecture.md + 本测试文件）。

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


def _is_mcp_tool_decorator(dec):
    """判定装饰器是否为 @mcp.tool / @mcp.tool(...)（限定 mcp.tool 属性链）。"""
    if isinstance(dec, ast.Attribute):
        return (
            dec.attr == "tool"
            and isinstance(dec.value, ast.Name)
            and dec.value.id == "mcp"
        )
    if isinstance(dec, ast.Call) and isinstance(dec.func, ast.Attribute):
        return (
            dec.func.attr == "tool"
            and isinstance(dec.func.value, ast.Name)
            and dec.func.value.id == "mcp"
        )
    return False


def _ast_mcp_tool_count():
    """AST 静态统计 server/tools/*.py 全部 @mcp.tool() 注册数（不导入运行时）。

    覆盖 @mcp.tool() 与 @mcp.tool(meta=...) 两种形态；唯一权威为磁盘源码，
    不依赖 mcp 包安装与 FastMCP 装配。
    """
    total = 0
    for name in sorted(os.listdir(SERVER_TOOLS_DIR)):
        if not name.endswith(".py"):
            continue
        path = os.path.join(SERVER_TOOLS_DIR, name)
        with open(path, encoding="utf-8") as f:
            tree = ast.parse(f.read(), filename=path)
        for node in ast.walk(tree):
            if isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef)):
                total += sum(
                    1 for d in node.decorator_list if _is_mcp_tool_decorator(d)
                )
    return total


def _tool_category_counts():
    """按文件路径加载 server/tools/_categories.py，返回 [(key, title, tool_count)]。

    不经 server.tools 包导入（其 __init__ 依赖 FastMCP 运行时），仅加载该
    纯数据模块；dataclass 处理要求模块先注册进 sys.modules。
    """
    import importlib.util

    spec = importlib.util.spec_from_file_location(
        "_cw_arch_doc_tool_categories", CATEGORIES_PY
    )
    assert spec is not None and spec.loader is not None, (
        f"无法加载分类真相源: {CATEGORIES_PY}"
    )
    mod = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = mod
    try:
        spec.loader.exec_module(mod)
    finally:
        sys.modules.pop(spec.name, None)
    return [(cat.key, cat.title, len(cat.tools)) for cat in mod.TOOL_CATEGORIES]


def _assert_doc_mcp_tool_count_consistent(text, ast_count=None, category_counts=None):
    """严格结构化声明比对 + 代码实测比对：文档声明与代码 AST 双重门禁。

    1) 文档内部自洽（原有）：所有工具数声明与主分类表精确一致；
    2) 文档 ↔ 代码：声明总数 == server/tools/*.py AST @mcp.tool() 实测数
       （文档漂移在此拦截；ast_count 供负向样例注入模拟代码侧变化）；
    3) 逐分类：主分类表 [1]-[17] 行 MCP 工具数按分类标题绑定
       TOOL_CATEGORIES 逐项实测数（标题不符/重复/漏分类即失败）；
       [18]-[21] CLI 独有行 MCP 列必须为 "—"（category_counts 供负向样例注入）。

    返回已核实的声明总数；任意声明缺失/矛盾、表格突变、文档漂移一律
    AssertionError。
    """
    _, declared_mcp, _, _, mcp_sum, rows = _parse_mcp_tool_count_declarations(text)
    assert declared_mcp > 0, f"文档声明的 MCP 工具数必须为正数，实际 {declared_mcp}"
    assert sum(r[3] for r in rows) == mcp_sum == declared_mcp, (
        f"结构化表格 MCP 工具列求和 {mcp_sum} 与声明 {declared_mcp} 不一致"
    )
    # 2) 文档 ↔ 代码 AST 实测（文档漂移必报错）
    if ast_count is None:
        ast_count = _ast_mcp_tool_count()
    assert declared_mcp == ast_count, (
        f"文档声明 {declared_mcp} 个 MCP 工具，与 server/tools/*.py AST "
        f"@mcp.tool() 实测 {ast_count} 不一致（文档漂移，禁止用放宽断言掩盖）"
    )
    # 3) 逐分类双对齐（按分类标题绑定，防错位/漏项）
    if category_counts is None:
        category_counts = _tool_category_counts()
    by_title = {title: (key, count) for key, title, count in category_counts}
    assert len(by_title) == len(category_counts), "TOOL_CATEGORIES 分类标题重复"
    doc_rows = rows[: len(category_counts)]
    cli_only_rows = rows[len(category_counts):]
    seen = set()
    for num, title, _cli, mcp_count in doc_rows:
        clean = title.strip().strip("*").strip()
        assert clean in by_title, (
            f"主分类表第 {num} 行分类 {clean!r} 在 TOOL_CATEGORIES 中不存在"
        )
        assert clean not in seen, f"主分类表分类 {clean!r} 重复"
        seen.add(clean)
        key, expected = by_title[clean]
        assert mcp_count == expected, (
            f"主分类表第 {num} 行 {clean} MCP 工具数为 {mcp_count}，"
            f"与 TOOL_CATEGORIES[{key}] 实测 {expected} 不一致"
        )
    missing = [t for _, t, _ in category_counts if t not in seen]
    assert not missing, f"主分类表缺少 TOOL_CATEGORIES 分类: {missing}"
    for num, title, _cli, mcp_count in cli_only_rows:
        assert mcp_count == 0, (
            f"主分类表第 {num} 行 {title} 为 CLI 独有分类，MCP 列应为 '—'，"
            f"实际 {mcp_count}"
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


def test_doc_mcp_tool_count_matches_code_actual():
    """文档 MCP 工具数与代码 AST 实测、TOOL_CATEGORIES 逐分类三方双对齐（OBS003-F1）。

    历史：docs/architecture.md 曾滞后在 243，而 server/tools/*.py AST 实测
    257/258，旧断言只校验文档内部自洽，漂移无人发现（OBS003-R1-FOLLOWUP 遗留
    F1）。现文档已对齐 258，且本断言把「文档声明 == 分类表合计 == AST 实测」与
    「逐分类 == TOOL_CATEGORIES 实测」固化为门禁：未来新增工具漏改文档时本用例
    必须失败，而不是靠人工发现。
    """
    text = _read_arch_doc()
    declared = _assert_doc_mcp_tool_count_consistent(text)
    ast_count = _ast_mcp_tool_count()
    category_counts = _tool_category_counts()
    assert declared == ast_count == sum(n for _, _, n in category_counts), (
        f"三方总数不一致：文档声明 {declared} / AST 实测 {ast_count} / "
        f"TOOL_CATEGORIES 合计 {sum(n for _, _, n in category_counts)}"
    )


def test_doc_mcp_tool_count_rejects_ast_drift():
    """负向样例：文档自洽但代码 AST 实测前进（新增工具漏改文档）时必须报错。

    生产漂移形态（OBS003-F1）：代码新增工具后文档停在旧数，文档内部自洽未被
    破坏——只有「文档 ↔ 代码」比对能拦截。用 ast_count 注入模拟代码侧 +1，
    断言失败信息必须来自 AST 比对而非内部自洽。
    """
    real = _read_arch_doc()
    declared = _assert_doc_mcp_tool_count_consistent(real)  # 正向先过
    with pytest.raises(AssertionError) as exc_info:
        _assert_doc_mcp_tool_count_consistent(real, ast_count=declared + 1)
    assert "AST" in str(exc_info.value), (
        f"失败应来自文档↔代码 AST 比对，实际: {exc_info.value}"
    )


def test_doc_mcp_tool_count_rejects_category_drift():
    """负向样例：某分类实测数变化而文档表格未跟（逐分类漂移）时必须报错。"""
    real = _read_arch_doc()
    category_counts = _tool_category_counts()
    _assert_doc_mcp_tool_count_consistent(real)  # 正向先过
    drifted = list(category_counts)
    key0, title0, count0 = drifted[0]
    drifted[0] = (key0, title0, count0 + 1)
    with pytest.raises(AssertionError) as exc_info:
        _assert_doc_mcp_tool_count_consistent(real, category_counts=drifted)
    assert "TOOL_CATEGORIES" in str(exc_info.value), (
        f"失败应来自逐分类比对，实际: {exc_info.value}"
    )


def test_doc_mcp_tool_count_rejects_category_cell_mutation():
    """负向样例：真实文档文本的分类单元格此消彼长（总数不变）时必须报错。

    行 1 +1、行 2 -1：声明与表格求和保持 258、AST 比对也通过，只有逐分类
    绑定比对能拦截——证明逐分类断言不是总数比对的换皮。
    """
    real = _read_arch_doc()
    _, _, _, _, _, rows = _parse_mcp_tool_count_declarations(real)
    _, table_lines = _category_table_lines(real)
    assert len(rows) >= 2, "负样例构造失败：分类表数据行不足"
    row1, row2 = table_lines[2], table_lines[3]
    cells1 = [c.strip() for c in row1.strip().strip("|").split("|")]
    cells2 = [c.strip() for c in row2.strip().strip("|").split("|")]
    assert len(cells1) == 4 and len(cells2) == 4, "负样例构造失败：单元格数异常"
    up1 = "| " + " | ".join(
        [cells1[0], cells1[1], cells1[2], str(rows[0][3] + 1)]
    ) + " |"
    down2 = "| " + " | ".join(
        [cells2[0], cells2[1], cells2[2], str(rows[1][3] - 1)]
    ) + " |"
    mutated = real.replace(row1, up1, 1).replace(row2, down2, 1)
    assert mutated != real, "负样例构造失败：未定位到分类表前两行"
    with pytest.raises(AssertionError) as exc_info:
        _assert_doc_mcp_tool_count_consistent(mutated)
    assert "TOOL_CATEGORIES" in str(exc_info.value), (
        f"失败应来自逐分类比对，实际: {exc_info.value}"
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
