# -*- coding: utf-8 -*-
"""20.7（task 20 step 6）完成上报：移除 cdylib / pyo3 / numpy 与扩展部署步骤。"""
import json
import os
import sys
import uuid

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.dirname(
    os.path.dirname(os.path.dirname(os.path.abspath(__file__)))))))

from callwarden.server.daemon_client import get_daemon_client  # noqa: E402

TASK_ID = "T-1796110768178-3a8e23cc"
STEP_ID = "S-1796110768207-3c402b84"

IDENTITY = {
    "agent_id": "trae-executor",
    "agent_instance_id": "inst-1793414579172-exec",
    "session_id": "sess-1793414579172",
    "model_id": "DeepSeek-V4.1-Flash",
    "role": "executor",
}

SUMMARY = (
    "20.7 完成：移除 cdylib、pyo3、numpy 与扩展部署步骤。"
    "Cargo.toml：crate-type=rlib（去 cdylib）、删除 pyo3/numpy/ndarray 依赖、"
    "删除 extension-module feature（default=sqlite-bundled），Cargo.lock 同步 -122 行；"
    "src/**：删除 16 个纯 PyO3 暴露层模块（cas_query/cas_write_query/manifest_query/"
    "replicator_query/cas_merge_query/batch_*_query/staging_log_query/parse_retry_log_query/"
    "incremental_build_query/backup_restore/hash_diff/vector_topk/toolchain），"
    "核心模块仅剥离 #[pymodule]/#[pyfunction]/#[pyclass]/#[pymethods] 绑定与 pydict 辅助，"
    "纯 Rust API 与业务逻辑保留（lib.rs 删 pymodule 与全部 py 导出约 1.29k 行，"
    "graph.rs 的 GraphStore::new 移入纯 Rust impl，daemon_query 仅保留 audit_compute_signature）；"
    "合计 40 文件 +69/-14071。"
    "refresh_shared_runtime.ps1：删除 Resolve-CoreRuntimeTargets/Deploy-CoreExtensions/"
    "Restore-CoreExtensions 与 callwarden_core.dll 构建产物校验、扩展备份替换、"
    "core_runtime/pyo3_python 证据字段、PYO3_PYTHON 注入，cargo 只构建 --bin cw-daemon；"
    "权威 CLI 校验保留 python cw.py（薄客户端 fail-closed）。"
    "验收：cargo check --lib exit 0；cargo build --bin cw-daemon 成功；"
    "cargo test --lib 2705 passed / 6 failed，6 个失败在 HEAD(676c697) worktree 用同测试名"
    "复现完全一致（既有基线，非本步骤引入）；cargo check --all-targets 仅 tests/"
    "test_external_cli.rs 失败（HEAD 基线同样失败，属 20.8 迁移范围）；"
    "PowerShell AST 解析 errors=0。"
    "口径说明：仅改 Cargo.toml/脚本无法满足“移除 pyo3”（绑定会直接编译失败），"
    "故同步删除 src 下 PyO3 绑定层（不新增业务逻辑）；release/build.py 与 setup.py/"
    "pyproject.toml 的 ext-modules 属任务 21.2 发布物检查范围，未纳入本步骤。"
)

EVIDENCE_PATH = ".design/architecture-adr-convergence/evidence/t20-7-remove-pyo3-extension.md"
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
