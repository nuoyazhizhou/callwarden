# -*- coding: utf-8 -*-
"""20.3：删除 test_clone_detection.py 中仅覆盖已删除 Rust 路径的测试（179-207 行）。"""
import io

path = r"c:\git_work\callwarden\tests\test_clone_detection.py"
with io.open(path, "r", encoding="utf-8", newline="") as f:
    lines = f.readlines()

# 校验边界（1 基 179-207 → 0 基 178..206）
assert lines[178].startswith("def test_detect_clones_uses_rust_groups_for_pair_contract("), lines[178]
assert lines[206].strip() == "db.close()", lines[206]
assert lines[207].strip() == "", lines[207]
assert lines[208].strip() == "", lines[208]
assert lines[209].startswith("def test_detect_clones_type3_modified():"), lines[209]

del lines[178:209]  # 连同测试间的两个空行

with io.open(path, "w", encoding="utf-8", newline="") as f:
    f.writelines(lines)
print("deleted OK; new total lines:", len(lines))
