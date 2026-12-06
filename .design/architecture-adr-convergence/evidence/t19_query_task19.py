# -*- coding: utf-8 -*-
"""查任务 19 的步骤、合同与当前状态。"""
import json
import os
import sqlite3

conn = sqlite3.connect(
    f"file:{os.path.expanduser('~/.callwarden/governance.db')}?mode=ro", uri=True
)
conn.row_factory = sqlite3.Row
TASK_ID = "T-1796110677931-37641a54"
task = conn.execute(
    "SELECT id, title, status, description FROM tasks WHERE id = ?",
    (TASK_ID,),
).fetchone()
steps = conn.execute(
    "SELECT * FROM task_steps WHERE task_id = ? ORDER BY step_index",
    (TASK_ID,),
).fetchall()
contracts = conn.execute(
    "SELECT contract_id, contract_hash, revision FROM task_contract_revisions "
    "WHERE task_id = ?",
    (TASK_ID,),
).fetchall()
conn.close()
print(json.dumps({
    "task": dict(task) if task else None,
    "steps": [dict(r) for r in steps],
    "contracts": [dict(r) for r in contracts],
}, ensure_ascii=False, indent=1, default=str))
