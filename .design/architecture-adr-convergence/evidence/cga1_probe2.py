# CG-A1 对拍前置探查 2：registry.db daemon_workspaces / governance workspaces repo_id
import os
import sqlite3

home = os.path.expanduser("~")
reg = os.path.join(home, ".callwarden", "registry.db")
gov = os.path.join(home, ".callwarden", "governance.db")

print("registry exists:", os.path.exists(reg))
if os.path.exists(reg):
    conn = sqlite3.connect(f"file:{reg}?mode=ro", uri=True)
    cols = conn.execute("PRAGMA table_info(daemon_workspaces)").fetchall()
    print("daemon_workspaces cols:", [(c[1], c[2]) for c in cols])
    rows = conn.execute(
        "SELECT workspace_id, workspace_instance_id, snapshot_id, owner_uid, host_real_root, client_view_root, status FROM daemon_workspaces"
    ).fetchall()
    for r in rows[:20]:
        print("ws row:", r)
    conn.close()

conn = sqlite3.connect(f"file:{gov}?mode=ro", uri=True)
rows = conn.execute(
    "SELECT id, name, root_path, repo_id, base_snapshot_id, workspace_instance_id, status, kind FROM workspaces"
).fetchall()
for r in rows[:20]:
    print("gov ws:", r)
conn.close()
