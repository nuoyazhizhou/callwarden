import os
import sqlite3

HOME = os.path.expanduser("~")
GRAPH = os.path.join(HOME, ".callwarden", "graph.db")
conn = sqlite3.connect(f"file:{GRAPH}?mode=ro", uri=True)
try:
    for t in ("paths", "snapshot_entries", "blob_symbols"):
        cols = conn.execute(f"PRAGMA table_info({t})").fetchall()
        print(t, [(c[1], c[2]) for c in cols])
    print("paths sample:", conn.execute("SELECT * FROM paths LIMIT 3").fetchall())
    print("snapshot_entries sample:", conn.execute("SELECT * FROM snapshot_entries LIMIT 3").fetchall())
finally:
    conn.close()
