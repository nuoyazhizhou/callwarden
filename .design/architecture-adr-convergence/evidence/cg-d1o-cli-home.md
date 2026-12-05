# CG-D1O：Rust CLI/bin 与部署脚本统一 home 根 —— 交付证据

- 任务：`T-1796433431874-3986eb0c`（隔离残留修复 B）
- 范围：`rust_ext/src/cli/{config,runtime,security,task}.rs`、`rust_ext/src/bin/cw_agent.rs`、
  `scripts/refresh_shared_runtime.ps1`
- 结论：CLI/bin/部署脚本统一为 `CALLWARDEN_HOME`（trim 后非空）> `USERPROFILE` > `HOME`；
  顺带修正 Windows 上 CLI 侧 `HOME` 优先于 `USERPROFILE` 的反序

---

## 1. 改动

| 位置 | 改动 |
| --- | --- |
| `cli/config.rs` | 新增 `pub fn user_home_dir()` 作为 CLI 侧单一入口；`dirs_home()` 保留为「缺失回退 `.`」包装（既有 CLI 行为不变） |
| `cli/runtime.rs::home_dir()` | 改用 `user_home_dir()`（默认 codegraph 库路径） |
| `cli/security.rs::legacy_audit_key()` | 改用 `user_home_dir()`（`~/.callwarden/audit.key`） |
| `cli/task.rs::active_signing_key()` | 改用 `user_home_dir()`（同一 audit.key） |
| `bin/cw_agent.rs::agent_pid_file()` | 改用 `callwarden_core::cli::config::user_home_dir()` |
| `scripts/refresh_shared_runtime.ps1` | `Get-CallwardenHomeRoot` 上移到脚本顶部作为单一入口；`$RuntimeRoot`/`$DaemonCwd`/任务库兜底三处改用它；三来源全缺失时 fail-closed 抛错 |

## 2. 验证

| 检查 | 结果 |
| --- | --- |
| `cargo test --lib cli::config::tests` | 8 passed（新增 3 例：优先+trim、`USERPROFILE` 优先于 `HOME`、全缺失 `None`） |
| `cargo test --lib cli::` | **273 passed / 0 failed** |
| `cargo test --bin cw_agent` | 9 passed |
| `cargo check --lib` / `--bins` | exit 0，Finished dev profile |
| ps1 AST 解析 | `parse_errors=0` |
| ps1 静态断言 | `$env:USERPROFILE` 残留 0 处；`function Get-CallwardenHomeRoot` 定义恰好 1 处；`$CallwardenHomeRoot` 使用点 4 处 |

## 3. 行为变化与兼容性

- **生产（`CALLWARDEN_HOME` 未设）**：结果与改动前一致（`USERPROFILE` 通常存在）。
- **Windows 上的有意的优先级修正**：此前 CLI 侧 `HOME` 优先于 `USERPROFILE`（与 daemon/Python 相反）。
  在 Git Bash 等同时设置 `HOME` 的 shell 中，CLI 的 `audit.key`/默认库路径会与 daemon 分叉；
  本卡统一为 `USERPROFILE` 优先。`HOME` 仍作为后备，不丢路径。
- **隔离 harness**：只设 `CALLWARDEN_HOME` 时，CLI/bin 与部署脚本均落在隔离根，不再读写生产
  `~/.callwarden`。
- `dirs_home()` 的 `.` 回退保持不变，`PlatformPaths::detect_for_platform` 行为不变。

## 4. 数据安全

未读写、移动或删除任何 `*.db` 或 `audit.key`；脚本本次未执行（只做静态校验与 AST 解析）。
部署脚本的实际运行留待下一次显式部署授权。
