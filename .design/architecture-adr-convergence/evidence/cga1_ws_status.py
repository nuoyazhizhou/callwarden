import os
import sqlite3

HOME = os.path.expanduser("~")
REGISTRY = os.path.join(HOME, ".callwarden", "registry.db")
conn = sqlite3.connect(f"file:{REGISTRY}?mode=ro", uri=True)
try:
    rows = conn.execute(
        "SELECT workspace_instance_id, workspace_id, client_view_root, status, last_active_at "
        "FROM daemon_workspaces ORDER BY last_active_at DESC"
    ).fetchall()
    for r in rows:
        print(r)
finally:
    conn.close()
