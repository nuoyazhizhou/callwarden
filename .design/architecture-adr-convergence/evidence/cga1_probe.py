# CG-A1 对拍前置探查：governance workspaces 列 / graph 表清单 / overlay 分布
import os
import sqlite3

home = os.path.expanduser("~")
gov = os.path.join(home, ".callwarden", "governance.db")
graph = os.path.join(home, ".callwarden", "graph.db")

conn = sqlite3.connect(f"file:{gov}?mode=ro", uri=True)
cols = conn.execute("PRAGMA table_info(workspaces)").fetchall()
print("workspaces cols:", [(c[1], c[2]) for c in cols])
conn.close()

g = sqlite3.connect(f"file:{graph}?mode=ro", uri=True)
tables = [r[0] for r in g.execute("SELECT name FROM sqlite_master WHERE type='table'")]
print("graph tables:", tables)
rows = g.execute(
    "SELECT workspace_id, COUNT(*) FROM overlay_entries GROUP BY workspace_id ORDER BY 2 DESC LIMIT 10"
).fetchall()
print("overlay ws dist:", rows)
rows2 = g.execute(
    "SELECT COUNT(*), MIN(snapshot_id), MAX(snapshot_id) FROM snapshot_entries"
).fetchall()
print("snapshot_entries:", rows2)
rows3 = g.execute("SELECT COUNT(*) FROM snapshots").fetchall()
print("snapshots:", rows3)
cols3 = g.execute("PRAGMA table_info(snapshots)").fetchall()
print("snapshots cols:", [(c[1], c[2]) for c in cols3])
rows5 = g.execute("SELECT * FROM snapshots ORDER BY snapshot_id").fetchall()
for r in rows5:
    print("snap row:", r)
rows6 = g.execute(
    "SELECT snapshot_id, COUNT(*) FROM snapshot_entries GROUP BY snapshot_id"
).fetchall()
print("entries per snapshot:", rows6)
rows7 = g.execute(
    "SELECT p.rel_path, COUNT(*) FROM snapshot_entries se JOIN paths p ON p.path_id = se.path_id GROUP BY p.rel_path ORDER BY 2 DESC LIMIT 5"
).fetchall()
print("dup rel_path top:", rows7)
g.close()
