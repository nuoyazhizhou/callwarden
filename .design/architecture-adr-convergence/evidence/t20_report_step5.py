# -*- coding: utf-8 -*-
"""20.6（task 20 step 5）完成上报：C1-C5 全部提交 + 验证矩阵。"""
import json
import os
import sys
import uuid

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.dirname(
    os.path.dirname(os.path.dirname(os.path.abspath(__file__)))))))

from callwarden.server.daemon_client import get_daemon_client  # noqa: E402

TASK_ID = "T-1796110768178-3a8e23cc"
STEP_ID = "S-1796110768207-3c3e57f0"

IDENTITY = {
    "agent_id": "trae-executor",
    "agent_instance_id": "inst-1793414579172-exec",
    "session_id": "sess-1793414579172",
    "model_id": "DeepSeek-V4.1-Flash",
    "role": "executor",
}

SUMMARY = (
    "20.6 完成：删除 Python 本地直连模式与重复忽略规则（5 个实现提交）。"
    "C1 5802192：cli/main.py 删 local/auto 分支 + daemon_client diff fail-closed；"
    "C2 b6010df：server/ 残余清零（DaemonClient 7 死方法 + JobExecutor 链 3 文件删除 + "
    "6 个 tools_* 死 compat handler，26 文件 +180/-4314）；"
    "C3 4ec0d59：cicd/ daemon 薄客户端化（bootstrap_status RPC、PR 检查 findings RPC 聚合），"
    "并修复 C2/20.4 遗留 ImportError 测试；"
    "C4 5a48343+ef92162：get_db 链清零（_mcp_common + 8 处 re-export）、"
    "_DEFAULT_IGNORE_PATTERNS 删除、analyzers/ignore_spec.py 迁入 db/ignore_spec.py、"
    "TASK_WRITE_POLICY/get_task_write_policy 删除；"
    "C5 a2e12ba：tests/ CW_TASK_WRITE_POLICY env 16 处清理 + local 模式文案断言退役。"
    "口径：用户裁定维持路线 B（db/ 保留为仅测试支持层，不物理删除）。"
    "验收：daemon 不可用只报 E_DAEMON_UNAVAILABLE 非零退出、不打开数据库文件；"
    "test_db_retire_prod_purity 3 passed；C2 230+125、C3 102+6、C4 348+87+245、C5 102+2 全 0 failed。"
)

EVIDENCE_PATH = ".design/architecture-adr-convergence/evidence/t20-6-close.md"
EVIDENCE_HASH = sys.argv[1] if len(sys.argv) > 1 else ""
LEASE_TOKEN = sys.argv[2] if len(sys.argv) > 2 else ""
FENCING = int(sys.argv[3]) if len(sys.argv) > 3 else 0
SNAPSHOT_ID = sys.argv[4] if len(sys.argv) > 4 else ""

assert EVIDENCE_HASH.startswith("sha256:"), "需要传入 evidence sha256"
assert LEASE_TOKEN, "需要传入 lease token"
assert SNAPSHOT_ID, "需要传入 snapshot_id"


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
        "evidence_path": EVIDENCE_PATH,
        "evidence_hash": EVIDENCE_HASH,
        "snapshot_id": SNAPSHOT_ID,
        "success": True,
        "request_id": f"req-report-{uuid.uuid4().hex}",
        "identity": IDENTITY,
        "lease_token": LEASE_TOKEN,
        "fencing_counter": FENCING,
    })
    print(json.dumps(result, ensure_ascii=False, default=str)[:1500])
    return 0


if __name__ == "__main__":
    sys.exit(main())
