# -*- coding: utf-8 -*-
"""定位任务 20 绑定 workspace 的当前 snapshot_id（只读双库查询）。"""
import json
import os
import sqlite3

GOV = r"C:\Users\wanpi\.callwarden\governance.db"
CW = os.path.expanduser(r"~\.callwarden\callwarden.db")
TASK_ID = "T-1796110768178-3a8e23cc"

conn = sqlite3.connect(f"file:{GOV}?mode=ro", uri=True)
conn.row_factory = sqlite3.Row

bindings = conn.execute(
    "SELECT * FROM task_workspace_bindings WHERE task_id=?", (TASK_ID,)
).fetchall()
print("=== task_workspace_bindings（任务20）===")
for r in bindings:
    print(json.dumps(dict(r), ensure_ascii=False, default=str, indent=1))

for b in bindings:
    ws_id = b["workspace_id"]
    row = conn.execute("SELECT * FROM workspaces WHERE id=?", (ws_id,)).fetchone()
    if row:
        print(f"\n=== governance.workspaces id={ws_id} ===")
        print(json.dumps(dict(row), ensure_ascii=False, default=str, indent=1))

# 最近 authority capture（可能含 snapshot 信息）
caps = conn.execute(
    "SELECT workspace_capture_id, workspace_id, capture_revision, "
    "workspace_instance_id, client_view_root_hash, host_real_root_hash, "
    "authoritative_created_at FROM workspace_authority_captures "
    "ORDER BY workspace_id, capture_revision DESC LIMIT 10"
).fetchall()
print("\n=== workspace_authority_captures 最近10 ===")
for r in caps:
    print(json.dumps(dict(r), ensure_ascii=False, default=str))
conn.close()

conn2 = sqlite3.connect(f"file:{CW}?mode=ro", uri=True)
conn2.row_factory = sqlite3.Row
tables = [r[0] for r in conn2.execute(
    "SELECT name FROM sqlite_master WHERE type='table' AND ("
    "name LIKE '%snapshot%' OR name LIKE '%workspace%') ORDER BY name")]
for t in tables:
    cols = [c[1] for c in conn2.execute(f"PRAGMA table_info({t})")]
    print(f"\n=== callwarden.{t} 列: {cols} ===")
    rows = conn2.execute(f"SELECT * FROM {t} LIMIT 8").fetchall()
    for r in rows:
        print(json.dumps(dict(r), ensure_ascii=False, default=str)[:500])
conn2.close()
