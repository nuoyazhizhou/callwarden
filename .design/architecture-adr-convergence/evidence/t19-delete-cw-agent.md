# 任务 19.2 证据：删除 cw_agent.rs + autobins=false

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
