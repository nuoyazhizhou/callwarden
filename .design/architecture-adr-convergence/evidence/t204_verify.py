# -*- coding: utf-8 -*-
"""20.4 收尾验证：snapshot_manager.py AST 残留检查 + 三文件汇总。"""
import ast
import sys

FILES = [
    r"c:\git_work\callwarden\server\daemon_protocol.py",
    r"c:\git_work\callwarden\server\metrics.py",
    r"c:\git_work\callwarden\server\snapshot_manager.py",
]

FORBIDDEN_TOKENS = {"callwarden_core", "PySnapshotCache", "PySnapshotManager",
                    "GraphStore", "_rust_", "_RUST_"}


def used_names(path):
    with open(path, "r", encoding="utf-8") as f:
        tree = ast.parse(f.read(), filename=path)
    names = set()
    for node in ast.walk(tree):
        if isinstance(node, ast.Import):
            for a in node.names:
                names.add(a.name.split(".")[0])
        elif isinstance(node, ast.ImportFrom):
            if node.module:
                names.add(node.module.split(".")[0])
            for a in node.names:
                names.add(a.name)
        elif isinstance(node, ast.Attribute):
            names.add(node.attr)
        elif isinstance(node, ast.Name):
            names.add(node.id)
    return names


ok = True
for path in FILES:
    names = used_names(path)
    hits = sorted(t for t in FORBIDDEN_TOKENS if t in names)
    status = "OK" if not hits else "RESIDUE: " + ",".join(hits)
    if hits:
        ok = False
    print(f"{path}: {status}")

# Optional/Any 使用情况（snapshot_manager 清理判断）
sm = r"c:\git_work\callwarden\server\snapshot_manager.py"
names = used_names(sm)
for probe in ("Optional", "Any", "Dict", "List"):
    print(f"snapshot_manager uses {probe}: {probe in names}")

sys.exit(0 if ok else 1)
