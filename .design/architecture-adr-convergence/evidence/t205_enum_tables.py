# -*- coding: utf-8 -*-
"""只读枚举 governance.db 全部表名与 snapshot 相关表结构。"""
import sqlite3

DB = r"C:\Users\wanpi\.callwarden\governance.db"

conn = sqlite3.connect(f"file:{DB}?mode=ro", uri=True)
tables = [r[0] for r in conn.execute(
    "SELECT name FROM sqlite_master WHERE type='table' ORDER BY name")]
print("=== 全部表 ===")
print("\n".join(tables))

for t in tables:
    low = t.lower()
    if "snapshot" in low or "daemon" in low or "workspace" in low:
        print(f"\n=== {t} 列 ===")
        cols = conn.execute(f"PRAGMA table_info({t})").fetchall()
        for c in cols:
            print(f"  {c[1]} ({c[2]})")
        n = conn.execute(f"SELECT COUNT(*) FROM {t}").fetchone()[0]
        print(f"  行数: {n}")
conn.close()
