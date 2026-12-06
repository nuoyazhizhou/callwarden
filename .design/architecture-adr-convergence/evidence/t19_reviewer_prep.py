# -*- coding: utf-8 -*-
"""Reviewer 复核数据准备：任务 19 各 step report 事件 request_id + 领 reviewer 租约。"""
import json
import os
import sqlite3
import sys

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.dirname(
    os.path.dirname(os.path.dirname(os.path.abspath(__file__)))))))

from callwarden.server.daemon_client import get_daemon_client  # noqa: E402

TASK_ID = "T-1796110677931-37641a54"
GOV = r"C:\Users\wanpi\.callwarden\governance.db"

IDENTITY = {
    "agent_id": "trae-reviewer",
    "agent_instance_id": "inst-1793414579172-rev",
    "session_id": "sess-1793414579172-rev",
    "model_id": "DeepSeek-V4.1-Flash",
    "role": "reviewer",
}

conn = sqlite3.connect(f"file:{GOV}?mode=ro", uri=True)
tables = [r[0] for r in conn.execute(
    "SELECT name FROM sqlite_master WHERE type='table' AND name LIKE '%event%'")]
print("event tables:", tables)
for t in tables:
    cols = [c[1] for c in conn.execute(f"PRAGMA table_info({t})")]
    print(f"{t}: {cols}")
    try:
        rows = conn.execute(
            f"SELECT * FROM {t} WHERE task_id=? ORDER BY event_id", (TASK_ID,)).fetchall()
    except Exception as e:
        try:
            rows = conn.execute(
                f"SELECT * FROM {t} WHERE task_id=? ORDER BY id", (TASK_ID,)).fetchall()
        except Exception as e2:
            print("  查询失败:", e2)
            continue
    for r in rows:
        d = dict(zip(cols, r))
        et = str(d.get("event_type", d.get("kind", "")))
        if "report" in et or "handoff" in et:
            print(json.dumps(d, ensure_ascii=False, default=str)[:400])
conn.close()

client = get_daemon_client()
call_fn = getattr(client, "call", None) or getattr(client, "_rpc").call
result = call_fn("lease.acquire", {
    "task_id": TASK_ID,
    "role": "reviewer",
    "identity": IDENTITY,
    "ttl_seconds": 7200,
})
print("\nLEASE:", json.dumps(result, ensure_ascii=False, default=str)[:600])
