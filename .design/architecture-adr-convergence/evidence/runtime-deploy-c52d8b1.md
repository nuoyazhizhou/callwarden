# 部署 runtime（`c52d8b1`，CG-D1N/O/P/Q/R）—— 交付证据

- 任务：`T-1796436649050-48221020`
- 范围：用 `scripts/refresh_shared_runtime.ps1 -TaskId` 部署 `c52d8b1` 到 `~/.callwarden/runtime/current`
- 结论：**部署成功**（`status=passed`、`rollback=false`、`error=null`；daemon PID 33440；任务库 `governance.db`）

## 1. 前置条件

| 项 | 值 |
| --- | --- |
| 构建树 | `C:\git_work\cw-deploy\callwarden`（detached，`git status --porcelain` 为空） |
| 构建 HEAD | `c52d8b1188ed2d2a6a4b364d0c3f658d8638a691` |
| 脏树门禁 | 未使用 `-AllowDirtyWorkTree` |
| 维护窗口 | 单参数 `-TaskId` 授权（脚本默认维护窗口，CG-D1J） |

## 2. 回执

| 字段 | 值 |
| --- | --- |
| 回执文件 | `~/.callwarden/runtime/evidence/20261205-101058-c52d8b1188ed-c5fd886b.json` |
| runtime_version | `20261205-101058-c52d8b1188ed-c5fd886b` |
| status / rollback / error | `passed` / `false` / `null` |
| daemon | 停 PID 10760（drain + 退出）→ 起 PID 33440（WMI 派生；CreateProcess breakaway 被 job 拒绝，脚本自动回退） |
| `cw-daemon.exe` sha256 | `f5805e373ecbeb92c62200f158ca86021e2df158448530556864aa96ce059424` |

## 3. 运行态核验

| 检查 | 实测 |
| --- | --- |
| `cw daemon ping` | `status=ok`，`pid=33440`，`transport=https`，`task_db_fingerprint=68ad3dcd…`，`authority_id` 正常 |
| `runtime/current/cw.exe --version` | `cw 0.3.23` |
| 任务库 | `C:\Users\wanpi\.callwarden\governance.db`（未变更） |
| 回执 git_head | 与部署目标 `c52d8b1` 一致 |

## 4. 本次进入 runtime 的路径修复

- CG-D1N：daemon 默认路径（`data_root::user_home`、`default_codegraph_db_path`、daemon.toml 探测）统一 `CALLWARDEN_HOME`
- CG-D1O：CLI/bin（`user_home_dir`、runtime/security/task/cw_agent）与部署脚本 home 根统一
- CG-D1P：Python 消费方（audit key、daemon_config、journal、盲评、agent pid/log、registry、pyinstaller entry）跟随 `CALLWARDEN_DIR`
- CG-D1Q：server 薄客户端（会话文件、runtime 根、codegraph 兜底库、daemon 二进制探测）跟随 `CALLWARDEN_HOME`
- CG-D1R：12 个 daemon handler 的 `default_callwarden_dir` 去重并委托 `user_home_root()`，修复空白值拼相对路径

## 5. 数据安全

未移动、删除或重建 `callwarden.db` / `governance.db`；仅经 daemon 正常 API 读写任务状态。
