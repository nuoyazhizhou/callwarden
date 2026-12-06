# -*- coding: utf-8 -*-
"""19.5：按行区间删除 cli/main.py 的 _handle_graph 函数（L11193-11326）。"""
import io

PATH = r"c:\git_work\callwarden\cli\main.py"
START, END = 11193, 11326  # 1-based 闭区间：def _handle_graph 行 ~ return True 后空行

with io.open(PATH, "r", encoding="utf-8") as f:
    lines = f.readlines()

assert lines[START - 1].startswith("def _handle_graph"), lines[START - 1]
assert lines[END - 3].strip() == "return True", lines[END - 3]
assert lines[END - 2].strip() == "" and lines[END - 1].strip() == ""
assert lines[END].startswith("def _handle_config"), lines[END]

new = lines[:START - 1] + lines[END:]
with io.open(PATH, "w", encoding="utf-8", newline="") as f:
    f.writelines(new)
print(f"deleted lines {START}-{END}, {len(lines)} -> {len(new)} lines")
