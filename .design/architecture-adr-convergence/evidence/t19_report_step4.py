# -*- coding: utf-8 -*-
"""任务 19.4 step report：删除 Rust cw bin 与仅服务 CLI 的模块。"""
import hashlib
import json
import os
import sys
import uuid

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.dirname(
    os.path.dirname(os.path.dirname(os.path.abspath(__file__)))))))

from callwarden.server.daemon_client import get_daemon_client  # noqa: E402

TASK_ID = "T-1796110677931-37641a54"
STEP_ID = "S-1796110677972-39d66148"
SNAPSHOT_ID = "7a4d80c648cc3600"
EVIDENCE_PATH = ".design/architecture-adr-convergence/evidence/t19-delete-cw-cli.md"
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
    "19.4 完成：git rm src/bin/cw_cli.rs（-7000+ 行 59 子命令 clap 骨架）与仅服务 "
    "CLI 的 7 个模块（build_context/graph_query/graph_traversal/symbol/"
    "task_enterprise/workspace/refresh）；Cargo.toml 删 [[bin]] cw；cli/mod.rs 保留 "
    "daemon 复用的 6 个基础模块并移除 10 个过渡 re-export；部署脚本构建参数去 "
    "--bin cw、产物清单去 cw.exe、Resolve-CoreRuntimeTargets 去 cw.exe 探测、"
    "Verify-AuthorityCli 改用 python cw.py lease status（同一 pyd/同一权威库，"
    "本地回退路径仍可探测 schema 迁移错误），消除 PATH 遮蔽风险。验证："
    "cargo check --bins exit 0；cargo test --lib 2776 passed/4 failed/1 ignored，"
    "4 失败与基线逐项同名（删除文件自带 42 个测试，非回归）。提交 7488823"
    "（11 files, +34/-10530）。"
)


def main() -> int:
    root = "c:/git_work/callwarden"
    ev = os.path.join(root, EVIDENCE_PATH.replace("/", os.sep))
    with open(ev, "rb") as fh:
        evidence_hash = "sha256:" + hashlib.sha256(fh.read()).hexdigest()

    client = get_daemon_client()
    resp = client.call_with_autostart("task.report", {
        "task_id": TASK_ID,
        "step_id": STEP_ID,
        "summary": SUMMARY,
        "evidence_path": EVIDENCE_PATH,
        "evidence_hash": evidence_hash,
        "snapshot_id": SNAPSHOT_ID,
        "success": True,
        "request_id": f"req-report-{uuid.uuid4().hex}",
        "identity": IDENTITY,
        "lease_token": LEASE_TOKEN,
        "fencing_counter": FENCING,
    })
    print(json.dumps(resp, ensure_ascii=False, indent=1, default=str)[:2000])
    return 0


if __name__ == "__main__":
    sys.exit(main())
