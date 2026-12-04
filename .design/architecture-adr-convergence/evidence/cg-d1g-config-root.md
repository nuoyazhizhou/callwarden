# CG-D1G：部署脚本 daemon 默认配置根去硬编码 —— 交付证据

- 任务：`T-1796426138543-1d1a5dd0`
- 范围：
  - `scripts/refresh_shared_runtime.ps1`（`Get-DaemonConfigPath` 默认根）
  - `server/daemon_autostart.py`（`_daemon_config_json_path` 默认根）
  - `tests/test_daemon_autostart.py`（新增契约/静态回归测试）
  - `docs/deployment.md`（配置文件路径说明）
- 结论：**已修复**。两侧默认配置根不再硬编码 `%USERPROFILE%`，统一为
  `CALLWARDEN_HOME > USERPROFILE > HOME`（与 daemon 侧 `default_callwarden_dir()`
  一致）；默认场景行为不变。

---

## 1. 缺陷

`scripts/refresh_shared_runtime.ps1` 的 `Get-DaemonConfigPath`（原第 638 行）：

```powershell
$base = Join-Path $env:USERPROFILE ".callwarden\daemon"
```

`server/daemon_autostart.py::_daemon_config_json_path` 同样只看平台默认
（Windows `~/.callwarden/daemon`，其他 `/var/lib/callwarden`）。

而 daemon 侧 `default_callwarden_dir()`（`rust_ext/src/daemon/daemon_server_handlers.rs:33`）
与验收 harness 的 run 根隔离约定均按 `CALLWARDEN_HOME > USERPROFILE > HOME` 解析。
影响：显式设置 `CALLWARDEN_HOME` 的隔离/多实例环境里，部署脚本与 autostart 仍把
`--config` 指向生产 `~/.callwarden/daemon/daemon.json`，可能读写生产配置，
违背隔离预期。

## 2. 修复

### 2.1 部署脚本（PowerShell）

新增 `Get-CallwardenHomeRoot()`，`Get-DaemonConfigPath()` 改为：

```text
显式 CW_DAEMON_CONFIG
  > <home_root>/.callwarden/daemon/daemon.json
    home_root = CALLWARDEN_HOME > USERPROFILE > HOME
```

主目录三变量全缺失时 **fail-closed** 抛错（避免 `Join-Path` 以空串生成相对路径、
把配置写进当前工作目录）。

### 2.2 Python autostart

`_daemon_config_json_path()` 同口径：
- `CW_DAEMON_CONFIG` 优先；
- Windows：`CALLWARDEN_HOME > USERPROFILE > HOME` + `/.callwarden/daemon/daemon.json`，
  三者全缺失时 `RuntimeError`（fail-closed）；
- 非 Windows：默认仍 `/var/lib/callwarden/daemon.json`，仅显式 `CALLWARDEN_HOME`
  时改用 `<CALLWARDEN_HOME>/.callwarden/daemon/daemon.json`（不改变无变量时的
  生产默认）。

## 3. 验证

### 3.1 语法

| 检查 | 命令 | 结果 |
| --- | --- | --- |
| PowerShell 语法 | `[Parser]::ParseFile(...)` | `parse_errors=0` |
| Python 编译 | `python -m py_compile server/daemon_autostart.py` | exit 0 |

### 3.2 部署脚本四分支（AST 提取真实函数后执行）

| 场景 | 输入 | 实际输出 |
| --- | --- | --- |
| CALLWARDEN_HOME | `CALLWARDEN_HOME=<TEMP>\cw-home`，无 CW_DAEMON_CONFIG | `<TEMP>\cw-home\.callwarden\daemon\daemon.json` |
| USERPROFILE 回落 | CALLWARDEN_HOME 为空 | `C:\Users\wanpi\.callwarden\daemon\daemon.json` |
| 显式覆盖 | `CW_DAEMON_CONFIG=<TEMP>\custom.json` | `<TEMP>\custom.json` |
| 三变量全缺失 | 清空 CALLWARDEN_HOME/USERPROFILE/HOME | `throw`：无法确定用户主目录…拒绝以相对路径推导 |
| 恢复后默认 | 还原环境 | `C:\Users\wanpi\.callwarden\daemon\daemon.json`（与修复前一致） |

### 3.3 pytest

```text
tests/test_daemon_autostart.py
  TestDaemonConfigPath：5 个分支用例（override / CALLWARDEN_HOME / 空白裁剪 /
  Windows USERPROFILE / Windows fail-closed / 非 Windows 默认）+ 部署脚本静态回归
  → 36 passed, 1 skipped
tests/test_daemon_autostart.py tests/test_graph_model_migration_restart.py
tests/test_refresh_shared_runtime_task_id.py → 53 passed, 1 skipped（合计）
tests/test_daemon_autostart_windows.py → 58 passed
```

静态回归 `test_refresh_script_has_no_hardcoded_userprofile_config_root` 锁定：
脚本必须包含 `CALLWARDEN_HOME` 与 `Get-DaemonConfigPath`，且不得再出现
`Join-Path $env:USERPROFILE ".callwarden\daemon"`。

## 4. 边界与不做的事

- **Rust daemon 自身默认路径不变**：`data_root::default_data_root()` 仍为
  `%USERPROFILE%\.callwarden\daemon` / `/var/lib/callwarden`；本卡只修
  「脚本/autostart 传给 `--config` 的路径推导」。由于两处启动器都显式传
  `--config`，daemon 的默认分支在正常路径上不生效，无需改动 Rust（改动会扩大
  数据根语义与迁移面）。
- **不改变无 CALLWARDEN_HOME 时的生产行为**：Windows 仍
  `~/.callwarden/daemon/daemon.json`；非 Windows 仍 `/var/lib/callwarden`。
- 未触碰任何数据库文件；本卡无 runtime 二进制变更，无需重跑部署。

## 5. 提交

- 代码 + 测试 + 文档 + 本证据：见任务 `T-1796426138543-1d1a5dd0` 的提交（含 task_id）。
