# -*- coding: utf-8 -*-
"""只读查询任务 handoff 事件字段（governance.db task_events）。"""
import json
import os
import sqlite3
import sys

TASK_ID = sys.argv[1] if len(sys.argv) > 1 else "T-1796108999469-6b442af4-sub-1"
DB = os.path.expanduser("~/.callwarden/governance.db")

conn = sqlite3.connect(f"file:{DB}?mode=ro", uri=True)
conn.row_factory = sqlite3.Row
events = conn.execute(
    "SELECT event_id, reason_code, reason, actor_identity, agent_session_id, "
    "step_id, evidence_path, evidence_hash, request_id, role, snapshot_id "
    "FROM task_events WHERE task_id = ? AND reason_code LIKE '%handoff%' "
    "ORDER BY monotonic_seq",
    (TASK_ID,),
).fetchall()
conn.close()
for e in events:
    d = dict(e)
    print(json.dumps(d, ensure_ascii=False, indent=1, default=str))
    print("---")
