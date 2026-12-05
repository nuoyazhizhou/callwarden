# 预检：K 层 graph.db 最新 snapshot 是否覆盖对拍目标文件（只读）
import os
import sqlite3

HOME = os.path.expanduser("~")
GRAPH = os.path.join(HOME, ".callwarden", "graph.db")

TARGETS = [
    "rust_ext/src/daemon/graph_store/blob_store.rs",
    "rust_ext/src/daemon/workspace.rs",
    "rust_ext/src/cli/file_query.rs",
]

conn = sqlite3.connect(f"file:{GRAPH}?mode=ro", uri=True)
try:
    snap = conn.execute(
        "SELECT snapshot_id, repo_id FROM snapshots WHERE repo_id=1 ORDER BY snapshot_id DESC LIMIT 1"
    ).fetchone()
    print(f"latest snapshot: {snap}")
    snap_id = snap[0]
    for rel in TARGETS:
        row = conn.execute(
            """
            SELECT bp.parse_id, bp.status, COUNT(bs.local_id)
            FROM snapshot_entries se
            JOIN paths p ON se.path_id = p.path_id
            JOIN blob_parses bp ON bp.blob_id = se.blob_id
            LEFT JOIN blob_symbols bs ON bs.parse_id = bp.parse_id
            WHERE se.snapshot_id = ? AND p.rel_path = ?
            GROUP BY bp.parse_id, bp.status
            """,
            (snap_id, rel),
        ).fetchall()
        print(f"{rel}: {row}")
finally:
    conn.close()
