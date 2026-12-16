# -*- coding: utf-8 -*-
"""生成 P3-F 八份提示词：A 组复用 P3-E B 组通用提示（仅换隔离标签），B 组仅替换动作探索说明为精确命令。"""
import os

P3E = r"C:\Users\wanpi\.codex\visualizations\2026\12\09\01a25a3e-2bb8-7f72-8c0d-c1d197dc56c8\P3-C\lead-followup\parallel-160c2c0b\P3-E\evidence\T-1797329714013-2c0b266c\prompts"
OUT = r"C:\Users\wanpi\.codex\visualizations\2026\12\09\01a25a3e-2bb8-7f72-8c0d-c1d197dc56c8\P3-C\lead-followup\context-followup-5995cee3\P3-F\evidence\T-1797374248418-25682cd4\prompts"

ROLES = ["planner", "executor", "reviewer", "adjudicator"]

GENERIC_EXPLORE = "可先用 actions 子命令查看动作清单；重复读取时带 --prior <上次回执>。"
PRECISE_EXPLORE = (
    "动作清单命令：python scripts/cw_context_session.py --enable actions --role <角色>\n"
    "正文读取命令：python scripts/cw_context_session.py --enable read --role <角色> --action <动作> --session <隔离标签> [--prior <本会话上次回执>]\n"
    "参数位置：--enable 与 --root 是顶层选项，必须写在 read/actions 子命令之前；--role、--action、--session、--prior 是子命令参数，必须写在子命令之后。"
    "重复读取时带 --prior <上次回执>。"
)

os.makedirs(OUT, exist_ok=True)
for role in ROLES:
    with open(os.path.join(P3E, f"{role}-B.txt"), encoding="utf-8") as f:
        base = f.read()
    # A 组：仅换隔离标签（唯一改动，工具无状态，标签仅隔离标识）
    a = base.replace(f"p3e-b-{role}-r1", f"p3f-a-{role}-r1")
    assert f"p3f-a-{role}-r1" in a and "p3e-" not in a
    # B 组：再替换动作探索说明为精确命令
    b = a.replace(f"p3f-a-{role}-r1", f"p3f-b-{role}-r1")
    assert GENERIC_EXPLORE in b
    b = b.replace(GENERIC_EXPLORE, PRECISE_EXPLORE)
    for name, text in ((f"{role}-A.txt", a), (f"{role}-B.txt", b)):
        with open(os.path.join(OUT, name), "w", encoding="utf-8", newline="") as f:
            f.write(text)
        print(name, len(text.encode("utf-8")), "bytes")
