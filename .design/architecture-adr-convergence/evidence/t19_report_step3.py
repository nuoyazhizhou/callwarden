# -*- coding: utf-8 -*-
"""任务 19.3 step report：删除 Rust cw-client 二进制与部署引用。"""
import hashlib
import json
import os
import sys
import uuid

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.dirname(
    os.path.dirname(os.path.dirname(os.path.abspath(__file__)))))))

from callwarden.server.daemon_client import get_daemon_client  # noqa: E402

TASK_ID = "T-1796110677931-37641a54"
STEP_ID = "S-1796110677972-39d5e448"
SNAPSHOT_ID = "7a4d80c648cc3600"
EVIDENCE_PATH = ".design/architecture-adr-convergence/evidence/t19-delete-cw-client.md"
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
    "19.3 完成：git rm rust_ext/src/bin/cw_client.rs（-675 行 UDS ping/query 占位）；"
    "Cargo.toml 删除 [[bin]] name=cw-client；refresh_shared_runtime.ps1 构建参数移除 "
    "--bin cw-client、产物清单移除 cw-client.exe。生产 cw-client 是 Python PyInstaller "
    "产物（entry_cw_client.py），不受影响。cargo check --bins exit 0（剩 cw-daemon/cw）。"
    "提交 3f6a36f（3 files, +4/-1191）。"
)


def main() -> int:
    root = "c:/git_work/callwarden"
    ev = os.path.join(root, EVIDENCE_PATH.replace("/", os.sep))
    if not os.path.exists(ev):
        content = """# 任务 19.3 证据：删除 Rust cw-client 二进制与部署引用

## 1. 改动

| 文件 | 改动 |
| ---- | ---- |
| `rust_ext/src/bin/cw_client.rs` | git rm，-675 行（Phase 5-2 Slice 1+2 UDS ping/query，ADR-002 退役后 fail-closed 占位） |
| `rust_ext/Cargo.toml` | 删除 `[[bin]] name = "cw-client"` 段（6 行） |
| `scripts/refresh_shared_runtime.ps1` | cargo build 参数移除 `--bin cw-client`；产物清单移除 `cw-client.exe`；补任务 19.3 注释 |

## 2. 依据

- ADR-002 单轨 HTTPS+mTLS：Rust legacy RPC 客户端（UDS / Named Pipe）已退役，
  `cw-client` RPC 子命令 fail-closed。
- 生产 cw-client 是 Python 实现：`pyproject.toml` entry point
  `cw-client = callwarden.cli.client:main` + PyInstaller `entry_cw_client.py`
  （Linux bundle）。e2e（run_platform_e2e.py）从 client bundle 取 cw-client，
  与 Rust 版无关。
- 部署脚本 refresh_shared_runtime.ps1 是唯一构建 Rust cw-client 的链路，
  本次同步移除构建参数与产物清单项。

## 3. 验证

- `cargo check --manifest-path rust_ext/Cargo.toml --bins`：exit 0（0.62s），
  只剩 cw-daemon / cw 两个 bin 的既有 warning。
- `grep cw-client scripts/refresh_shared_runtime.ps1`：仅剩任务 19.3 注释 2 行。

## 4. 提交

- commit 3f6a36f（3 files changed, +4/-1191）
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
