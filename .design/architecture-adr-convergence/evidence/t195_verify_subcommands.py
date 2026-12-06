# -*- coding: utf-8 -*-
"""19.5 验证：解析 cli/main.py 中 _SUBCOMMANDS 集合字面量（避免包导入）。"""
import ast
import io

PATH = r"c:\git_work\callwarden\cli\main.py"

with io.open(PATH, "r", encoding="utf-8") as f:
    tree = ast.parse(f.read())

for node in ast.walk(tree):
    if isinstance(node, ast.Assign) and any(
            isinstance(t, ast.Name) and t.id == "_SUBCOMMANDS"
            for t in node.targets):
        els = node.value.elts
        names = [e.value for e in els if isinstance(e, ast.Constant)]
        print("count:", len(names))
        print("graph in set:", "graph" in names)
        break
