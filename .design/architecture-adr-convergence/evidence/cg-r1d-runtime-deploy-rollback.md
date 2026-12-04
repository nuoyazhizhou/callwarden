# CG-R1-D：1.96.0 runtime 部署尝试与回滚 —— 交付证据

- 任务：`T-1796393867020-50704040`
- 关联：CG-R1（`T-1796390706256-64385a3c`，rust 工具链升至 1.96.0）已 closed
- **结论：本卡目标未达成（current 未运行 1.96 构建），已按用户裁决回滚到部署前 runtime。**

## 1. 部署执行（技术成功）

走仓库权威脚本，非手工替换：

```powershell
.\scripts\refresh_shared_runtime.ps1 -TaskId T-1796393867020-50704040 `
  -Configuration release -MaintenanceWindow `
  -MaintenanceReason 'CG-R1 后部署 1.96.0 构建的 runtime（…）'
```

脚本自检 `status = passed`，`rollback = false`，`error = null`；receipt：

`~/.callwarden/runtime/evidence/20261204-222149-a7c4b56ff025-c7cb2feb.json`

| 项 | 值 |
| --- | --- |
| git_head | `a7c4b56ff0257e4f601f775ada3dea12296c5acc`（会话 HEAD） |
| configuration | release |
| 构建窗口 | 14:21:49Z → 14:37:19Z（约 15.5 分钟，target-dir `rust_ext/target/stage-refresh`） |
| 新 cw-daemon.exe | 51,247,104 字节，sha256 `ebbfd316…`（= Reviewer 独立复跑值，跨口径一致） |
| 新 cw.exe / cw-client.exe | 38,880,256 / 31,997,952 |
| core 扩展 | 仓库 `callwarden_core.pyd` 与 Python314 site-packages pyd 双落点替换，sha256 `500dbd97…`，原文件备份到 `versions/20261204-222149-….core-backup` |
| 旧 daemon | pid 45272，`shutdown_rpc` 优雅 drain 退出 |
| 新 daemon | pid 11732（CreateProcess breakaway 被 job 拒绝 → 改 WMI 派生），ping ok（`python_free`，HTTPS） |
| 维护窗口 | 通告写入 → 删除，`maintenance.authorized = true` |

### 1.1 首次调用失败：脚本被写入重复 BOM

首次运行时 PowerShell 在解析期失败：

```text
ParserError: ...refresh_shared_runtime.ps1:3:1
意外属性"CmdletBinding"。
```

根因：文件首字节为 `EF BB BF EF BB BF`（**两个** UTF-8 BOM）。PowerShell 只剥一层，剩余 `U+FEFF`
后接 `#!`，首行不再是注释，`[CmdletBinding()]` 位置随之非法。`git diff` 确认该文件**全部未提交改动
只有这一个重复 BOM（1 行，无实质内容）**，故按 HEAD 还原（还原后首字节 `EF BB BF 23 21 2F`），
并全仓扫描 `*.ps1/*.py/*.toml/*.yml` 确认无其它双 BOM 文件。首次失败发生在解析期，未构建、未停进程、
未替换任何文件。

## 2. 阻断性副作用：任务权威被切换

部署后 `cw task` 读面全部失败：

```text
E_TASK_BINDING_MISSING: task=T-... 缺少 task_workspace_bindings 绑定
E_TASK_NOT_FOUND_OR_UNAUTHORIZED: task T-... 不存在或无权访问
```

只读取证（`sqlite3 ...?mode=ro`，未写任何库）：

| 库 | tasks 行数 | 含 CG-R1 / CG-D | bindings 表 | bindings 行数 |
| --- | --- | --- | --- | --- |
| `~/.callwarden/governance.db`（71.1 MB） | 1961 | 是（两卡都在） | 有 | 2161 |
| `~/.callwarden/callwarden.db`（1633 MB） | 1952 | 否 | 有 | 2152 |

两卡 binding 行齐全（`workspace_id = 1`，`workspace_binding_id = tb-<task>-4baea3ff12c2ea5c`），
**不是数据丢失**。根因链：

1. `~/.callwarden/daemon/daemon.json` 已声明 `task_db_path = ~/.callwarden/governance.db`；
2. 旧部署二进制**无视**该键（这正是 ADR-S3 那批卡的议题之一）；
3. 新二进制开始生效 → 读面切到 `task_db_path` 指向的库/命名空间，旧卡的 binding 与之不匹配；
4. 部署后 `workspace list` 将 callwarden 报为 `#36`（部署前为 `#1`）。

**为什么会带上这个改动**：本次部署从**工作树**构建，而工作树有 432 个他人未提交改动，其中包含
ADR-S3 在途的切库/配置切换工作。即 `git_head` 只记录提交号，**实际编译输入是带 drift 的工作树**。

## 3. 回滚（已执行并验证）

用户裁决：回滚到部署前 runtime。

| 步骤 | 结果 |
| --- | --- |
| 停止新 daemon | `cw daemon stop` → `rpc_graceful`，pid 11732 退出 |
| 还原三二进制 | `previous-20261204-223700` → `current/`：cw-daemon 51,427,840 / cw.exe 38,903,808 / cw-client 31,991,808 |
| 还原 core 扩展 | `versions/20261204-222149-….core-backup` 两处 pyd → 仓库 37,031,424、site-packages 37,039,104 |
| 启动 daemon | `cw daemon start` → pid 13340，`daemon ping` ok |
| 治理读面复核 | `cw task show T-1796393867020-50704040` 正常（3 步、进度可读） |

回滚后 `current/` 已回到 1.93.1 构建（体积与部署前逐字节一致）。

## 4. 遗留与重做前置条件

1. **本卡目标未达成**：`current` 不是 1.96 构建。1.96 的三二进制与 pyd 仍在
   `rust_ext/target/stage-refresh`（或被回滚覆盖前的 stage 目录），可复用但需重新走一次部署。
2. **重做前置条件（硬性）**：
   - ADR-S3 的「任务权威切库」正式完成并提交，`task_db_path` / registry 语义确定；
   - 工作树 drift 收敛，或部署流程改为**从干净 worktree / 指定 commit 构建**（当前脚本从
     `$RepoRoot` 工作树构建，会把任何在途改动带上生产——这是本次事故的结构性根因）；
   - 部署脚本首行重复 BOM 若再次出现，需按 HEAD 还原（已确认当前干净）。
3. **建议的流程修复（非本卡 scope）**：`refresh_shared_runtime.ps1` 增加「构建输入 = 显式
   commit / 干净 worktree」校验（例如 `git status --porcelain` 非空即 warn 或 fail-closed），
   避免 `git_head` 记录与实际编译输入不一致。
