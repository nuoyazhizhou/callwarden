# -*- coding: utf-8 -*-
"""任务 20.1 step report（T-1796110768178-3a8e23cc / S-1796110768206-3c3982d4）。"""
import json
import os
import sys
import uuid

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.dirname(
    os.path.dirname(os.path.dirname(os.path.abspath(__file__)))))))

from callwarden.server.daemon_client import get_daemon_client  # noqa: E402

TASK_ID = "T-1796110768178-3a8e23cc"
STEP_ID = "S-1796110768206-3c3982d4"
LEASE_TOKEN = "6ac8ab9c5076c4f1256bbd28f5380049b5f5d2376f1f5ab315128945fb6c1cca"
FENCING = 1

IDENTITY = {
    "agent_id": "trae-executor",
    "agent_instance_id": "inst-1793414579172-exec",
    "session_id": "sess-1793414579172",
    "model_id": "DeepSeek-V4.1-Flash",
    "role": "executor",
}

SUMMARY = (
    "20.1 完成：pyo3-callsite-inventory.md 新增 §7 登记 76 处无 drop-in RPC 调用点的独立任务与归属。"
    "D-INV-01~05 任务卡（备份还原 11 / staging log 9 / CAS-replicator 9 / 查询预算 8 / watcher 3，"
    "各含覆盖调用点、实现路径、验收门禁、依赖）；28 处随 20.6 db/ 生产路径删除无需 RPC"
    "（解析原语 25 + manifest 1 + 审计签名 2）；8 处由 20.4/20.5 就地处理"
    "（daemon_protocol 5 + metrics 2 + cli stats 1）；对账 A11+B29+C28+D8=76 与 §4.1 A 类总数一致。"
    "§7.3 明确 20.2-20.5 只替换 exists 类与 D 组、A/B 组 RPC 就绪前保留调用点；"
    "§5 结论逐条映射 D-INV 编号，解析原语与审计签名按引用核实结果修订。"
    "引用核实：server 无 db 顶层 import（残余 5 文件延迟 import 已登记为 20.6 阻塞项）、"
    "daemon_protocol 生产 0 引用、审计签名仅自身+tests。登记≠派工，D-INV 后续由 Planner 正式拆分。"
)


def call(client, method, params):
    if getattr(client, "is_http_client", False) and hasattr(client, "call_with_autostart"):
        return client.call_with_autostart(method, params)
    call_fn = getattr(client, "call", None) or getattr(client, "_rpc").call
    return call_fn(method, params)


def main() -> int:
    client = get_daemon_client()
    result = call(client, "task.report", {
        "task_id": TASK_ID,
        "step_id": STEP_ID,
        "summary": SUMMARY,
        "evidence_path": ".design/architecture-adr-convergence/evidence/t20-register-missing-rpc.md",
        "evidence_hash": "sha256:d6d5f6367139b3efa760c2410a76935be6e5653c20bd3b28e4db2a4e637747f5",
        "snapshot_id": "7a4d80c648cc3600",
        "success": True,
        "request_id": f"req-report-{uuid.uuid4().hex}",
        "identity": IDENTITY,
        "lease_token": LEASE_TOKEN,
        "fencing_counter": FENCING,
    })
    print(json.dumps(result, ensure_ascii=False, default=str)[:1200])
    return 0


if __name__ == "__main__":
    sys.exit(main())
