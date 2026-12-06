# -*- coding: utf-8 -*-
"""核对 K 层 file_count=1381 的口径：旧表按 root_path 匹配的计数 + git 跟踪的语言文件数。"""
import os
import sqlite3
import subprocess

HOME = os.path.expanduser("~")
LEGACY = os.path.join(HOME, ".callwarden", "callwarden.db")
ROOT = r"c:\git_work\callwarden"

conn = sqlite3.connect(f"file:{LEGACY}?mode=ro", uri=True)
try:
    rows = conn.execute(
        "SELECT fi.status, COUNT(*) FROM file_instances fi "
        "JOIN workspaces w ON fi.workspace_id = w.id "
        "GROUP BY fi.status"
    ).fetchall()
    print("legacy all-workspace status counts:", rows)
    # 按根路径匹配 callwarden 工作区
    ws_rows = conn.execute("SELECT id, root_path FROM workspaces").fetchall()
    ws_ids = [
        wid for wid, root in ws_rows
        if root.replace("\\\\?\\", "").replace("/", "\\").lower() == ROOT.lower()
    ]
    print("matching legacy workspace ids:", ws_ids)
    for wid in ws_ids:
        n_all = conn.execute(
            "SELECT COUNT(*) FROM file_instances WHERE workspace_id = ?", (wid,)
        ).fetchone()[0]
        n_active = conn.execute(
            "SELECT COUNT(*) FROM file_instances WHERE workspace_id = ? AND status = 'active'",
            (wid,),
        ).fetchone()[0]
        n_nonarch = conn.execute(
            "SELECT COUNT(*) FROM file_instances WHERE workspace_id = ? AND status != 'archived'",
            (wid,),
        ).fetchone()[0]
        print(f"ws {wid}: all={n_all} active={n_active} non_archived={n_nonarch}")
finally:
    conn.close()

# git 跟踪的语言文件（解析器覆盖的扩展名）
exts = {".rs", ".py", ".ts", ".js", ".kt", ".go", ".java", ".c", ".cc", ".cpp",
        ".h", ".hpp", ".cs", ".rb", ".php", ".swift", ".scala", ".tf", ".ex", ".exs"}
out = subprocess.run(
    ["git", "-C", ROOT, "ls-files"], capture_output=True, text=True
).stdout.splitlines()
lang = [f for f in out if os.path.splitext(f)[1].lower() in exts]
print(f"git ls-files total={len(out)} lang_files={len(lang)}")
