#!/usr/bin/env python3
"""跨库 SQL 静态扫描门禁（tasks.md 9.3 / Req 4.7）。

扫描 Rust daemon（``rust_ext/src/daemon/**`` 与 ``rust_ext/src/bin/**``）中的
SQL 字符串字面量，凡**同一 SQL 字面量**内同时出现 G 层表名与 K 层表名（即一
条 SQL 试图同时读写 ``governance.db`` 与 ``graph.db`` 两侧的表——在单连接/跨
ATTACH 场景下诱导跨库事务）即视为违例；违例必须登记入 :data:`ALLOWED_CROSS_DB`
（带理由），未登记的违例使脚本以非零码退出（CI 门禁）。

表分类清单（G/K/H/O）从 Rust 分类常量
``rust_ext/src/daemon/migration/table_classification.rs`` **动态提取**（
``pub const LAYER_<L>_<NAME>: &[&str] = &[...]``），与 7.2 分类单一真相源同步，
避免 Python 侧硬编码清单漂移。

用法::

    python scripts/ci/check_cross_db_sql.py [--root PATH] [--json] [--self-test]

- exit 0：无未登记违例（含全部豁免）；
- exit 1：存在未登记违例（逐条打印文件/行/G 表/K 表/片段）。

扫描语义：
- SQL 字面量判定：字面量内含 SQL 关键词（SELECT/INSERT/UPDATE/DELETE/CREATE/
  ATTACH/REPLACE/PRAGMA，大小写不敏感）；
- ``rust_ext/src/daemon/migration/``：迁移工具只读复制/分类用途（8.1 split 以
  ``ATTACH ... mode=ro`` 只读读取旧库，不构成运行时跨库事务）；
- ``governance_store/graph_access.rs``：外键守卫对治理表名做**文本匹配**
  （9.1 ensure_no_governance_foreign_keys），不是 SQL 执行。
"""

from __future__ import annotations

import argparse
import json
import re
import sys
from dataclasses import dataclass
from pathlib import Path

# ============================================
# 默认参数
# ============================================

DEFAULT_ROOT = Path(__file__).resolve().parent.parent.parent  # 仓库根
CLASSIFICATION_RS = (
    "rust_ext/src/daemon/migration/table_classification.rs"
)
SCAN_DIRS = ["rust_ext/src/daemon", "rust_ext/src/bin"]

SQL_KEYWORDS = re.compile(
    r"\b(SELECT|INSERT|UPDATE|DELETE|CREATE|ATTACH|REPLACE|PRAGMA)\b", re.IGNORECASE
)

# SQL 执行路径豁免（前缀匹配；逐条登记理由，新增豁免须 reviewer 确认）。
# 两类来源（2026-12-02 首扫 26 处定性，见 task9-s9.3 证据）：
# A. 测试 fixture：在临时单测试库中建混合表（G+K 同库是测试形态，非运行时跨库）；
# B. 单库时代运行时查询遗留：旧权威单库 callwarden.db 中 JOIN G/K 表合法，
#    阶段 2+ 须拆分为两库查询（经 resolve 归并）——登记追踪，交 Planner 立待办。
ALLOWED_CROSS_DB: list[tuple[str, str]] = [
    (
        "rust_ext/src/daemon/migration/",
        "A|迁移工具只读复制/分类用途（ATTACH mode=ro 读旧库），不构成运行时跨库事务",
    ),
    (
        "rust_ext/src/daemon/governance_store/graph_access.rs",
        "A|外键守卫对治理表名做文本匹配（9.1），非 SQL 执行",
    ),
    (
        "rust_ext/src/daemon/cas_merge.rs",
        "A|CAS 合并测试 fixture 建混合库与旧形态存在性探测（sqlite_master IN 清单），非运行时",
    ),
    (
        "rust_ext/src/daemon/cli_handle_tests_handlers.rs",
        "A|CLI 测试 fixture 建混合库，非运行时",
    ),
    (
        "rust_ext/src/daemon/compat_native_handlers.rs",
        "A|兼容层测试 fixture 建混合库，非运行时",
    ),
    (
        "rust_ext/src/daemon/daemon_client_handlers.rs",
        "A|daemon client 测试 fixture 建混合库与 INSERT 种子数据，非运行时",
    ),
    (
        "rust_ext/src/daemon/diagnostics/workspace_distribution.rs",
        "A|诊断分布测试 fixture 建混合库，非运行时",
    ),
    (
        "rust_ext/src/daemon/snapshot_state.rs",
        "A|快照状态测试 fixture 建混合库，非运行时",
    ),
    (
        "rust_ext/src/bin/cw_cli.rs",
        "A|CLI 集成测试 fixture 建混合库，非运行时",
    ),
    (
        "rust_ext/src/daemon/fs_handlers.rs",
        "B|单库时代运行时查询遗留（write_grants JOIN file_instances）：阶段 2+ 拆分为两库查询，待办交 Planner（Req 4.7 收敛目标）",
    ),
    (
        "rust_ext/src/daemon/query_compat_handlers.rs",
        "B|单库时代兼容查询遗留（symbols JOIN workspaces 等 5 处）：阶段 2+ 拆分为两库查询并经 resolve 归并，待办交 Planner（Req 4.7 收敛目标）",
    ),
]

# ============================================
# 分类常量提取（单一真相源：table_classification.rs）
# ============================================

_CONST_RE = re.compile(
    r"pub\s+const\s+(LAYER_(?:G|K|H|O)_[A-Z0-9_]+)\s*:\s*&\[&str\]\s*=\s*&\[",
)

_STRING_RE = re.compile(r'"((?:[^"\\]|\\.)*)"')


def extract_classified_tables(classification_rs: Path) -> dict[str, set[str]]:
    """从 table_classification.rs 提取层级 → 表名集合。

    形态::

        pub const LAYER_G_TASKS: &[&str] = &[
            "tasks",
            "task_steps",
        ];
    """
    text = classification_rs.read_text(encoding="utf-8")
    tables: dict[str, set[str]] = {"G": set(), "K": set(), "H": set(), "O": set()}
    lines = text.splitlines()
    current: str | None = None
    for line in lines:
        match = _CONST_RE.search(line)
        if match:
            current = match.group(1).split("_", 2)[1]  # LAYER_G_TASKS → G
            assert current in tables, f"未知层级标记: {current}"
            continue
        if current is not None:
            if "]" in line and "pub" not in line:
                current = None
                continue
            for value in _STRING_RE.findall(line):
                tables[current].add(value)
    missing = {layer for layer in ("G", "K") if not tables[layer]}
    if missing:
        raise SystemExit(
            f"E_CLASSIFICATION_EXTRACT: {'/'.join(sorted(missing))} 层常量提取为空，"
            f"检查 {classification_rs} 形态是否漂移"
        )
    return tables


# ============================================
# Rust 字符串字面量提取（状态机：普通 "..." 与 r#"..."#）
# ============================================

@dataclass
class Literal:
    path: str
    line: int
    text: str


def extract_string_literals(rs_text: str, rel_path: str) -> list[Literal]:
    """提取 Rust 源中的字符串字面量（含多行 raw 字符串），返回 (文件, 起始行, 内容)。

    状态机覆盖：普通 ``"..."``（带 ``\\`` 转义）、raw ``r#"..."#``（含 ``r`` 后
    任意个 ``#``）；跳过行注释与块注释；字符字面量 ``'x'`` 不处理（不影响
    SQL 判定的宽松性）。
    """
    literals: list[Literal] = []
    i = 0
    n = len(rs_text)
    line = 1
    while i < n:
        ch = rs_text[i]
        if ch == "\n":
            line += 1
            i += 1
            continue
        # 注释
        if ch == "/" and i + 1 < n:
            nxt = rs_text[i + 1]
            if nxt == "/":
                while i < n and rs_text[i] != "\n":
                    i += 1
                continue
            if nxt == "*":
                i += 2
                depth = 1
                while i < n and depth:
                    if rs_text.startswith("/*", i):
                        depth += 1
                        i += 2
                    elif rs_text.startswith("*/", i):
                        depth -= 1
                        i += 2
                    else:
                        if rs_text[i] == "\n":
                            line += 1
                        i += 1
                continue
        # raw 字符串 r#"..."# / r##"..."##
        if ch == "r" and i + 1 < n and rs_text[i + 1] == "#":
            hashes = 0
            j = i + 1
            while j < n and rs_text[j] == "#":
                hashes += 1
                j += 1
            if j < n and rs_text[j] == '"':
                start_line = line
                j += 1
                end_marker = '"' + "#" * hashes
                k = rs_text.find(end_marker, j)
                if k == -1:
                    break  # 未闭合 raw 串：交由 rustc 报错，扫描器不吞
                content = rs_text[j:k]
                line += content.count("\n")
                literals.append(Literal(rel_path, start_line, content))
                i = k + len(end_marker)
                continue
        # 普通字符串 "..."（带转义）
        if ch == '"':
            start_line = line
            j = i + 1
            buf: list[str] = []
            while j < n:
                c = rs_text[j]
                if c == "\\" and j + 1 < n:
                    nxt = rs_text[j + 1]
                    if nxt == "n":
                        buf.append("\n")
                        line += 1
                    elif nxt == '"':
                        buf.append('"')
                    else:
                        buf.append(nxt)
                    j += 2
                    continue
                if c == '"':
                    break
                if c == "\n":
                    line += 1
                buf.append(c)
                j += 1
            literals.append(Literal(rel_path, start_line, "".join(buf)))
            i = j + 1
            continue
        # 字符字面量 'x'（跳过，防止 ' 内含引号干扰）——只跳过单行简单形态
        if ch == "'" and i + 2 < n and rs_text[i + 2] == "'":
            i += 3
            continue
        i += 1
    return literals


# ============================================
# 扫描
# ============================================

@dataclass
class Violation:
    path: str
    line: int
    g_tables: list[str]
    k_tables: list[str]
    snippet: str


def word_present(text_lower: str, table: str) -> bool:
    """词边界匹配表名（snake_case 标识符，避免子串误命中）。"""
    return re.search(r"(?<![A-Za-z0-9_])" + re.escape(table) + r"(?![A-Za-z0-9_])", text_lower) is not None


def scan_tree(root: Path) -> tuple[list[Violation], list[Violation], int]:
    """返回 (未登记违例, 已豁免违例, 扫描的 SQL 字面量数)。"""
    classification = root / CLASSIFICATION_RS
    tables = extract_classified_tables(classification)
    g_tables = sorted(tables["G"])
    k_tables = sorted(tables["K"])

    unregistered: list[Violation] = []
    waived: list[Violation] = []
    scanned = 0

    for scan_dir in SCAN_DIRS:
        base = root / scan_dir
        if not base.exists():
            continue
        for rs_file in sorted(base.rglob("*.rs")):
            rel = rs_file.relative_to(root).as_posix()
            text = rs_file.read_text(encoding="utf-8", errors="replace")
            for literal in extract_string_literals(text, rel):
                if not SQL_KEYWORDS.search(literal.text):
                    continue
                scanned += 1
                lower = literal.text.lower()
                hit_g = [t for t in g_tables if word_present(lower, t)]
                hit_k = [t for t in k_tables if word_present(lower, t)]
                if not (hit_g and hit_k):
                    continue
                violation = Violation(
                    path=literal.path,
                    line=literal.line,
                    g_tables=hit_g,
                    k_tables=hit_k,
                    snippet=literal.text[:160].replace("\n", "\\n"),
                )
                if any(rel.startswith(prefix) for prefix, _ in ALLOWED_CROSS_DB):
                    waived.append(violation)
                else:
                    unregistered.append(violation)
    return unregistered, waived, scanned


# ============================================
# 入口
# ============================================

def self_test() -> None:
    """内置小样本自测：字面量提取 + 跨库判定 + 豁免匹配。"""
    import tempfile

    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        # 构造最小分类文件
        cls_dir = root / CLASSIFICATION_RS
        cls_dir.parent.mkdir(parents=True, exist_ok=True)
        cls_dir.write_text(
            'pub const LAYER_G_TASKS: &[&str] = &[\n    "tasks",\n    "task_steps",\n];\n'
            'pub const LAYER_K_GRAPH: &[&str] = &[\n    "symbols",\n];\n'
            "pub fn classify(table: &str) -> Option<Layer> {\n"
            '    match table {\n        "tasks" => Some(Layer::G),\n'
            '        "symbols" => Some(Layer::K),\n        _ => None,\n    }\n}\n',
            encoding="utf-8",
        )
        tables = extract_classified_tables(cls_dir)
        assert tables["G"] == {"tasks", "task_steps"}, tables
        assert tables["K"] == {"symbols"}, tables

        # 构造最小 daemon rs：一条跨库 SQL（未登记）+ 一条单库 SQL + 注释内 SQL + raw 串
        src = root / "rust_ext/src/daemon/fake.rs"
        src.parent.mkdir(parents=True, exist_ok=True)
        src.write_text(
            'fn a() {\n'
            '    // 跨库注释 SELECT FROM tasks JOIN symbols（应忽略）\n'
            '    let cross = "SELECT * FROM tasks t JOIN symbols s ON t.id = s.id";\n'
            '    let ok = "SELECT COUNT(*) FROM tasks";\n'
            '    let raw = r#"INSERT INTO symbols SELECT * FROM tasks"#;\n'
            '}\n',
            encoding="utf-8",
        )
        ALLOWED_CROSS_DB.clear()
        unreg, waived, scanned = scan_tree(root)
        assert scanned == 3, scanned  # 注释内不计
        assert len(unreg) == 2, unreg  # cross + raw 均跨库
        assert len(waived) == 0
        assert {v.path for v in unreg} == {"rust_ext/src/daemon/fake.rs"}

        # 登记豁免后通过
        ALLOWED_CROSS_DB.append(("rust_ext/src/daemon/fake.rs", "自测豁免"))
        unreg, waived, _ = scan_tree(root)
        assert len(unreg) == 0
        assert len(waived) == 2

    print("self-test: OK")


def main() -> int:
    parser = argparse.ArgumentParser(description="跨库 SQL 静态扫描门禁（Req 4.7）")
    parser.add_argument("--root", type=Path, default=DEFAULT_ROOT, help="仓库根")
    parser.add_argument("--json", action="store_true", help="JSON 输出")
    parser.add_argument("--self-test", action="store_true", help="运行内置自测")
    args = parser.parse_args()

    if args.self_test:
        self_test()
        return 0

    root = args.root.resolve()
    unregistered, waived, scanned = scan_tree(root)

    if args.json:
        print(
            json.dumps(
                {
                    "scanned_sql_literals": scanned,
                    "unregistered": [vars(v) for v in unregistered],
                    "waived": [vars(v) for v in waived],
                    "allowed_prefixes": [p for p, _ in ALLOWED_CROSS_DB],
                },
                ensure_ascii=False,
                indent=2,
            )
        )
    else:
        print(f"扫描 SQL 字面量: {scanned}")
        print(f"豁免（已登记）: {len(waived)}")
        for prefix, reason in ALLOWED_CROSS_DB:
            print(f"  - {prefix}: {reason}")
        print(f"未登记违例: {len(unregistered)}")
        for v in unregistered:
            print(f"  {v.path}:{v.line} G={v.g_tables} K={v.k_tables}")
            print(f"    {v.snippet}")

    if unregistered:
        print(
            "E_CROSS_DB_SQL: 存在未登记的跨库 SQL（G 层与 K 层表名同现），"
            "违反 Req 4.7；确属必要请在 ALLOWED_CROSS_DB 登记理由并交 reviewer 确认",
            file=sys.stderr,
        )
        return 1
    print("OK: 无未登记跨库 SQL")
    return 0


if __name__ == "__main__":
    sys.exit(main())
