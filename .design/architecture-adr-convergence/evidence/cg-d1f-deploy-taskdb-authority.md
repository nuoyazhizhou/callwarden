# CG-D1F：部署脚本任务库权威解析修复 —— 交付证据

- 任务：`T-1796407182190-7e6aa5bc`
- 关联：CG-D1（`T-1796405071065-f58c3608`，部署 1.96 runtime）核验阶段发现
- 范围：仅 `scripts/refresh_shared_runtime.ps1`（启动 daemon 前的 `CW_DAEMON_TASK_DB` 注入段 + 部署回执新增 `task_db` 字段）
- 结论：**已修复**。脚本不再无条件写死旧任务库，改为与 daemon/autostart 同口径的
  `显式 env > --config 声明 task_db_path > 权威默认 ~/.callwarden/callwarden.db`。

---

## 1. 缺陷现象（CG-D1 部署后核验实证）

CG-D1 首次部署技术成功（`status=passed`、`rollback=false`、daemon pid 18748、ping ok、`--version 0.3.23`），
但部署后 `cw task` 读面异常：

```text
✗ 执行子命令 'task' 失败: E_TASK_BINDING_MISSING: task=T-1796405071065-f58c3608
  缺少 task_workspace_bindings 绑定，拒绝读取
```

只读取证（`sqlite3 ...?mode=ro`，未写任何库）：

| 库 | tasks 行数 | 最新 created_at | 含 CG-* 卡 |
| --- | --- | --- | --- |
| `~/.callwarden/callwarden.db` | 1952 | 1796371205（ADR-S3 批次） | **否（0 张）** |
| `~/.callwarden/governance.db` | 1968 | 1796405799（CG-G4F） | 是（16 张，含 CG-G1..G5/G4F/D1） |

`governance.db` 是 `callwarden.db` 的超集（差异恰好 16 张 CG-* 卡，反向差集 0）。
部署前运行态（daemon pid 13340，命令行含 `--config ~/.callwarden/daemon/daemon.json`）读的是
`governance.db`——CG-D1 的 executor lease 在部署前的 `authority_cli` 回执中可查（`L-06bd615455c56f5b`），
且 `cw task` 全程可写；部署后 daemon 改用 `callwarden.db`，在途卡全部不可读。

## 2. 根因

`scripts/refresh_shared_runtime.ps1` 第 1012 行（脚本初始导入 commit `7cab8c6` 遗留）：

```powershell
$env:CW_DAEMON_TASK_DB = Join-Path $env:USERPROFILE ".callwarden\callwarden.db"
```

无条件设置 env。而当前 HEAD 的 daemon 解析链（`rust_ext/src/daemon/config.rs`
`resolve_authority_task_db_path`）与 Python autostart（`server/daemon_autostart.py`
`_config_declared_task_db`）都已按 ADR-S3 阶段 2 缺陷修复（`T-1796368918742-9733db08`，closed）改为：

```text
显式 CW_DAEMON_TASK_DB > --config 显式声明的 task_db_path > 权威默认 ~/.callwarden/callwarden.db
```

`daemon.json` 已显式声明 `task_db_path = ~/.callwarden/governance.db`（ADR-S3 阶段 2，见
`codegraph-cutover-plan.md` §1.1「2026-12-04 已切为 daemon 权威任务库」）。脚本的硬编码 env 优先级最高，
把配置永久压过 → 部署后 daemon 打开错误任务库。

## 3. 修复

同优先级实现，仅当调用方**没有**显式设置 env 时解析：

1. `$env:CW_DAEMON_TASK_DB` 非空 → 原样保留（不覆盖调用方意图，测试/多实例隔离仍可用）；
2. 否则读 `~/.callwarden/daemon/daemon.json` 的 `task_db_path`（键存在且非空）；
3. 否则回落权威默认 `~/.callwarden/callwarden.db`。

同时部署回执 `cw.runtime_refresh.v1` 新增 `task_db` 字段，使每次部署都能从 evidence JSON 直接核对
daemon 实际使用的任务库，不再依赖旁证。

## 4. 验证

### 4.1 语法

`[System.Management.Automation.Language.Parser]::ParseFile` → `PARSE OK`（0 error）。

### 4.2 三分支行为（真实配置 + 临时 HOME）

| 场景 | 输入 | 实际输出 |
| --- | --- | --- |
| 真实 daemon.json（显式声明 governance.db） | env 为空 | `C:\Users\wanpi\.callwarden\governance.db` |
| 无配置文件 | env 为空 | `<HOME>\.callwarden\callwarden.db` |
| 调用方显式设置 env | `D:\x\custom.db` | `D:\x\custom.db`（不被覆盖） |
| 配置声明 governance.db | env 为空，临时 HOME | `D:\declared\gov.db`（读取声明值） |

### 4.3 运行时恢复（部署后立即纠正）

CG-D1 首次部署已把运行态切到 `callwarden.db`。为使在途任务卡恢复可读，先按**部署前权威**重启：

| 项 | 部署后（错误态） | 恢复后 |
| --- | --- | --- |
| daemon pid | 18748 | 40824 |
| task_db_fingerprint | `1f4260b4…` | `68ad3dcd…` |
| `cw task list --flat` 最新卡 | T-1796371205328（callwarden.db 最大） | T-1796405799412（CG-G4F，governance.db 最大） |
| `cw task show T-1796405071065-f58c3608` | `E_TASK_BINDING_MISSING` | 正常（2 步，executor lease active） |

该重启只改任务库解析结果，二进制未变（仍为 49ca6d6 构建）。

## 5. 剩余验证（重跑部署）

修复提交 `22999606ecdd0d60217c4a6af8674d0d98cc0b89` 后，从干净 worktree
（`C:\git_work\cw-deploy\callwarden`，`git reset --hard 2299960`，0 脏项）重跑：

```powershell
.\scripts\refresh_shared_runtime.ps1 -TaskId T-1796407182190-7e6aa5bc `
  -Configuration release -MaintenanceWindow `
  -MaintenanceReason 'CG-D1F 修复后重跑部署：验证脚本按 daemon.json 声明的 governance.db 解析任务库（不再硬编码 callwarden.db），二进制同 49ca6d6 功能集' `
  -RunSmokeTests
```

回执：`~/.callwarden/runtime/evidence/20261205-020137-22999606ecdd-d58e336b.json`

| 项 | 值 |
| --- | --- |
| status / rollback / error | `passed` / `false` / `null` |
| **task_db（新增字段）** | `C:\Users\wanpi\.callwarden\governance.db` |
| git_head | `22999606ecdd0d60217c4a6af8674d0d98cc0b89` |
| 新 daemon | PID 18360，`python_free`，HTTPS，ping exit 0 |
| cw-daemon.exe | 54,131,200 字节，sha256 `243ea5e8…`（与 stage/回执一致，功能集同 49ca6d6） |
| 脏工作树门禁 | `blocking_count = 0`（未使用 `-AllowDirtyWorkTree`） |
| smoke | `cw.py --version` → `callwarden 0.3.23`；`cw.py daemon ping` → ok；均 exit 0 |
| 维护窗口 | 授权并带原因，结束后通告已删除 |

部署后即时核验（daemon 已用新任务库）：

| 检查 | 结果 |
| --- | --- |
| `cw daemon ping` | ok，pid 18360，`task_db_fingerprint` = `68ad3dcd…`（与重启恢复态一致） |
| `cw task list --flat` 最新卡 | `T-1796407182190-7e6aa5bc`（CG-D1F，governance.db 最新） |
| `cw task show T-1796405071065-f58c3608` | 正常（CG-D1 卡可读，未再出现 `E_TASK_BINDING_MISSING`） |
| `runtime/current/cw.exe --version` | `cw 0.3.23` |

结论：部署脚本已按 `显式 env > config 声明 > 权威默认` 解析任务库，重跑部署后端到端一致，
不再有「部署把在途任务卡切走」的副作用。

## 6. 复核整改（V-ebe97320df7d98de1ee73390）

### 6.1 Finding

独立复核指出：首次修复读取配置时硬编码默认路径
`$env:USERPROFILE\.callwarden\daemon\daemon.json`，而脚本第 635 行已有
`Get-DaemonConfigPath()`（支持 `CW_DAEMON_CONFIG` 覆盖）且 daemon 就是用它作为 `--config`
启动的（第 673 行）；`server/daemon_autostart.py::_daemon_config_json_path` 同样支持该覆盖。
因此 `CW_DAEMON_CONFIG` 非默认时，脚本会读错配置文件并把结果注入 env（优先级最高），
在本卡要修的同型缺陷上复现。

### 6.2 整改

提交 `0bf23e03015a4790b3f406e0bcb7300680f86fb7`：把 `$daemonConfigPath` 改为
`Get-DaemonConfigPath`，与 daemon 实际 `--config` 同源。

### 6.3 验证

`PARSE OK`；用脚本内**真实** `Get-DaemonConfigPath`（AST 提取后执行）驱动四分支：

| 场景 | 输入 | 解析结果 |
| --- | --- | --- |
| `CW_DAEMON_CONFIG` 指向自定义配置（声明 `D:\tmp\custom-task.db`） | env 为空 | `D:\tmp\custom-task.db` |
| 默认配置（`daemon.json` 声明 governance.db） | env 为空 | `C:\Users\wanpi\.callwarden\governance.db` |
| 调用方显式设置 env | `D:\x\preset.db` | `D:\x\preset.db`（不被覆盖） |
| `CW_DAEMON_CONFIG` 指向不存在的文件 | env 为空 | `<USERPROFILE>\.callwarden\callwarden.db`（权威默认） |

### 6.4 整改后重跑部署

回执：`~/.callwarden/runtime/evidence/20261205-020642-0bf23e03015a-ea1e824c.json`

| 项 | 值 |
| --- | --- |
| status / rollback / error | `passed` / `false` / `null` |
| task_db | `C:\Users\wanpi\.callwarden\governance.db`（与整改前一致，默认场景未回归） |
| git_head | `0bf23e03015a4790b3f406e0bcb7300680f86fb7` |
| daemon | PID 25692，ping ok，`task_db_fingerprint` 稳定（`68ad3dcd…`） |
| 脏工作树门禁 | `blocking_count = 0` |
| smoke | `cw.py --version` / `cw.py daemon ping` 均 exit 0 |
| 任务读面 | `cw task list` 最新仍为 CG-D1F；CG-D1 卡可读 |

> 非阻断观察：本次部署末尾清理旧 `core-backup` 目录时 `Remove-Item` 报「目录不是空的」
> （`versions/20261204-222149-…core-backup`，历史遗留目录），脚本 exit 0、回执 `passed`，
> 不影响切换与回滚点。属既有清理逻辑的相邻缺陷，未在本卡修改。
