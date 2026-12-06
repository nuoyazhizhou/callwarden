# -*- coding: utf-8 -*-
"""20.6-C2：tools_{semantic,security,summary}.py 死 compat handler 清理。

删除：_bind_readonly_db + _h_* handler + _XXX_COMPAT_SCOPE + 注册块 + compat_registry import。
保留：空常量 _XXX_READ_ONLY_METHODS = {}（tests 断言 == {}）。
"""
import io
import subprocess
import sys

ROOT = r"c:\git_work\callwarden\server\tools"

FILES = {
    "tools_task.py": ("_TASK", "任务组"),
    "tools_dependency_graph.py": ("_P2", "依赖图组"),
}

for fname, (tag, cname) in FILES.items():
    path = ROOT + "\\" + fname
    with io.open(path, "r", encoding="utf-8") as fh:
        lines = fh.readlines()

    text = "".join(lines)
    assert tag + "_COMPAT_SCOPE" in text, fname
    assert tag + "_READ_ONLY_METHODS: Dict[str, Any] = {}" in text, fname
    assert "_bind_readonly_db" in text, fname
    assert "from server.compat_registry import (" in text, fname

    # 1. handler 块起点（_XXX_COMPAT_SCOPE 行向上越过注释与一个空行）
    scope_i = next(i for i, l in enumerate(lines) if tag + "_COMPAT_SCOPE" in l)
    start = scope_i
    while start > 0:
        prev = lines[start - 1].strip()
        if prev.startswith("#") or prev == "":
            start -= 1
        else:
            break
    while lines[start].strip() == "":
        start += 1

    # 2. 空常量行
    const_i = next(i for i, l in enumerate(lines)
                   if tag + "_READ_ONLY_METHODS: Dict[str, Any] = {}" in l)
    assert const_i > scope_i, fname

    # 3. 注册块（常量后 if _XXX_READ_ONLY_METHODS: ... register_compat_routes(...)，含前置注释）
    if_i = None
    for i in range(const_i + 1, min(const_i + 8, len(lines))):
        if lines[i].strip().startswith("if " + tag + "_READ_ONLY_METHODS:"):
            if_i = i
            break
    assert if_i is not None, fname + " 注册块 if 未找到"
    del_start = if_i
    while del_start > const_i + 1 and lines[del_start - 1].strip().startswith("#"):
        del_start -= 1
    end = if_i
    depth = 0
    seen_call = False
    while end < len(lines):
        ln = lines[end]
        if "register_compat_routes(" in ln:
            seen_call = True
        depth += ln.count("(") - ln.count(")")
        if seen_call and depth <= 0:
            break
        end += 1
    assert seen_call and depth == 0, fname + " register_compat_routes 括号未配平"
    end += 1
    if end < len(lines) and lines[end].strip() == "":
        end += 1

    # 4. compat_registry import 块（含前置注释）
    imp_i = next(i for i, l in enumerate(lines)
                 if l.startswith("from server.compat_registry import ("))
    imp_start = imp_i
    while imp_start > 0 and lines[imp_start - 1].strip().startswith("#"):
        imp_start -= 1
    imp_end = imp_i
    depth = 0
    while imp_end < len(lines):
        depth += lines[imp_end].count("(") - lines[imp_end].count(")")
        if imp_end > imp_i and depth <= 0:
            break
        imp_end += 1
    assert lines[imp_end].strip() == ")", fname + " import 括号未配平"
    imp_end += 1
    if imp_end < len(lines) and lines[imp_end].strip() == "":
        imp_end += 1

    # 5. 自底向上删除
    del lines[del_start:end]
    retirement = (
        "# " + cname + "只读白名单：P0-COMPAT-v3 起清空，空常量保留供退役断言\n"
        "# 引用（tests/test_mcp_compat_tools_*_http_rpc.py 断言 == {}）。\n"
        "# 退役 handler、_bind_readonly_db、" + tag + "_COMPAT_SCOPE 与 compat_registry\n"
        "# 旧 import 已于 T-1796110768178-3a8e23cc（20.6-C2 本地模式退役）删除。\n"
    )
    lines[start:const_i] = [retirement]
    del lines[imp_start:imp_end]

    # 6. 删除后校验：死结构必须清零（只查代码行），空常量必须保留
    out = "".join(lines)
    code_lines = [l for l in out.splitlines() if not l.lstrip().startswith("#")]
    code_only = "\n".join(code_lines)
    for dead in ("_bind_readonly_db", "CompatCallContext", "SCOPE_WORKSPACE",
                 "register_compat_routes", "_h_", "_COMPAT_SCOPE ="):
        assert dead not in code_only, fname + " 残留: " + dead
    assert tag + "_READ_ONLY_METHODS: Dict[str, Any] = {}" in code_only, fname + " 常量丢失"
    assert "from server.compat_registry" not in code_only, fname

    with io.open(path, "w", encoding="utf-8", newline="") as fh:
        fh.write(out)
    r = subprocess.run([sys.executable, "-m", "py_compile", path],
                       capture_output=True, text=True)
    assert r.returncode == 0, fname + " py_compile 失败: " + r.stderr
    print("OK", fname)

print("DONE")
