# -*- coding: utf-8 -*-
"""20.3：删除 db_clone_detection.py 的两个 Rust 专用方法（634-740 行）。"""
import io

path = r"c:\git_work\callwarden\db\db_clone_detection.py"
with io.open(path, "r", encoding="utf-8", newline="") as f:
    lines = f.readlines()

# 校验边界（1 基 565-671 → 0 基 564..670）
assert lines[564].strip().startswith("def _detect_clone_pairs_via_rust("), lines[564]
assert lines[621].strip().startswith("def _persist_clone_pairs_result("), lines[621]
assert lines[669].strip() == "}", lines[669]
assert lines[670].strip() == "", lines[670]
assert lines[671].strip().startswith("def detect_clones("), lines[671]

del lines[564:671]

with io.open(path, "w", encoding="utf-8", newline="") as f:
    f.writelines(lines)
print("deleted OK; new total lines:", len(lines))
