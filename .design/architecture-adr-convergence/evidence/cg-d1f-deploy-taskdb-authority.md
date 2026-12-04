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

修复提交后从干净 worktree 重跑 `refresh_shared_runtime.ps1`，要求：
- 回执 JSON `task_db` == `~/.callwarden/governance.db`；
- 新 daemon ping ok、PID 存活、hash 与 stage 一致；
- 部署后 `cw task show T-1796405071065-f58c3608` 与 `cw task list` 仍正常（任务库未被切走）。

> 重跑结果见本节续（部署完成后追加）。
