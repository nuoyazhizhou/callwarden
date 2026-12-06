# -*- coding: utf-8 -*-
"""任务 19.2 step report：删除 cw_agent.rs + autobins=false。"""
import hashlib
import json
import os
import sys
import uuid

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.dirname(
    os.path.dirname(os.path.dirname(os.path.abspath(__file__)))))))

from callwarden.server.daemon_client import get_daemon_client  # noqa: E402

TASK_ID = "T-1796110677931-37641a54"
STEP_ID = "S-1796110677972-39d51860"
SNAPSHOT_ID = "7a4d80c648cc3600"
EVIDENCE_PATH = ".design/architecture-adr-convergence/evidence/t19-delete-cw-agent.md"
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
    "19.2 完成：git rm rust_ext/src/bin/cw_agent.rs（-358 行，fail-closed 占位二进制，"
    "生产 cw-agent 是 Python PyInstaller 实现，部署链从未引用）；"
    "rust_ext/Cargo.toml 设置 autobins = false 并加注释（只编译显式声明的 "
    "cw-daemon/cw/cw-client，防止部署链意外拾取未声明产物）。"
    "验证：cargo check --bins exit 0（1m53s），3 个显式 bin 正常编译。"
    "提交 ec67f7439cd7151f922398c0b373a2fef05798a8（message 含 task_id）。"
)


def main() -> int:
    root = "c:/git_work/callwarden"
    ev = os.path.join(root, EVIDENCE_PATH.replace("/", os.sep))
    if not os.path.exists(ev):
        content = """# 任务 19.2 证据：删除 cw_agent.rs + autobins=false

## 1. 改动

| 文件 | 改动 |
| ---- | ---- |
| `rust_ext/src/bin/cw_agent.rs` | git rm，-358 行（Phase 5-2 Slice 6 fail-closed 占位） |
| `rust_ext/Cargo.toml` | +3 行：`autobins = false` + 注释说明 |

## 2. 依据

- ADR-002 单轨 HTTPS+mTLS：Rust legacy RPC 客户端退役后，`cw-agent start` 仅打印
  报错并 exit 1（fail-closed 占位），`stop`/`status` 仅做 PID 文件管理。
- 生产 cw-agent 是 Python 实现（`callwarden.cli.agent:main` + PyInstaller bundle，
  e2e `run_platform_e2e.py` 从 client bundle 取 `cw-agent`，与 Rust 版无关）。
- 部署链 `scripts/refresh_shared_runtime.ps1` Q9 注释已声明该 Rust agent 从部署移除，
  cargo build 显式指定 `--bin cw-daemon --bin cw --bin cw-client`，从不构建 cw_agent。

## 3. 验证

- `cargo check --manifest-path rust_ext/Cargo.toml --bins`：exit 0（1m53s），
  仅既有 warning（cw_cli.rs unreachable_patterns、command_name dead_code）。
- autobins = false 后 src/bin/ 只编译显式声明的 3 个 bin；防止未来未声明产物被部署链意外拾取。

## 4. 提交

- commit ec67f7439cd7151f922398c0b373a2fef05798a8（2 files changed, +3/-358）
"""
        with open(ev, "w", encoding="utf-8") as fh:
            fh.write(content)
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
