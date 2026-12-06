# -*- coding: utf-8 -*-
"""验收 #6 前置基线：governance repo_id + 当前 graph.db snapshot 状态 + K 层计数。"""
import json
import os
import sqlite3
import sys

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.dirname(
    os.path.dirname(os.path.dirname(os.path.abspath(__file__)))))))

from callwarden.server.daemon_client import get_daemon_client  # noqa: E402

client = get_daemon_client()


def call_rpc(method, params):
    if getattr(client, "is_http_client", False) and hasattr(client, "call_with_autostart"):
        return client.call_with_autostart(method, params)
    call = getattr(client, "call", None) or getattr(client, "_rpc").call
    return call(method, params)


HOME = os.path.expanduser("~")
ROOT = r"c:\git_work\callwarden"


def norm(p):
    return p.replace("\\\\?\\", "").replace("/", "\\").lower()


reg = sqlite3.connect(f"file:{HOME}/.callwarden/daemon/registry.db?mode=ro", uri=True)
ws_rows = reg.execute(
    "SELECT workspace_instance_id, client_view_root FROM daemon_workspaces WHERE status='active'"
).fetchall()
reg.close()
ws = next(w for w, r in ws_rows if r and norm(r) == norm(ROOT))

gov = sqlite3.connect(f"file:{HOME}/.callwarden/governance.db?mode=ro", uri=True)
gw = gov.execute(
    "SELECT id, repo_id, root_path, status FROM workspaces WHERE repo_id IS NOT NULL"
).fetchall()
gov.close()
matched = sorted(
    [r for r in gw if norm(r[2]) == norm(ROOT)],
    key=lambda r: (0 if r[3] == "active" else 1, r[0]),
)
gov_ws_id, repo_id, _, status = matched[0]

graph = sqlite3.connect(f"file:{HOME}/.callwarden/graph.db?mode=ro", uri=True)
snaps = graph.execute(
    "SELECT snapshot_id, repo_id FROM snapshots WHERE repo_id = ? ORDER BY snapshot_id DESC LIMIT 3",
    (repo_id,),
).fetchall()
tables = [r[0] for r in graph.execute(
    "SELECT name FROM sqlite_master WHERE type='table' ORDER BY name"
)]
graph.close()

status_res = call_rpc("query.status", {"workspace_instance_id": ws})
print(json.dumps({
    "workspace_instance_id": ws,
    "governance_workspace_id": gov_ws_id,
    "repo_id": repo_id,
    "governance_status": status,
    "graph_snapshots_top3": snaps,
    "graph_tables": tables,
    "k_file_count": status_res.get("file_count"),
    "rpc_status": status_res.get("status"),
}, ensure_ascii=False, indent=1, default=str))
