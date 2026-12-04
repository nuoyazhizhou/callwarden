# CG-D1：1.96 runtime 部署到 `~/.callwarden/runtime/current` —— 交付证据

- 任务：`T-1796405071065-f58c3608`
- 关联：CG-G3 `T-1796400643985-330e4bfc`、CG-G4 `T-1796401970624-14dbbd78`、CG-G5 `T-1796403590708-49688344`、
  CG-G4F `T-1796405799412-8a763c38`（均已 closed）；CG-D1F `T-1796407182190-7e6aa5bc`（部署脚本任务库权威修复）
- 范围：用仓库权威脚本 `scripts/refresh_shared_runtime.ps1` 部署 1.96.0 构建的三二进制与 `callwarden_core` 扩展
- 结论：**部署成功**（最终运行态 `current` = `2299960` 构建，daemon PID 18360，任务库 = `governance.db`）

---

## 1. 前置条件（满足，未使用豁免）

| 项 | 状态 |
| --- | --- |
| 构建输入 | 干净 worktree `C:\git_work\cw-deploy\callwarden`（`git worktree add --detach`），0 脏项 |
| 脏工作树门禁 | `blocking_count = 0`；**未使用** `-AllowDirtyWorkTree` |
| 维护窗口 | `-MaintenanceWindow` + `-MaintenanceReason`（原因可追溯） |
| 构建工具链 | Rust 1.96.0（`rust-toolchain.toml`）、MSVC/SDK 由脚本注入 |

## 2. 部署尝试一览

| # | 时间 | 构建 HEAD | 回执 | 结果 |
| - | ---- | --------- | ---- | ---- |
| 1 | 20261205-013703 | `49ca6d6` | `~/.callwarden/runtime/evidence/20261205-013703-49ca6d64db00-82136b40.json` | 技术成功；**任务库被脚本硬编码为 `callwarden.db`**，在途 CG 卡不可读 → 见 §4 |
| 2 | 20261205-020137 | `2299960`（CG-D1F 修复） | `~/.callwarden/runtime/evidence/20261205-020137-22999606ecdd-d58e336b.json` | 成功；`task_db = governance.db` |
| 3 | 20261205-020642 | `0bf23e0`（CG-D1F 复核整改） | `~/.callwarden/runtime/evidence/20261205-020642-0bf23e03015a-ea1e824c.json` | **最终运行态**；`task_db = governance.db`，全部核验通过 |

三次部署产物二进制哈希一致（脚本修复不改 Rust 源码）：`cw-daemon.exe` = `243ea5e8…`，54,131,200 字节。

## 3. 最终运行态核验（第 3 次部署后）

| 检查 | 期望 | 实测 |
| --- | --- | --- |
| 回执 status / rollback / error | passed / false / null | `passed` / `false` / `null` |
| 回执 `task_db` | `~/.callwarden/governance.db` | `C:\Users\wanpi\.callwarden\governance.db` |
| 回执 git_head | `0bf23e0` | `0bf23e03015a4790b3f406e0bcb7300680f86fb7` |
| `runtime/current/cw-daemon.exe` | 与 stage 一致 | sha256 `243ea5e832146110cd3d3b66efa606de1a9553dd96884b770e8ee37b9b515102`，54,131,200 B |
| daemon 进程 | 存活、PID 与回执一致 | PID 25692，`cw-daemon` |
| `cw daemon ping` | ok | ok；`task_db_fingerprint=68ad3dcd…`；`python_free`；HTTPS |
| `runtime/current/cw.exe --version` | 0.3.23 | `cw 0.3.23` |
| smoke（`-RunSmokeTests`） | 全 exit 0 | `cw.py --version` 0；`cw.py daemon ping` 0 |
| 任务库读面 | CG 卡可见 | `cw task show T-1796405071065-f58c3608` 正常；`task list` 最新卡为 CG-D1F |

回滚点：`~/.callwarden/runtime/previous-20261205-020141`（第 3 次部署前）、
`previous-20261205-014930`（第 1 次部署前），core 扩展备份在 `runtime/versions/*.core-backup`。
（第 3 次部署日志末尾清理历史 `20261204-222149-…core-backup` 目录时 `Remove-Item` 报「目录不是空的」，
非致命：exit 0、回执 `passed`；已作为相邻观察提交给 CG-D1F 复核。）

## 4. 诚实披露：首次部署把在途任务卡切走（已修复）

第 1 次部署本身 `status=passed`，但部署后 `cw task` 读面立刻报
`E_TASK_BINDING_MISSING`（连 CG-D1 自己的卡都读不到）。根因不在二进制，而在部署脚本：

- 脚本无条件 `$env:CW_DAEMON_TASK_DB = ~/.callwarden/callwarden.db`（初始导入遗留）；
- `daemon.json` 已按 ADR-S3 阶段 2 显式声明 `task_db_path = ~/.callwarden/governance.db`，
  HEAD 的 daemon 解析链与 Python autostart 都已按 `env > config > 默认` 修复（`T-1796368918742` closed）；
- 脚本的 env 优先级最高 → 部署后 daemon 读 `callwarden.db`（tasks 止于 1796371205，0 张 CG 卡），
  而部署前运行态是 `governance.db`（16 张 CG 卡）。

处置：
1. 先把运行态恢复为部署前任务库（重启 daemon，PID 40824，`governance.db`），在途卡恢复可读；
2. 建 CG-D1F 修复脚本解析逻辑（提交 `2299960`，证据
   `cg-d1f-deploy-taskdb-authority.md`）；
3. 从干净 worktree 重跑部署（本节 §3），回执新增 `task_db` 字段可直接核对。

本卡原描述中「任务库仍为 callwarden.db 且 CG 卡可读」的验收口径自相矛盾（CG 卡实际在 governance.db），
以本节事实为准；未对 `callwarden.db` 做任何写操作，未删除/移动任何数据库文件。

## 5. 数据安全

- 未移动、未删除、未重建 `~/.callwarden/callwarden.db`（1.71 GB）与 `governance.db`；
- 仅通过 daemon 正常 API 读写任务状态；
- 只读取证使用 `sqlite3 ...?mode=ro`。

## 6. 遗留

- CG-G4F / CG-D1F / 本卡的贡献台账条目见 `cw_task_commit_ledger.json`；
- 部署脚本后续若新增其它 env 注入（如 toolchain 库），应沿用同一「显式 env > config > 默认」口径。
