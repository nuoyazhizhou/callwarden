# CG-D1J：部署脚本单参数化（仅 `-TaskId` 必填）—— 交付证据

- 任务：`T-1796427841661-a6de1c54`
- 范围：`scripts/refresh_shared_runtime.ps1`（param 默认值 + 维护原因自填）、
  `tests/test_refresh_shared_runtime_task_id.py`（参数契约静态回归）、`TOOLS.md`
- 结论：**已完成**。调用方只需注入 `-TaskId`，脚本默认执行 release 构建、
  维护窗口切换与冒烟测试；安全门禁（脏工作树 fail-closed）不降级。

---

## 1. 需求

原调用需要：

```powershell
.\scripts\refresh_shared_runtime.ps1 -TaskId T-... `
  -Configuration release -MaintenanceWindow -MaintenanceReason '...' -RunSmokeTests
```

其中 `-MaintenanceWindow` / `-MaintenanceReason` / `-RunSmokeTests` 每次都要重复补传，
且缺少 `-MaintenanceReason` 会直接 `throw`。需求：只注入一个 `TaskId` 即可完整执行。

## 2. 变更

### 2.1 参数默认值

| 参数 | 变更前 | 变更后 |
| --- | --- | --- |
| `-TaskId` | Mandatory | **保持 Mandatory**（唯一必填，语法门禁 `^T-[0-9]+-[0-9a-z-]+$` 不变） |
| `-Configuration` | `"release"` | 不变 |
| `-RunSmokeTests` | 默认关闭 | **默认 `$true`**（`-RunSmokeTests:$false` 可关闭） |
| `-MaintenanceWindow` | 默认关闭 | **默认 `$true`**（`-MaintenanceWindow:$false` 可显式关闭） |
| `-MaintenanceReason` | 空则 `throw` | **空则自动生成**含 `TaskId` 的可追溯原因 |
| `-AllowDirtyWorkTree` | 默认关闭 | **不变（仍默认关闭）**，豁免原因校验不变 |
| `-RestartMcp` / `-NoPersistDaemonPath` / `-KeepVersions` | 默认值 | 不变 |

自动原因格式：

```text
TaskId <task_id> 单参数部署授权（脚本默认维护窗口，CG-D1J）
```

该原因会写入部署回执 `maintenance.reason`，保持授权可追溯；`-MaintenanceWindow:$false`
时原有「存在健康 daemon 且未授权则拒绝」逻辑仍然生效。

### 2.2 文档

`TOOLS.md` §9 示例改为单参数，并补充 `-MaintenanceWindow:$false` /
`-RunSmokeTests:$false` 的关闭方式；删除早已不存在的 `-StartBridge/-RestartBridge`
示例（与当前参数表不符）。

## 3. 验证

### 3.1 PowerShell 语法与参数表（AST 实测）

```text
parse_errors=0
TaskId            | mandatory=Mandatory = $true | default=<none>
Configuration     | default="release"
RunSmokeTests     | default=$true
MaintenanceWindow | default=$true
AllowDirtyWorkTree| default=<none>
```

### 3.2 自动原因分支（执行脚本中的真实代码块）

从源文件正则提取该 `if` 块并用 `Invoke-Expression` 执行（变量注入）：

| 输入 | 输出 |
| --- | --- |
| `MaintenanceWindow=$true, Reason=""` | `TaskId T-1796427841661-a6de1c54 单参数部署授权（脚本默认维护窗口，CG-D1J）` |
| `MaintenanceWindow=$true, Reason="自定义说明"` | `自定义说明`（不被覆盖） |
| `MaintenanceWindow=$false, Reason=""` | 空（不生成授权原因） |

### 3.3 自动化回归

```text
python -m pytest tests/test_refresh_shared_runtime_task_id.py -q
→ 4 passed
```

新增两条：
- `test_refresh_runtime_single_param_defaults`：断言两开关默认 `$true`、
  `AllowDirtyWorkTree` 仍默认关闭、原因可自动生成、不再因缺少原因 `throw`；
- `test_refresh_runtime_only_taskid_is_mandatory`：断言参数表唯一 Mandatory 为 `TaskId`。

## 4. 安全边界（刻意不放松）

- `-AllowDirtyWorkTree` 仍默认关闭（把未提交改动编进生产的历史事故防线不变）；
- `-MaintenanceWindow:$false` 仍触发原有健康 daemon 拒绝逻辑；
- TaskId 语法门禁、部署任务库解析（CG-D1F）、构建/切换/回滚逻辑均未改动；
- 本卡**未执行真实部署**（未获本次维护窗口指令），验证为 AST + 真实分支执行 +
  静态回归。

## 5. 行为变更披露

此前「未显式申请维护窗口就拒绝部署」的硬门禁，现在对**脚本调用**默认放行
（原因自动落账）。这是用户明确要求（"只需要注入一个 taskid"）的单参数化，
`-MaintenanceWindow:$false` 可恢复严格模式。任务引擎自动调用该脚本时同样受益。
