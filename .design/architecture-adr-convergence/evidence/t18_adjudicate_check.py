# -*- coding: utf-8 -*-
"""adjudicator 门禁核验（只读）：verdict、步骤状态、子任务状态。"""
import json
import os
import sqlite3

conn = sqlite3.connect(
    f"file:{os.path.expanduser('~/.callwarden/governance.db')}?mode=ro", uri=True
)
conn.row_factory = sqlite3.Row
TASK_ID = "T-1796110611001-a2144a64"

steps = conn.execute(
    "SELECT id, step_index, action, status FROM task_steps "
    "WHERE task_id = ? ORDER BY step_index",
    (TASK_ID,),
).fetchall()

verdicts = conn.execute(
    "SELECT verdict_id, phase, overall, step_id, reviewer_lease_id "
    "FROM task_verdicts WHERE task_id = ? ORDER BY event_id DESC LIMIT 3",
    (TASK_ID,),
).fetchall() if any(r[0] == "task_verdicts" for r in conn.execute(
    "SELECT name FROM sqlite_master WHERE type='table'")) else []

children = conn.execute(
    "SELECT id, title, status FROM tasks WHERE parent_id = ?",
    (TASK_ID,),
).fetchall()

status = conn.execute(
    "SELECT status FROM tasks WHERE id = ?", (TASK_ID,)
).fetchone()
conn.close()
print(json.dumps({
    "task_status": dict(status) if status else None,
    "steps": [dict(r) for r in steps],
    "verdicts": [dict(r) for r in verdicts],
    "children": [dict(r) for r in children],
}, ensure_ascii=False, indent=1, default=str))
