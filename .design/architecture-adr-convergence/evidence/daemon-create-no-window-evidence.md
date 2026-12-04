# 交付证据：daemon 子进程统一 CREATE_NO_WINDOW（消除 conhost 弹窗风暴）

- 任务：T-1796381235247-402147d0
- 提交：1fa39abb2d5086f17d41c418c74f93b10420b0e3
- 日期：2026-12-04
- 需求：REQ-ADR-14.2（daemon 运行时卫生）
- 触发：用户反馈"测试时反复弹终端窗口"。已定位为 `cw-daemon`（无控制台）密集
  派生 git 子进程，每次由系统新分配控制台 → `conhost.exe` / `OpenConsole.exe`
  短命窗口（11:14 单分钟 12 次 git、11 个 OpenConsole + 13 个 conhost）。

## 1. 根因

Windows 上 `std::process::Command` 默认 `creation_flags = 0`。父进程（daemon）
**没有附着控制台**时，`CreateProcess` 会为子进程新建控制台 ⇒ 派生 conhost 窗口。
daemon 在快照/身份/工作区注册/导出等路径上密集调用 git，于是形成"弹窗风暴"。

## 2. 修复

新增 [rust_ext/src/daemon/subprocess.rs](../../rust_ext/src/daemon/subprocess.rs)：

| 入口 | 行为 |
| --- | --- |
| `command(program)` | `Command::new` + Windows 下 `creation_flags(CREATE_NO_WINDOW)` |
| `git()` | `command("git")` |
| `apply_no_window(&mut Command)` | 对已构造命令追加标志（链式场景） |

`CREATE_NO_WINDOW = 0x0800_0000`（Win32 常量），非 Windows 平台为空操作。

改造点（**只换构造方式，参数/工作目录/stdout-stderr 捕获完全不变**）：

| 文件 | 改造处 |
| --- | --- |
| `daemon/http_server.rs` | `current_git_commit` |
| `daemon/diagnostics/workspace_distribution.rs` | repo probe |
| `daemon/job_runner.rs` | `git log`（2 处）+ semgrep 子进程 |
| `daemon/identity/git_probe.rs` | `run_git` |
| `daemon/semgrep_handlers.rs` | `git diff --name-only` + semgrep 子进程 |
| `daemon/query_compat_handlers.rs` | `rev-parse HEAD`（2 处） |
| `daemon/graph_store/snapshot_git.rs` | `run_git` + `git cat-file --batch` |
| `daemon/compat_adapter.rs` | python worker + python 探针 |

`daemon/mod.rs` 注册 `pub mod subprocess;`。

## 3. 验证

```
cargo test --no-default-features --features sqlite-bundled --lib daemon::subprocess
→ 3 passed / 0 failed
  create_no_window_constant_matches_win32（0x0800_0000）
  git_command_runs_and_reports_version（git --version）
  git_command_keeps_arguments_and_output_capture（current_dir + stdout 捕获不变）

cargo test --lib daemon::graph_store        → 91 passed / 0 failed
cargo test --lib daemon::identity           → 49 passed / 0 failed
cargo test --lib daemon::query_compat_handlers → 31 passed / 0 failed
cargo build --no-default-features --features sqlite-bundled → Finished（无 error）
```

残留 `Command::new("git")` 仅位于 `#[cfg(test)] mod tests` 的测试夹具
（`workspace.rs:6206/6236`、`overlay.rs:485`、`snapshot_git.rs:683`、
`view_api.rs:246`、`workspace_view.rs:214`、`register_workspace.rs:450`），
daemon 生产路径已无未加标志的 git 调用点；`cli/*` 由用户终端启动（本身有控制台），
按任务约束不动。

## 4. 提交卫生（重要）

仓库工作树存在大量**他人未提交漂移**（如 `job_runner.rs` +189/−66、
`semgrep_handlers.rs` +117/−41）。为避免把漂移混入本提交，本次用
`git show HEAD:<path>` + 精确字符串替换重建 blob 后
`git update-index --cacheinfo` 入索引——提交内容 = HEAD + 本次 14 处单行替换，
不含任何漂移（`git show --stat` 可见 110 插入 / 14 删除全部来自本次改动）。

## 5. 生效条件与回滚

- **尚未生效**：需重新构建并部署 daemon runtime（当前运行实例仍是旧二进制）。
  部署 + 重启后，可用用户侧 `watch-processes.ps1` 观察 `conhost`/`OpenConsole`
  创建事件是否归零来确认。
- 回滚：`git revert 1fa39ab`；纯构造方式变更，无状态迁移。
