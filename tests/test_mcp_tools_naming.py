"""C8 Step #6: MCP 工具命名对齐 + 分组 + 文档测试。

覆盖：
- 所有 @mcp.tool() 都有 docstring
- 没有重名的工具
- 至少 100 个 @mcp.tool()
- 所有工具名符合前缀约定（get_/search_/list_/find_/detect_/import_/create_/
  delete_/update_/task_/rule_/audit_/gc_/lsp_/embed_/semantic_/project_/repo_/
  who_/cross_repo_/branch_/edit_/work_ 等已知前缀）
- server/mcp_server.py 中存在 12 个分类注释（[L1]-[L12]）
- docs/mcp_tools.md 包含 CLI↔MCP 映射对照表
- server/mcp_server.py 语法正确
- MCP 命名三方源审计：AST 注册集合 ↔ TP-08M 正式清单 ↔ 工具迁移矩阵
  （CT-07 B4a / ALT-B4-1 替代验收候选，见文件尾审计节）

审计依据（CT-07 B4a）：不再读取可选存在的 .mcp_audit.md——旧存在性检查
（test_mcp_audit_report_exists：缺件即 skip + "173"/"206" 裸子串断言）已按
ALT-B4-1 退役并做 nodeid 迁移。历史 .mcp_audit.md（173 个 @mcp.tool() 时代）
原件缺失如实记录于 evidence，不造旧报告、不把当前清单当历史证明；命名审计
以当前实源三方逐名比对为准。
"""

import ast
import copy
import json
import os
import py_compile
import re
from collections import Counter

import pytest

# 项目根目录
_PKG_PARENT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
_MCP_SERVER_PATH = os.path.join(_PKG_PARENT, "server", "mcp_server.py")
_MCP_TOOLS_DOC_PATH = os.path.join(_PKG_PARENT, "docs", "mcp_tools.md")


# ============================================
# 工具函数
# ============================================


def _parse_mcp_server():
    """解析 server/mcp_server.py 与 server/tools/*.py 源码，返回拼接的 AST 与源码。

    拆分后 @mcp.tool() 装饰器分布在 server/tools/ 功能域模块中，
    需合并扫描（拼接源码仅用于 AST 提取，行号偏移不影响断言）。
    """
    paths = [_MCP_SERVER_PATH]
    tools_dir = os.path.join(_PKG_PARENT, "server", "tools")
    if os.path.isdir(tools_dir):
        paths += [
            os.path.join(tools_dir, f)
            for f in sorted(os.listdir(tools_dir))
            if f.endswith(".py") and f != "__init__.py"
        ]
    sources = []
    for p in paths:
        with open(p, encoding="utf-8") as f:
            sources.append(f.read())
    source = "\n".join(sources)
    return ast.parse(source, filename=_MCP_SERVER_PATH), source


def _extract_mcp_tools(tree):
    """从 AST 中提取所有 @mcp.tool() 装饰的工具。

    遍历整棵 AST，找出带 `@mcp.tool()` 或 `@mcp.tool` 装饰器的 FunctionDef，
    返回 `list[(name, docstring, lineno)]`。
    """
    tools = []
    for node in ast.walk(tree):
        if not isinstance(node, ast.FunctionDef):
            continue
        has_mcp_tool = False
        for dec in node.decorator_list:
            # @mcp.tool() — Call(func=Attribute(attr='tool', value=Name(id='mcp')))
            if isinstance(dec, ast.Call):
                func = dec.func
                if (isinstance(func, ast.Attribute)
                        and func.attr == "tool"
                        and isinstance(func.value, ast.Name)
                        and func.value.id == "mcp"):
                    has_mcp_tool = True
                    break
            # @mcp.tool — Attribute(attr='tool', value=Name(id='mcp'))
            elif (isinstance(dec, ast.Attribute)
                    and dec.attr == "tool"
                    and isinstance(dec.value, ast.Name)
                    and dec.value.id == "mcp"):
                has_mcp_tool = True
                break
        if has_mcp_tool:
            doc = ast.get_docstring(node)
            tools.append((node.name, doc, node.lineno))
    return tools


# 允许的命名前缀（参考 .mcp_audit.md §2 + .cli_audit.md §4.3）。
# 包含动词前缀与模块前缀两类，凡以其中任一开头的工具名均视为合规。
_ALLOWED_PREFIXES = (
    # —— 动词前缀 ——
    "get_", "search_", "list_", "find_", "detect_", "import_", "create_",
    "delete_", "update_", "export_", "restore_", "run_", "record_",
    "register_", "build_", "refresh_", "propose_", "revert_", "generate_",
    "parse_", "rotate_", "link_", "prune_", "clear_", "ask_", "remove_",
    "set_", "review_", "test_", "merge_", "switch_", "diff_", "check_",
    "extract_", "resolve_", "cancel_", "submit_", "wait_",
    "compare_", "count_", "scan_",  # scan_ 用于 A14 scan_semgrep_incremental
    # —— 模块前缀 ——
    "task_", "gc_", "rule_", "audit_", "lsp_", "guardrail_", "file_",
    "work_", "defect_", "embed_", "semantic_", "project_", "repo_",
    "cross_repo_", "cross_", "blast_", "bootstrap_", "cleanup_",
    "evolution_", "churn_", "hotspot_", "who_", "branch_", "semgrep_",
    # P3/P4（2026-08）：身份认证/Assignment-Lease 安全体系新增前缀
    "publish_", "select_", "validate_", "lease_", "assignment_",
    # P1 Evidence Gate（2026-08）：append_evidence 工具（追加不可变证据）
    "append_",
    # ADR-S3 17.3 / RP-08：graph_model_* 与 query_write_audit_events 前缀
    "graph_", "query_",
)


def _prefix_of(name):
    """返回工具名的前缀（首个下划线之前含下划线），如 'get_stats' -> 'get_'。"""
    idx = name.find("_")
    if idx < 0:
        return ""
    return name[: idx + 1]


# ============================================
# 1. 所有 @mcp.tool() 都有 docstring
# ============================================


def test_all_mcp_tools_have_docstring():
    """所有 @mcp.tool() 装饰的函数都应有 docstring（供 MCP client 展示）。"""
    tree, _ = _parse_mcp_server()
    tools = _extract_mcp_tools(tree)
    assert tools, "未提取到任何 @mcp.tool() 工具"
    missing = [(name, line) for name, doc, line in tools if not doc]
    assert not missing, (
        f"以下 @mcp.tool() 工具缺少 docstring（共 {len(missing)} 个）: {missing[:10]}"
    )


# ============================================
# 2. 没有重名的工具
# ============================================


def test_no_duplicate_tool_names():
    """所有 @mcp.tool() 工具名应唯一，不允许重名（重名会导致后注册覆盖前者）。"""
    tree, _ = _parse_mcp_server()
    tools = _extract_mcp_tools(tree)
    names = [name for name, _, _ in tools]
    counts = Counter(names)
    duplicates = {name: cnt for name, cnt in counts.items() if cnt > 1}
    assert not duplicates, (
        f"发现重复的 MCP 工具名: {duplicates}"
    )


# ============================================
# 3. 至少 100 个 @mcp.tool()
# ============================================


def test_tool_count_at_least_100():
    """@mcp.tool() 工具总数应 ≥ 100（当前审计数 173，留有冗余）。"""
    tree, _ = _parse_mcp_server()
    tools = _extract_mcp_tools(tree)
    count = len(tools)
    assert count >= 100, (
        f"@mcp.tool() 工具数应 ≥ 100，实际 {count}"
    )


# ============================================
# 4. 所有工具名符合前缀约定
# ============================================


def test_naming_prefix_conventions():
    """所有工具名应以已知前缀（动词或模块前缀）开头。

    约定来源：.cli_audit.md §4.3 与 .mcp_audit.md §2。
    若出现未知前缀，需在此列表中补充，或修正工具命名。
    """
    tree, _ = _parse_mcp_server()
    tools = _extract_mcp_tools(tree)
    violations = []
    for name, _, line in tools:
        if not any(name.startswith(p) for p in _ALLOWED_PREFIXES):
            violations.append((name, line, _prefix_of(name)))
    assert not violations, (
        f"以下工具名不符合已知前缀约定（共 {len(violations)} 个），"
        f"需补充前缀或修正命名: {violations[:10]}"
    )


# ============================================
# 5. server/mcp_server.py 中存在 12 个分类注释
# ============================================


def test_category_comments_exist():
    """server/mcp_server.py 中存在 12 大类分组注释（[L1]-[L12] 标记）。

    分组注释格式形如 `# [L1] ...` / `# [L9+L2] ...`，
    覆盖 .cli_audit.md §2 定义的 12 个主分类。
    """
    _, source = _parse_mcp_server()
    # 匹配 [L1] / [L1+L2] / [L9+L2] 等标记，提取其中所有 L<数字>
    pattern = re.compile(r"\[L((?:\d+\+)*\d+)\]")
    found_categories = set()
    for match in pattern.finditer(source):
        for num_str in match.group(1).split("+"):
            found_categories.add(int(num_str))
    expected = set(range(1, 13))  # {1, 2, ..., 12}
    missing = expected - found_categories
    assert not missing, (
        f"server/mcp_server.py 中缺少以下分类的分组注释: {sorted(missing)}"
    )


# ============================================
# 6. docs/mcp_tools.md 包含 CLI↔MCP 映射对照表
# ============================================


def test_cli_to_mcp_mapping_table_in_docs():
    """docs/mcp_tools.md 应包含 CLI↔MCP 命名映射对照表章节（C8 Step #6 交付物）。"""
    with open(_MCP_TOOLS_DOC_PATH, encoding="utf-8") as f:
        content = f.read()
    # 章节标题
    assert "CLI↔MCP 命名映射对照表" in content, (
        "docs/mcp_tools.md 缺少 'CLI↔MCP 命名映射对照表' 章节"
    )
    # 至少包含若干 12 大类的子表标题（按主分类编号或名称）
    category_markers = [
        "Workspace & Database",
        "Query & Search",
        "Call Chain Analysis",
        "Task Orchestration",
    ]
    missing = [m for m in category_markers if m not in content]
    assert not missing, (
        f"docs/mcp_tools.md 映射表缺少以下分类章节: {missing}"
    )
    # 至少 30 条映射条目（`| cw` 开头的表格行）
    mapping_rows = re.findall(r"^\|\s*`cw ", content, flags=re.MULTILINE)
    assert len(mapping_rows) >= 30, (
        f"映射表条目应 ≥ 30 条，实际 {len(mapping_rows)} 条"
    )


# ============================================
# 7. server/mcp_server.py 语法正确
# ============================================


def test_python_syntax_ok():
    """server/mcp_server.py 与 server/tools/*.py 语法正确（py_compile 通过）。"""
    py_compile.compile(_MCP_SERVER_PATH, doraise=True)
    tools_dir = os.path.join(_PKG_PARENT, "server", "tools")
    if os.path.isdir(tools_dir):
        for f in sorted(os.listdir(tools_dir)):
            if f.endswith(".py"):
                py_compile.compile(os.path.join(tools_dir, f), doraise=True)


# ============================================
# 附：MCP 命名三方源审计（CT-07 B4a / ALT-B4-1 替代验收候选）
#
# 替代旧 test_mcp_audit_report_exists（.mcp_audit.md 存在性 + "173"/"206"
# 裸子串伪阳性断言，该节点已做 nodeid 迁移）。历史 .mcp_audit.md 原件缺失
# 如实记录，不造旧报告；本审计不读取 .mcp_audit.md，也不把当前计数冒充
# 历史事实。三方来源：
#   1. AST 注册集合（_parse_mcp_server + _extract_mcp_tools）
#   2. TP-08M 正式清单 docs/testing/manifests/mcp/mcp_tools.json（mcp-tools/v1）
#   3. 工具迁移矩阵 deliverables/software-company/tool_migration_matrix.json
# ============================================

_MCP_TOOLS_MANIFEST_PATH = os.path.join(
    _PKG_PARENT, "docs", "testing", "manifests", "mcp", "mcp_tools.json")
_TOOL_MIGRATION_MATRIX_PATH = os.path.join(
    _PKG_PARENT, "deliverables", "software-company", "tool_migration_matrix.json")
_AUDIT_TARGET_TOOL = "task_close"
_AUDIT_SHADOW_NAME = "task_close_shadow_copy"


def _type_brief(value):
    """紧凑类型+值摘要，用于差异明细（标量带原值，便于点明具体差异）。"""
    if isinstance(value, (dict, list)):
        return f"{type(value).__name__}(len={len(value)})"
    return f"{type(value).__name__}({value!r})"


def _finding(code, source, detail):
    """统一差异结构：{code, source, detail}，detail 必须点明来源与具体差异。"""
    return {"code": code, "source": source, "detail": detail}


def _load_json_text(text):
    """解析 JSON 文本；损坏文档返回 (None, CORRUPT_JSON finding)，不抛异常。"""
    try:
        return json.loads(text), []
    except ValueError as exc:
        return None, [_finding(
            "CORRUPT_JSON", "json_text", f"JSON 解析失败（损坏文档）: {exc}")]


def _load_json_file(path):
    """读取 JSON 文件；真实文件缺失/IO 错误原样抛出（硬失败不静默）。"""
    with open(path, encoding="utf-8") as fh:
        return _load_json_text(fh.read())


def _duplicate_map(names):
    """返回 {重复名: 出现次数}，仅含出现次数 > 1 的名字。"""
    return {name: cnt for name, cnt in Counter(names).items() if cnt > 1}


def _validate_formal_manifest(doc):
    """TP-08M 结构/类型/唯一性校验，返回 (names, findings)。

    names 仅收合法条目名；非法条目逐项记差异后跳过，不影响其余名称提取。
    """
    names, problems = [], []
    if not isinstance(doc, dict):
        return names, [_finding(
            "FORMAL_ROOT_NOT_OBJECT", "TP-08M",
            f"TP-08M 根节点必须是对象，实际: {_type_brief(doc)}"
            f"（纯数字报告等标量不接受）")]
    if doc.get("schema") != "mcp-tools/v1":
        problems.append(_finding(
            "FORMAL_SCHEMA_MISMATCH", "TP-08M",
            f"TP-08M schema 应为 mcp-tools/v1，实际: {doc.get('schema')!r}"))
    if doc.get("card") != "TP-08M":
        problems.append(_finding(
            "FORMAL_CARD_MISMATCH", "TP-08M",
            f"TP-08M card 应为 TP-08M，实际: {doc.get('card')!r}"))
    tools = doc.get("tools")
    if not isinstance(tools, list) or not tools:
        problems.append(_finding(
            "FORMAL_TOOLS_NOT_LIST", "TP-08M",
            f"TP-08M 缺少非空 tools 数组，实际: {_type_brief(tools)}"))
        return names, problems
    for idx, entry in enumerate(tools):
        if not isinstance(entry, dict):
            problems.append(_finding(
                "FORMAL_ENTRY_INVALID", "TP-08M",
                f"tools[{idx}] 必须是对象，实际: {_type_brief(entry)}"))
            continue
        name = entry.get("name")
        if not isinstance(name, str) or not name.strip():
            problems.append(_finding(
                "FORMAL_ENTRY_INVALID", "TP-08M",
                f"tools[{idx}] name 必须是非空字符串，实际: {name!r}"))
            continue
        names.append(name)
        schema = entry.get("inputSchema")
        if not isinstance(schema, dict) or not schema:
            problems.append(_finding(
                "FORMAL_EMPTY_INPUT_SCHEMA", "TP-08M",
                f"tools[{idx}] ({name}) inputSchema 必须是非空对象，"
                f"实际: {_type_brief(schema)}"))
    duplicates = _duplicate_map(names)
    if duplicates:
        problems.append(_finding(
            "DUPLICATE_IN_FORMAL", "TP-08M",
            f"TP-08M tools 存在重复名: {duplicates}"))
    declared_count = doc.get("tool_count")
    if (not isinstance(declared_count, int) or isinstance(declared_count, bool)
            or declared_count != len(names)):
        problems.append(_finding(
            "FORMAL_TOOL_COUNT_MISMATCH", "TP-08M",
            f"TP-08M tool_count={declared_count!r} 与实际合法 tools 数 {len(names)} 不符"))
    return names, problems


def _validate_matrix_manifest(doc):
    """迁移矩阵结构/类型/唯一性/total_tools 校验，返回 (names, findings)。"""
    names, problems = [], []
    if not isinstance(doc, dict):
        return names, [_finding(
            "MATRIX_ROOT_NOT_OBJECT", "tool_migration_matrix",
            f"迁移矩阵根节点必须是对象，实际: {_type_brief(doc)}")]
    tools = doc.get("tools")
    if not isinstance(tools, list) or not tools:
        problems.append(_finding(
            "MATRIX_TOOLS_NOT_LIST", "tool_migration_matrix",
            f"迁移矩阵缺少非空 tools 数组，实际: {_type_brief(tools)}"))
        return names, problems
    for idx, entry in enumerate(tools):
        if not isinstance(entry, dict):
            problems.append(_finding(
                "MATRIX_ENTRY_INVALID", "tool_migration_matrix",
                f"tools[{idx}] 必须是对象，实际: {_type_brief(entry)}"))
            continue
        name = entry.get("name")
        if not isinstance(name, str) or not name.strip():
            problems.append(_finding(
                "MATRIX_ENTRY_INVALID", "tool_migration_matrix",
                f"tools[{idx}] name 必须是非空字符串，实际: {name!r}"))
            continue
        names.append(name)
    duplicates = _duplicate_map(names)
    if duplicates:
        problems.append(_finding(
            "DUPLICATE_IN_MATRIX", "tool_migration_matrix",
            f"迁移矩阵 tools 存在重复名: {duplicates}"))
    declared_total = doc.get("total_tools")
    if (not isinstance(declared_total, int) or isinstance(declared_total, bool)
            or declared_total != len(names)):
        problems.append(_finding(
            "MATRIX_TOTAL_TOOLS_MISMATCH", "tool_migration_matrix",
            f"迁移矩阵 total_tools={declared_total!r} 与 tools 实际数 {len(names)} 不符"))
    return names, problems


def _audit_tool_naming(ast_names, formal_manifest, matrix_manifest):
    """CT-07 B4a 三方命名审计管线。

    先验结构、类型和唯一性（TP-08M schema/card/tool_count/非空 inputSchema、
    矩阵 total_tools、三方重复名），再逐名双向比较三方集合（禁止用计数代替
    集合），并核 task_handoff 三方在册。返回 findings 列表（每项
    {code, source, detail}）；空列表表示审计通过。
    """
    formal_names, formal_problems = _validate_formal_manifest(formal_manifest)
    matrix_names, matrix_problems = _validate_matrix_manifest(matrix_manifest)
    findings = formal_problems + matrix_problems

    ast_duplicates = _duplicate_map(ast_names)
    if ast_duplicates:
        findings.append(_finding(
            "DUPLICATE_IN_AST", "AST",
            f"AST 注册存在重复名: {ast_duplicates}"))

    ast_set = set(ast_names)
    formal_set = set(formal_names)
    matrix_set = set(matrix_names)

    # 三方逐名双向差集比较（AST ↔ TP-08M ↔ 迁移矩阵，逐对展开）
    pairwise = (
        (ast_set, formal_set, "AST 注册", "TP-08M",
         "MISSING_IN_FORMAL", "EXTRA_IN_FORMAL"),
        (ast_set, matrix_set, "AST 注册", "迁移矩阵",
         "MISSING_IN_MATRIX", "EXTRA_IN_MATRIX"),
        (formal_set, matrix_set, "TP-08M", "迁移矩阵",
         "FORMAL_NOT_IN_MATRIX", "MATRIX_NOT_IN_FORMAL"),
    )
    for left, right, left_label, right_label, missing_code, extra_code in pairwise:
        only_left = sorted(left - right)
        only_right = sorted(right - left)
        if only_left:
            findings.append(_finding(
                missing_code, right_label,
                f"{left_label} 有而 {right_label} 缺失 {len(only_left)} 名: {only_left}"))
        if only_right:
            findings.append(_finding(
                extra_code, right_label,
                f"{right_label} 有而 {left_label} 缺失 {len(only_right)} 名: {only_right}"))

    for label, names_set in (("AST 注册", ast_set), ("TP-08M", formal_set),
                             ("迁移矩阵", matrix_set)):
        if "task_handoff" not in names_set:
            findings.append(_finding(
                "TASK_HANDOFF_MISSING", label,
                f"{label} 缺少关键交接工具 task_handoff"))
    return findings


@pytest.fixture(scope="module")
def _naming_audit_sources():
    """一次性加载真实三方源；负例仅在其深拷贝上做内存变异，不写任何文件。"""
    tree, _ = _parse_mcp_server()
    ast_names = [name for name, _, _ in _extract_mcp_tools(tree)]
    formal_manifest, formal_load = _load_json_file(_MCP_TOOLS_MANIFEST_PATH)
    matrix_manifest, matrix_load = _load_json_file(_TOOL_MIGRATION_MATRIX_PATH)
    load_problems = formal_load + matrix_load
    assert not load_problems, f"三方源加载失败: {load_problems}"
    assert _AUDIT_TARGET_TOOL in {t["name"] for t in formal_manifest["tools"]}, (
        f"负例锚点 {_AUDIT_TARGET_TOOL} 不在 TP-08M")
    assert _AUDIT_TARGET_TOOL in {t["name"] for t in matrix_manifest["tools"]}, (
        f"负例锚点 {_AUDIT_TARGET_TOOL} 不在迁移矩阵")
    return ast_names, formal_manifest, matrix_manifest


def test_mcp_naming_audit_three_way_consistency(_naming_audit_sources):
    """当前命名审计：三方实源逐名双向一致（CT-07 B4a / ALT-B4-1）。

    断言 AST 注册集合 == TP-08M tools 名集合 == 迁移矩阵 tools 名集合，
    task_handoff 三方在册，TP-08M tool_count 与矩阵 total_tools 与实际一致，
    每个正式工具 inputSchema 非空；全程不读取也不依赖 .mcp_audit.md。
    """
    ast_names, formal_manifest, matrix_manifest = _naming_audit_sources
    findings = _audit_tool_naming(ast_names, formal_manifest, matrix_manifest)
    assert not findings, (
        f"MCP 命名三方审计发现 {len(findings)} 处不一致（首 3 条）: {findings[:3]}")

    # 关键事实显式复核（与审计管线互相印证；集合比较不以计数代替）
    ast_set = set(ast_names)
    formal_set = {t["name"] for t in formal_manifest["tools"]}
    matrix_set = {t["name"] for t in matrix_manifest["tools"]}
    assert ast_set == formal_set, f"AST 与 TP-08M 名称差集: {sorted(ast_set ^ formal_set)}"
    assert formal_set == matrix_set, (
        f"TP-08M 与迁移矩阵名称差集: {sorted(formal_set ^ matrix_set)}")
    assert ("task_handoff" in ast_set and "task_handoff" in formal_set
            and "task_handoff" in matrix_set)
    assert formal_manifest["tool_count"] == len(formal_set)
    assert matrix_manifest["total_tools"] == len(matrix_set)


def _negative_variant(variant, ast_names, formal_manifest, matrix_manifest):
    """构造内存负例变体，返回 (findings, [(code, 必须出现的差异片段), ...])。

    每个变体只在深拷贝上变异（树外内存参数化，不改白名单外文件）；审计必须
    明确失败并在差异明细中点明来源与具体差异（结构完整但同数换名也必须失败）。
    """
    formal = copy.deepcopy(formal_manifest)
    matrix = copy.deepcopy(matrix_manifest)
    target, fake = _AUDIT_TARGET_TOOL, _AUDIT_SHADOW_NAME
    formal_entry = next(t for t in formal["tools"] if t["name"] == target)
    if variant == "missing_formal_tool":
        formal["tools"] = [t for t in formal["tools"] if t["name"] != target]
        return (_audit_tool_naming(ast_names, formal, matrix),
                [("MISSING_IN_FORMAL", target)])
    if variant == "corrupted_json":
        _, load_findings = _load_json_text(
            '{"schema": "mcp-tools/v1", "card": "TP-08M", "tools": [')
        return (load_findings, [("CORRUPT_JSON", "JSON 解析失败")])
    if variant == "wrong_card":
        formal["card"] = "TP-99"
        return (_audit_tool_naming(ast_names, formal, matrix),
                [("FORMAL_CARD_MISMATCH", "TP-99")])
    if variant == "duplicate_formal_name":
        formal["tools"].append(copy.deepcopy(formal_entry))
        return (_audit_tool_naming(ast_names, formal, matrix),
                [("DUPLICATE_IN_FORMAL", target)])
    if variant == "matrix_missing_name":
        matrix["tools"] = [t for t in matrix["tools"] if t["name"] != target]
        return (_audit_tool_naming(ast_names, formal, matrix),
                [("MISSING_IN_MATRIX", target)])
    if variant == "same_count_rename":
        formal_entry["name"] = fake
        findings = _audit_tool_naming(ast_names, formal, matrix)
        assert len(formal["tools"]) == len(formal_manifest["tools"]), (
            "同数换名变体必须保持条目数不变（结构完整）")
        return (findings,
                [("MISSING_IN_FORMAL", target), ("EXTRA_IN_FORMAL", fake)])
    if variant == "empty_input_schema":
        formal_entry["inputSchema"] = {}
        return (_audit_tool_naming(ast_names, formal, matrix),
                [("FORMAL_EMPTY_INPUT_SCHEMA", target)])
    if variant == "forged_total_tools":
        matrix["total_tools"] = 999
        return (_audit_tool_naming(ast_names, formal, matrix),
                [("MATRIX_TOTAL_TOOLS_MISMATCH", "999")])
    if variant == "bare_number_report":
        parsed, load_findings = _load_json_text("258")
        assert not load_findings and parsed == 258, (
            "纯数字报告文本应能被 JSON 解析为标量（旧裸数字断言的伪阳性来源）")
        return (_audit_tool_naming(ast_names, parsed, matrix),
                [("FORMAL_ROOT_NOT_OBJECT", "258")])
    raise AssertionError(f"未知负例变体: {variant}")


@pytest.mark.parametrize("variant", [
    "missing_formal_tool",
    "corrupted_json",
    "wrong_card",
    "duplicate_formal_name",
    "matrix_missing_name",
    "same_count_rename",
    "empty_input_schema",
    "forged_total_tools",
    "bare_number_report",
])
def test_mcp_naming_audit_rejects_negative_variants(_naming_audit_sources, variant):
    """负例参数化：缺件、损坏、错误 card、重复/漏项、同数异名、无 schema、
    伪造总数、纯数字报告都必须明确失败并输出具体差异；禁止 skip/xfail。"""
    ast_names, formal_manifest, matrix_manifest = _naming_audit_sources
    findings, expectations = _negative_variant(
        variant, ast_names, formal_manifest, matrix_manifest)
    assert findings, f"负例 {variant} 必须被审计拒绝，实际 findings 为空"
    by_code = {}
    for item in findings:
        by_code.setdefault(item["code"], []).append(item["detail"])
    for code, fragment in expectations:
        assert code in by_code, (
            f"负例 {variant} 缺少预期差异码 {code}；实际差异码={sorted(by_code)}")
        joined = "\n".join(by_code[code])
        assert fragment in joined, (
            f"负例 {variant} 的 {code} 差异未点明具体内容 {fragment!r}: {joined}")


# ============================================
# 8. task_handoff 注册表一致性与 RPC 同构断言（REQ15-GOVHANDOFF-R6 / AC-R6-3）
# ============================================

_RPC_HANDOFF_RUST = os.path.join(
    _PKG_PARENT, "rust_ext", "src", "daemon", "task_collab_lifecycle.rs")
_CATEGORIES_SRC = os.path.join(_PKG_PARENT, "server", "tools", "_categories.py")


def _rpc_handoff_params():
    """从 daemon handle_task_handoff 提取权威 RPC 参数集合（单源，不硬编码）。"""
    with open(_RPC_HANDOFF_RUST, encoding="utf-8") as fh:
        src = fh.read()
    start = src.index("pub fn handle_task_handoff(")
    nxt = src.find("pub fn ", start + len("pub fn handle_task_handoff("))
    block = src[start:nxt if nxt >= 0 else len(src)]
    names = set(re.findall(r'text_field\("(\w+)"\)', block))
    names.add("step_id")
    names.update(("lease_token", "fencing_counter", "identity"))
    return names


def test_task_handoff_category_and_cli_mapping():
    """AC-R6-1: task_handoff 在 task 类别，CLI 映射同步且总数为 258。"""
    import importlib.util
    import sys

    spec = importlib.util.spec_from_file_location("_cw_r6_categories", _CATEGORIES_SRC)
    mod = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = mod
    spec.loader.exec_module(mod)
    task_cat = next(c for c in mod.TOOL_CATEGORIES if c.key == "task")
    assert "task_handoff" in task_cat.tools
    assert task_cat.tools.index("task_handoff") == task_cat.tools.index("task_close") + 1
    assert mod.TOOL_CLI_MAPPING["task_handoff"] == ("task handoff", "结构化交接")
    assert sum(len(c.tools) for c in mod.TOOL_CATEGORIES) == 258


def test_task_handoff_rpc_isomorphism_and_registration():
    """AC-R6-1/2/3: MCP 注册、参数契约与 RPC task.handoff 同构、PROTECTED_MUTATION。"""
    import asyncio

    mcp_pkg = pytest.importorskip("mcp.server.fastmcp")
    tools_mod = pytest.importorskip("callwarden.server.tools")

    tree, _ = _parse_mcp_server()
    tools = {name: doc for name, doc, _ in _extract_mcp_tools(tree)}
    assert "task_handoff" in tools
    doc = tools["task_handoff"]
    assert "cw task handoff" in doc
    assert "workspace" in doc.lower() and "R8" in doc

    fn = next(n for n in ast.walk(tree)
              if isinstance(n, ast.FunctionDef) and n.name == "task_handoff")
    assert {a.arg for a in fn.args.args} == _rpc_handoff_params()
    src = open(os.path.join(_PKG_PARENT, "server", "tools", "tools_task.py"),
               encoding="utf-8").read()
    fn_tree = ast.parse(src)
    fn_local = next(n for n in ast.walk(fn_tree)
                    if isinstance(n, ast.FunctionDef) and n.name == "task_handoff")
    body = ast.get_source_segment(src, fn_local) or ""
    assert "_route('task.handoff'" in body and "'PROTECTED_MUTATION'" in body
    for name in _rpc_handoff_params():
        assert f'"{name}": {name}' in body, f"未透传参数 {name}"

    async def collect():
        server = mcp_pkg.FastMCP("task-handoff-probe")
        tools_mod.register_all(server, profile="task")
        return await server.list_tools()

    registered = asyncio.run(collect())
    assert "task_handoff" in {t.name for t in registered}, (
        "task_handoff 未注册到 task profile")
    handoff_wire = next(t for t in registered if t.name == "task_handoff")
    props = set(handoff_wire.model_dump(by_alias=True, exclude_none=True)
                ["inputSchema"]["properties"])
    assert props == _rpc_handoff_params(), (
        f"wire 参数与 RPC task.handoff 不同构: {sorted(props ^ _rpc_handoff_params())}")
