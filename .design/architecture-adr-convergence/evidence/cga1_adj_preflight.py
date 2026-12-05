#!/usr/bin/env python3
"""只读核验 adjudicator 门禁：任务状态、steps、reviewer verdict、事件链。"""
import os
import sqlite3

HOME = os.path.expanduser("~")
conn = sqlite3.connect(f"file:{HOME}/.callwarden/governance.db?mode=ro", uri=True)
TASK_ID = "T-1796108999469-6b442af4-sub-1"

print("-- tasks")
for r in conn.execute("SELECT id, status, title FROM tasks WHERE id = ?", (TASK_ID,)):
    print(r)
print("-- steps")
scols = [r[1] for r in conn.execute("PRAGMA table_info(task_steps)")]
ord_col = "step_order" if "step_order" in scols else "seq" if "seq" in scols else "id"
for r in conn.execute(f"SELECT id, status FROM task_steps WHERE task_id = ? ORDER BY {ord_col}", (TASK_ID,)):
    print(r)
print("-- verdicts")
cols = [r[1] for r in conn.execute("PRAGMA table_info(task_verdict_events)")]
for r in conn.execute("SELECT * FROM task_verdict_events WHERE task_id = ? ORDER BY rowid DESC LIMIT 3", (TASK_ID,)):
    d = dict(zip(cols, r))
    keep = {k: v for k, v in d.items() if k in (
        "verdict_id", "task_id", "step_id", "phase", "overall", "role",
        "snapshot_id", "view_manifest_hash", "request_id", "submitted_at")}
    print(keep)
print("-- recent handoffs")
ecols = [r[1] for r in conn.execute("PRAGMA table_info(task_events)")]
for r in conn.execute("SELECT * FROM task_events WHERE task_id = ? ORDER BY rowid DESC LIMIT 5", (TASK_ID,)):
    d = dict(zip(ecols, r))
    keep = {k: v for k, v in d.items() if k in (
        "event_id", "from_status", "to_status", "reason_code", "role", "request_id", "step_id")}
    print(keep)
conn.close()
