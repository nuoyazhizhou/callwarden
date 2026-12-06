# -*- coding: utf-8 -*-
"""CG-A3 验收：stats 计数双读对拍（K 层 RPC vs 旧表直连）。

读 A：daemon RPC query.status / query.metrics_summary
      —— CG-A3 切面后 file_count 走 K 层 view_files（最新 snapshot+overlay）
读 B：旧表直连 callwarden.db file_instances（按 root_path 匹配 workspace）
对拍口径：
- 主判定 match：K 层双 RPC 一致（status == metrics_summary）且 rpc_status=ok
- legacy 计数仅作口径披露：旧表为历史累积（含已删除未归档的 parsed 记录），
  K 层为当前 snapshot 视图，两者本就不同（caliber_note 字段说明差异）。

前置：已部署含 CG-A3 切面的 daemon（metrics_handlers.rs 走 K 层计数）。

用法：python cga3_dual_read_compare.py
"""
import json
import os
import sqlite3
import sys

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.dirname(
    os.path.dirname(os.path.dirname(os.path.abspath(__file__)))))))

from callwarden.server.daemon_client import get_daemon_client  # noqa: E402

client = get_daemon_client()


def call_daemon_rpc(method: str, params: dict):
    if getattr(client, "is_http_client", False) and hasattr(client, "call_with_autostart"):
        return client.call_with_autostart(method, params)
    call = getattr(client, "call", None) or getattr(client, "_rpc").call
    return call(method, params)


HOME = os.path.expanduser("~")
REGISTRY = os.path.join(HOME, ".callwarden", "daemon", "registry.db")
LEGACY = os.path.join(HOME, ".callwarden", "callwarden.db")
WORKSPACE_ROOT = r"c:\git_work\callwarden"


def norm(p):
    return p.replace("\\\\?\\", "").replace("/", "\\").lower()


# workspace_instance_id（registry：active + client_view_root 规范化匹配，禁止客户端 derive）
reg = sqlite3.connect(f"file:{REGISTRY}?mode=ro", uri=True)
rows = reg.execute(
    "SELECT workspace_instance_id, client_view_root FROM daemon_workspaces "
    "WHERE status='active'"
).fetchall()
reg.close()
ws = None
for wid, root in rows:
    if root and norm(root) == norm(WORKSPACE_ROOT):
        ws = wid
        break
if not ws:
    print(json.dumps({"error": "registry no active ws for root"}, ensure_ascii=False))
    sys.exit(1)

# 读 A：K 层 RPC（本次切面）
status = call_daemon_rpc("query.status", {"workspace_instance_id": ws})
summary = call_daemon_rpc("query.metrics_summary", {"workspace_instance_id": ws})

# 读 B：旧表直连（按 root_path 匹配 workspace，与 registry workspace_id 体系无关）
leg = sqlite3.connect(f"file:{LEGACY}?mode=ro", uri=True)
legacy_count = leg.execute(
    "SELECT COUNT(*) FROM file_instances fi JOIN workspaces w ON fi.workspace_id = w.id "
    "WHERE LOWER(REPLACE(REPLACE(w.root_path, '\\\\?\\', ''), '/', '\\')) = ? "
    "AND fi.status != 'archived'",
    (norm(WORKSPACE_ROOT),),
).fetchone()[0]
leg.close()

k_status_count = status.get("file_count")
k_summary_count = summary.get("file_count")
out = {
    "workspace_instance_id": ws,
    "rpc_status_file_count": k_status_count,
    "rpc_status": status.get("status"),
    "rpc_metrics_summary_file_count": k_summary_count,
    "legacy_file_instances_non_archived": legacy_count,
    "match": (
        k_status_count == k_summary_count and status.get("status") == "ok"
        if k_status_count is not None and k_summary_count is not None
        else None
    ),
    "caliber_note": (
        "K 层 file_count = 当前 snapshot 视图文件数（git 跟踪 + ignore 规则后）；"
        "legacy = 旧表历史累积非 archived file_instances（含已删除未归档记录），"
        "两者口径不同，不作硬性相等判定"
    ),
}
print(json.dumps(out, ensure_ascii=False, indent=1))
