# 任务 19.3 证据：删除 Rust cw-client 二进制与部署引用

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
