# -*- coding: utf-8 -*-
"""20.3：按行号删除 db_evolution.py 的 _defect_correlation_via_rust（452-591 行）。"""
import io

path = r"c:\git_work\callwarden\db\db_evolution.py"
with io.open(path, "r", encoding="utf-8", newline="") as f:
    lines = f.readlines()

# 校验边界（1 基行号 452-591 → 0 基 451..590）
assert lines[451].strip().startswith("def _defect_correlation_via_rust("), lines[451]
assert lines[589].strip() == "return None", lines[589]
assert lines[590].strip() == "", lines[590]
assert lines[591].strip().startswith("def get_defect_correlation_by_qn("), lines[591]

del lines[451:591]  # 删除方法体 + 尾随空行，保留下一方法前无多余空行

with io.open(path, "w", encoding="utf-8", newline="") as f:
    f.writelines(lines)
print("deleted OK; new total lines:", len(lines))
