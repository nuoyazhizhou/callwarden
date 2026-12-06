# -*- coding: utf-8 -*-
"""任务 19.1 step report：10 个 CLI 库模块迁入 daemon/services。"""
import json
import os
import sys
import uuid

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.dirname(
    os.path.dirname(os.path.dirname(os.path.abspath(__file__)))))))

from callwarden.server.daemon_client import get_daemon_client  # noqa: E402

TASK_ID = "T-1796110677931-37641a54"
STEP_ID = "S-1796110677972-39d0c0a8"
SNAPSHOT_ID = "7a4d80c648cc3600"
EVIDENCE_PATH = ".design/architecture-adr-convergence/evidence/t19-move-modules.md"
EVIDENCE_HASH = "sha256:0732cfdfe0e40e1ed35314a98a75d3fb27656cf78b3e15f07dc9b0cb7b959faa"
LEASE_TOKEN = "e4b3ab2513bbdb30ec2e94b4458b20320df9e6e3cec2dba7b48a8e27c0d23345"
FENCING = 1

IDENTITY = {
    "agent_id": "trae-executor",
    "agent_instance_id": "inst-1793414579172-exec",
    "session_id": "sess-1793414579172",
    "model_id": "DeepSeek-V4.1-Flash",
    "role": "executor",
}

SUMMARY = (
    "19.1 完成：10 个 daemon 复用的 CLI 库模块"
    "{external,file_query,grep,impact,issues_tests,pki,search,security,status,task}"
    "经 git mv 迁入 rust_ext/src/daemon/services/（历史保留，100%/99% 相似）；"
    "新增 services/mod.rs；daemon 侧 24 处引用改指 crate::daemon::services::*；"
    "cli/mod.rs 10 个 pub mod 改为过渡 re-export（19.4 删 cw bin 后移除）；"
    "cli/refresh.rs 改指 services::status；cli/runtime.rs 两个 pub(super) 提升 pub(crate)；"
    "bin/cw_daemon.rs 4 处 pki 引用改指 services::pki。"
    "验证：cargo check --lib --bins 0 errors；cargo test --lib "
    "2818 passed/4 failed/1 ignored（4 失败与 CG-D1N/G6A/G6B/G6D 基线逐项一致，未新增）。"
    "交付提交 b5385c9d05c71cea82f205934e1d54e353be0a42（message 含 task_id）。"
)


def call(client, method, params):
    if getattr(client, "is_http_client", False) and hasattr(client, "call_with_autostart"):
        return client.call_with_autostart(method, params)
    call_fn = getattr(client, "call", None) or getattr(client, "_rpc").call
    return call_fn(method, params)


def main() -> int:
    client = get_daemon_client()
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
        "lease_token": LEASE_TOKEN,
        "fencing_counter": FENCING,
    })
    print(json.dumps(report, ensure_ascii=False, default=str)[:1200])
    return 0


if __name__ == "__main__":
    sys.exit(main())
