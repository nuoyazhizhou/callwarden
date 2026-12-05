#!/usr/bin/env python3
"""只读查询任务事件明细（确认 snapshot_id 来源事件）。"""
import os
import sqlite3

HOME = os.path.expanduser("~")
conn = sqlite3.connect(f"file:{HOME}/.callwarden/governance.db?mode=ro", uri=True)
TASK_ID = "T-1796108999469-6b442af4-sub-1"
cols = [r[1] for r in conn.execute("PRAGMA table_info(task_events)")]
print(f"cols={cols}")
rows = conn.execute(
    "SELECT * FROM task_events WHERE task_id = ? ORDER BY rowid DESC LIMIT 8", (TASK_ID,)
).fetchall()
for r in rows:
    d = dict(zip(cols, r))
    keep = {k: v for k, v in d.items() if k in (
        "id", "event_type", "event_kind", "actor_role", "snapshot_id",
        "request_id", "created_at", "step_id", "outcome")}
    print(keep)
conn.close()
