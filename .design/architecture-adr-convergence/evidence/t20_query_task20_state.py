# -*- coding: utf-8 -*-
"""查任务 20 的状态、steps 与最近事件、executor 活跃租约。"""
import json
import os
import sqlite3

conn = sqlite3.connect(
    f"file:{os.path.expanduser('~/.callwarden/governance.db')}?mode=ro", uri=True
)
conn.row_factory = sqlite3.Row
TASK_ID = "T-1796110768178-3a8e23cc"

task = conn.execute(
    "SELECT * FROM tasks WHERE id = ?",
    (TASK_ID,),
).fetchall()
print("TASK:", json.dumps([dict(r) for r in task], ensure_ascii=False, default=str, indent=1))

steps = conn.execute(
    "SELECT id, step_index, action, status, result FROM task_steps "
    "WHERE task_id = ? ORDER BY step_index",
    (TASK_ID,),
).fetchall()
print("STEPS:")
for r in steps:
    print(json.dumps(dict(r), ensure_ascii=False, default=str)[:400])

events = conn.execute(
    "SELECT event_id, from_status, to_status, reason_code, role, request_id, step_id, "
    "authoritative_timestamp FROM task_events WHERE task_id = ? "
    "ORDER BY monotonic_seq DESC LIMIT 5",
    (TASK_ID,),
).fetchall()
print("EVENTS (latest 5):")
for r in events:
    print(json.dumps(dict(r), ensure_ascii=False, default=str)[:400])

tables = [r[0] for r in conn.execute(
    "SELECT name FROM sqlite_master WHERE type='table'"
).fetchall()]
print("ALL TABLES:", tables)
lease_tables = [t for t in tables if "lease" in t.lower()]
for t in lease_tables:
    rows = conn.execute(f"SELECT * FROM {t} ORDER BY rowid DESC LIMIT 3").fetchall()
    print(f"LEASE TABLE {t}:")
    for r in rows:
        print(json.dumps(dict(r), ensure_ascii=False, default=str)[:600])
conn.close()
