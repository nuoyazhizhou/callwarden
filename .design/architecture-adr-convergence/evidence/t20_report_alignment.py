# -*- coding: utf-8 -*-
"""任务 20 报告归属修正 + 20.7 上报。

背景：历史会话把 20.6 完成报告写到了 20.4 的 step，把 20.7 报告写到了 20.6 的 step，
导致 step_index 3/5 的 result 与 check_items 不符、20.7 step 仍 pending。
本脚本按 check_items 重新对齐：
  step 3 S-...-3c3e57f0 = 20.4（重发 20.4 报告）
  step 5 S-...-3c402b84 = 20.6（重发 20.6 报告）
  step 6 S-...-3c41c5ac = 20.7（首次上报）
"""
import json
import os
import sys
import uuid

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.dirname(
    os.path.dirname(os.path.dirname(os.path.abspath(__file__)))))))

from callwarden.server.daemon_client import get_daemon_client  # noqa: E402

TASK_ID = "T-1796110768178-3a8e23cc"

IDENTITY = {
    "agent_id": "trae-executor",
    "agent_instance_id": "inst-1793414579172-exec",
    "session_id": "sess-1793414579172",
    "model_id": "DeepSeek-V4.1-Flash",
    "role": "executor",
}

REPORTS = {
    "20.4": {
        "step_id": "S-1796110768207-3c3e57f0",
        "evidence_path": ".design/architecture-adr-convergence/evidence/t20-replace-server-callsites.md",
        "summary": (
            "20.4 完成（报告归属修正重发）：server 层 3 文件 callwarden_core Rust 短路全部拆除，"
            "实际导入/调用归零（残余仅注释/docstring 历史说明）。"
            "server/daemon_protocol.py 删除 import callwarden_core try/except、_RUST_PROTOCOL_AVAILABLE、"
            "rollback 缓存、_is_rust_protocol_rolled_back、_call_daemon_rpc 与 5 个 _rust_* 包装；"
            "send_message/recv_message/parse_response 改纯 Python；保留 DaemonRemoteError/ProtocolError。"
            "server/metrics.py 删除 Rust metrics 短路与 rollback 缓存，_percentile/_format_labels 纯 Python 化。"
            "server/snapshot_manager.py 删除 _try_import_rust_snapshot/_RUST_AVAILABLE 与 __init__ 死分支。"
            "验证：三文件 py_compile OK；AST 残留无 callwarden_core/_rust 可执行标识符；"
            "test_phase8_metrics / test_phase4_3_* / test_phase4_1_daemon_protocol_diff / "
            "test_build_graph_async_client / test_http_daemon_transport 全绿；提交 25f2575，台账 dfc0918。"
            "注：原 20.4 报告被 20.6 报告覆盖，本条为重发以对齐 step check_items。"
        ),
    },
    "20.6": {
        "step_id": "S-1796110768207-3c402b84",
        "evidence_path": ".design/architecture-adr-convergence/evidence/t20-6-close.md",
        "summary": (
            "20.6 完成（报告归属修正重发）：删除 Python 本地直连模式与重复忽略规则（5 个实现提交）。"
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
            "注：本 step 前一条 report 误写了 20.7 内容，本条为重发以对齐 step check_items。"
        ),
    },
    "20.7": {
        "step_id": "S-1796110768207-3c41c5ac",
        "evidence_path": ".design/architecture-adr-convergence/evidence/t20-7-remove-pyo3-extension.md",
        "summary": (
            "20.7 完成：移除 cdylib、pyo3、numpy 与扩展部署步骤。"
            "Cargo.toml：crate-type=rlib（去 cdylib）、删除 pyo3/numpy/ndarray 依赖、删除 extension-module "
            "feature（default=sqlite-bundled），Cargo.lock 同步 -122 行；"
            "src/**：删除 16 个纯 PyO3 暴露层模块，核心模块仅剥离 #[pymodule]/#[pyfunction]/#[pyclass]/"
            "#[pymethods] 绑定与 pydict 辅助，纯 Rust API 保留（lib.rs 删 pymodule 与全部 py 导出约 1.29k 行，"
            "GraphStore::new 移入纯 Rust impl，daemon_query 仅保留 audit_compute_signature）；合计 40 文件 +69/-14071。"
            "refresh_shared_runtime.ps1：删除 Resolve-CoreRuntimeTargets/Deploy-CoreExtensions/"
            "Restore-CoreExtensions 与 callwarden_core.dll 校验、扩展备份替换、core_runtime/pyo3_python 证据字段、"
            "PYO3_PYTHON 注入，cargo 只构建 --bin cw-daemon。"
            "验收：cargo check --lib exit0；cargo build --bin cw-daemon 成功；cargo test --lib 2705 passed / 6 failed"
            "（HEAD 676c697 worktree 同集合复现，既有基线）；cargo check --all-targets 无 error；"
            "PowerShell AST errors=0。提交 d376a02，台账 fd92cf1。"
            "口径：仅改 Cargo.toml/脚本无法移除 pyo3，故同步删除 src 绑定层（不新增业务逻辑）。"
        ),
    },
}

MODE = sys.argv[1]
EVIDENCE_HASH = sys.argv[2]
LEASE_TOKEN = sys.argv[3]
FENCING = int(sys.argv[4])
SNAPSHOT_ID = sys.argv[5]

assert MODE in REPORTS, "mode 必须是 20.4/20.6/20.7"
assert EVIDENCE_HASH.startswith("sha256:")
cfg = REPORTS[MODE]


def call(client, method, params):
    if getattr(client, "is_http_client", False) and hasattr(client, "call_with_autostart"):
        return client.call_with_autostart(method, params)
    call_fn = getattr(client, "call", None) or getattr(client, "_rpc").call
    return call_fn(method, params)


def main() -> int:
    client = get_daemon_client()
    result = call(client, "task.report", {
        "task_id": TASK_ID,
        "step_id": cfg["step_id"],
        "summary": cfg["summary"],
        "evidence_path": cfg["evidence_path"],
        "evidence_hash": EVIDENCE_HASH,
        "snapshot_id": SNAPSHOT_ID,
        "success": True,
        "request_id": f"req-report-{uuid.uuid4().hex}",
        "identity": IDENTITY,
        "lease_token": LEASE_TOKEN,
        "fencing_counter": FENCING,
    })
    print(MODE, json.dumps(result, ensure_ascii=False, default=str)[:1200])
    return 0


if __name__ == "__main__":
    sys.exit(main())
