# -*- coding: utf-8 -*-
"""20.8（task 20 step 7）完成上报：迁移引用 callwarden_core 的测试。"""
import json
import os
import sys
import uuid

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.dirname(
    os.path.dirname(os.path.dirname(os.path.abspath(__file__)))))))

from callwarden.server.daemon_client import get_daemon_client  # noqa: E402

TASK_ID = "T-1796110768178-3a8e23cc"
STEP_ID = "S-1796110768207-3c427894"

IDENTITY = {
    "agent_id": "trae-executor",
    "agent_instance_id": "inst-1793414579172-exec",
    "session_id": "sess-1793414579172",
    "model_id": "DeepSeek-V4.1-Flash",
    "role": "executor",
}

SUMMARY = (
    "20.8 完成：迁移引用 callwarden_core 的测试。"
    "按三类处理：随功能删除 93 个直接依赖 PyO3 API 或对照 Python 实现的测试文件"
    "（33 个 *_diff/behavioral_diff、20 个 p29~p32/l9/graphstore/f11/rust_python_alignment/"
    "rust_storage/parser_contract、3 个旧打包断言、9 个 bench/探测脚本、28 个 phase4/5/6 直连）；"
    "改为 daemon 侧保留并改造 1 个（test_process_level_e2e_recovery 删除 staging_log_* 断言与"
    "对应崩溃恢复用例，保留 daemon 进程级 e2e）；迁到 Rust 单测由 rust_ext/src 既有 #[cfg(test)] 承担"
    "（20.7 已保留核心模块单测）。"
    "另改造 5 个残留文件：test_migration_manifest（删除 facade 生产入口/PyO3 注册/已删 hash_diff 断言）、"
    "test_p1_f_frozen_strict_mode（删除 spec 收集扩展断言）、test_mcp_server_full（移除 get_db 导入、"
    "3 个 _db_instance 单例用例，fixture 兼容无单例，patch 改 _no_local_get_db）、"
    "cli_acceptance_harness（skip 文案去 cp314 扩展）、rust_ext/tests/test_external_cli.rs"
    "（cli::external → daemon::services::external）。"
    "保留 5 个非 import 的合法基线（守卫断言/历史注释/边界说明）。"
    "验收：tests 下 callwarden_core import/importorskip 命中 0；pytest tests/ --collect-only "
    "8457 tests collected exit 0；受影响 7 文件 55 passed；cargo check --all-targets exit 0；"
    "cargo test --test test_external_cli 5 passed。"
    "未纳入：db/rust_parser_facade.py 懒加载（db 已仅测试支持层，属后续 db 退休）、"
    "migration-manifest.md 条目更新（21.3）、发布物检查（21.2）。"
)

EVIDENCE_PATH = ".design/architecture-adr-convergence/evidence/t20-8-tests-migration.md"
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
