import os
import sqlite3

HOME = os.path.expanduser("~")
GRAPH = os.path.join(HOME, ".callwarden", "graph.db")
conn = sqlite3.connect(f"file:{GRAPH}?mode=ro", uri=True)
try:
    tables = [r[0] for r in conn.execute(
        "SELECT name FROM sqlite_master WHERE type='table' ORDER BY name")]
    print(tables)
finally:
    conn.close()
