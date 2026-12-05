import os
import sqlite3

HOME = os.path.expanduser("~")
for path in (
    os.path.join(HOME, ".callwarden", "daemon", "registry.db"),
    os.path.join(HOME, ".callwarden", "registry.db"),
):
    print(f"== {path}")
    conn = sqlite3.connect(f"file:{path}?mode=ro", uri=True)
    try:
        rows = conn.execute(
            "SELECT workspace_instance_id, workspace_id, client_view_root, status "
            "FROM daemon_workspaces ORDER BY workspace_id DESC LIMIT 12"
        ).fetchall()
        for r in rows:
            print(r)
    except Exception as exc:
        print("ERR:", exc)
    finally:
        conn.close()
