# -*- coding: utf-8 -*-
"""任务 18 step #2（fix_defect F-cp-6）step report：验收 #6 执行与回滚。

先 acquire 新租约（旧租约已过期），再提交 task.report。
"""
import json
import os
import sys
import uuid

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.dirname(
    os.path.dirname(os.path.dirname(os.path.abspath(__file__)))))))

from callwarden.server.daemon_client import get_daemon_client  # noqa: E402

TASK_ID = "T-1796110611001-a2144a64"
STEP_ID = "S-f3457bde1e4b51eeaf140e98"
SNAPSHOT_ID = "7a4d80c648cc3600"
EVIDENCE_PATH = ".design/architecture-adr-convergence/evidence/stage3-checkpoint-task18.md"
EVIDENCE_HASH = "abc1b56904975a35e625154921580b04e680f5f2f64c536a7fcbaad03e5595ca"

IDENTITY = {
    "agent_id": "trae-executor",
    "agent_instance_id": "inst-1793414579172-exec",
    "session_id": "sess-1793414579172",
    "model_id": "DeepSeek-V4.1-Flash",
    "role": "executor",
}

SUMMARY = (
    "验收 #6 三项执行完毕（用户已授权移库）："
    "(1) 回滚演练 PASS——删除 graph.db 后 K 层读路径 fail-soft 回落旧表 "
    "(k_layer_file_count=None→file_count=2563，服务可用)；"
    "(2) 删除重建 PASS——graph_model.snapshot.build 重建成功 "
    "(snapshot_id=1，1473+6=1479 文件，双读对拍一致)；"
    "(3) 移库执行后服务不可用已回滚——callwarden.db 移入 backups/ 后 daemon 冷加载与任务路径"
    "仍依赖旧库（snapshot_state.rs L268-404 冷加载链指向旧库；cw search 报 no such table: "
    "file_instances、cw task show 报 no such table: workspaces，且 SQLite 自动创建空库 77KB），"
    "snapshot.publish 临时副本仅恢复 query.status，cw 全命令不可用；"
    "已执行回滚：旧库 3 文件移回原位、删除自动创建空库、daemon 重启 (pid 32196)，"
    "rollback_ok=true（query.status=ok file_count=1479、cw search rc=0、cw task show rc=0）。"
    "结论：验收 #6 矩阵 5/6 PASS + #6 演练已执行/回滚 PASS；移库前置为 C 组能力补全"
    "(CG-C1 正文三级回源、CG-C2 FTS5) + CG-D3 观察期（≥7 天零回退，尚未开始），"
    "gap 已登记 owner_route=planner，建议纳入阶段 4/5 排期。"
    "证据：stage3-checkpoint-task18.md §19 + t18_move_legacy_* / t18_move_rollback 输出。"
)


def call(client, method, params):
    if getattr(client, "is_http_client", False) and hasattr(client, "call_with_autostart"):
        return client.call_with_autostart(method, params)
    call_fn = getattr(client, "call", None) or getattr(client, "_rpc").call
    return call_fn(method, params)


def main() -> int:
    client = get_daemon_client()

    # 1. acquire 新租约（旧租约 expires 1796520973 已过期）
    acquire = call(client, "lease.acquire", {
        "task_id": TASK_ID,
        "role": "executor",
        "ttl_seconds": 3600,
        "identity": IDENTITY,
        "request_id": f"req-acq-{uuid.uuid4().hex}",
    })
    print("lease.acquire:", json.dumps(acquire, ensure_ascii=False, default=str)[:800])
    token = (acquire.get("lease_token") or acquire.get("token")
             or acquire.get("lease", {}).get("lease_token"))
    fencing = (acquire.get("fencing_counter") or acquire.get("fencing")
               or acquire.get("lease", {}).get("fencing_counter"))
    if not token:
        print("FATAL: no lease token")
        return 1

    # 2. step report（HTTP dedup：失败重试必须换新 request_id）
    report = call(client, "task.report", {
        "task_id": TASK_ID,
        "step_id": STEP_ID,
        "summary": SUMMARY,
        "evidence_path": EVIDENCE_PATH,
        "evidence_hash": EVIDENCE_HASH,
        "snapshot_id": SNAPSHOT_ID,
        "success": True,
        "request_id": f"req-report-{uuid.uuid4().hex}",
        "identity": IDENTITY,
        "lease_token": token,
        "fencing_counter": fencing,
    })
    print("task.report:", json.dumps(report, ensure_ascii=False, default=str)[:1200])
    if report.get("error"):
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
