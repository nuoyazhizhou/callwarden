# CG-D1M 收尾：runtime 部署（`13ce667`）—— 交付证据

- 任务：`T-1796432478079-26e80a00`
- 关联：CG-D1H `T-1796426619683-234e9728`、CG-D1I `T-1796427840487-60dd7ab0`、
  CG-D1K `T-1796428944772-7d63cafc`、CG-D1L `T-1796430957222-0cc11b34`、
  CG-D1M `T-1796431338851-e7a05d5c`（均已 closed）
- 范围：用仓库权威脚本 `scripts/refresh_shared_runtime.ps1` 部署 `13ce667` 构建的三二进制与 `callwarden_core`
- 结论：**部署成功**（`status=passed`、`rollback=false`；运行态 `current` = `13ce667` 构建，
  daemon PID 10760，任务库 = `governance.db`）

---

## 1. 前置条件（满足，未使用豁免）

| 项 | 状态 |
| --- | --- |
| 构建输入 | 干净 worktree `C:\git_work\cw-deploy\callwarden`（detached HEAD） |
| 构建 HEAD | `13ce6675e00869e3ce72e505430c0771002646b9` |
| 脏工作树门禁 | `tracked_modified=[]`、`untracked_in_build_input=[]`、`blocking_count=0`；**未使用** `-AllowDirtyWorkTree` |
| 维护窗口 | 单参数 `-TaskId`（CG-D1J 默认授权），原因自动生成并落 `maintenance.json` |
| 主目录口径 | 进程环境 `CALLWARDEN_HOME`/`CW_DAEMON_CONFIG`/`CW_DAEMON_TASK_DB` 均为空，`USERPROFILE=C:\Users\wanpi` |

## 2. 部署回执

| 字段 | 值 |
| --- | --- |
| 回执 | `~/.callwarden/runtime/evidence/20261205-090138-13ce6675e008-b3643124.json` |
| runtime_version | `20261205-090138-13ce6675e008-b3643124` |
| started_at → finished_at | `2026-12-05T01:01:38Z` → `2026-12-05T01:11:18Z`（约 9m40s，含增量 release 构建） |
| status / rollback / error | `passed` / `false` / `null` |
| daemon | 停 PID 25692（`shutdown_rpc`，drain + 退出确认）→ 起 PID 10760（WMI 派生） |
| 回滚点 | `~/.callwarden/runtime/previous-20261205-091058`；`core-backup` 位于 `runtime/versions/20261205-090138-…core-backup` |

## 3. 运行态核验

| 检查 | 期望 | 实测 |
| --- | --- | --- |
| 回执 `task_db` | `governance.db` | `C:\Users\wanpi\.callwarden\governance.db` |
| `runtime/current/cw-daemon.exe` | 与回执一致 | sha256 `54908db3684addcd4bd39ee43a7081832fc3aaf1535eee6be361d3b0cf05cce6` |
| daemon 进程 | 存活且 PID 与回执一致 | PID 10760；`daemon_runtime.sha256 == expected_sha256` |
| `cw daemon ping` | ok | ok；`transport=https`；`task_db_fingerprint=68ad3dcd…`；`python_free` |
| `runtime/current/cw.exe --version` | 0.3.23 | `cw 0.3.23` |
| smoke（默认开启） | 全 exit 0 | `cw.py --version` = 0；`cw.py daemon ping` = 0 |
| 任务读面 | 本任务卡可读 | `cw task show T-1796432478079-26e80a00` 正常 |
| manifest 落点 | `<USERPROFILE>/.callwarden` | `http-daemon.S-1-5-21-…manifest.json` 更新于 09:11:13（CG-D1M 修复的路径在本机命中生产 home） |

## 4. 本次部署覆盖的路径修复

- CG-D1H：裸启动默认配置根 `CW_DAEMON_DATA_ROOT > CALLWARDEN_HOME/.callwarden/daemon > 平台默认`；
- CG-D1I：权威任务库默认路径复用 `user_home_root()`；
- CG-D1K / CG-D1L：Python `USER_HOME`/`CALLWARDEN_DIR`/`DB_PATH` 及 bridge/shadow 消费者统一；
- CG-D1M：`http_manifest_dir()` 复用 `user_home_root()`，隔离 harness 只设 `CALLWARDEN_HOME` 即可避开生产 manifest。

## 5. 遗留（不影响本次生产部署，均属隔离语义）

以下位置仍只读 `USERPROFILE/HOME` 或裸 `expanduser("~")`，在 `CALLWARDEN_HOME` 隔离 run 根下会回落到生产目录；
生产（`CALLWARDEN_HOME` 未设）行为不变，故未纳入本次部署范围：

- Rust：`daemon/config.rs::default_codegraph_db_path()`、`daemon/data_root.rs::user_home()`（连带
  `default_data_root()` 的 `registry.db`/`stage_toggle.db`/`DaemonConfig.data_root`）、
  `daemon/build_journal.rs` 与 `daemon/resources.rs` 的 daemon.toml 探测、
  `cli/config.rs::dirs_home()`（且 Windows 优先级为 `HOME > USERPROFILE`）、
  `cli/runtime.rs`、`cli/security.rs`、`cli/task.rs`、`bin/cw_agent.rs`；
- PowerShell：`refresh_shared_runtime.ps1` 的 `$RuntimeRoot`/`$DaemonCwd` 与任务库回退兜底；
- Python：`db/db_audit_chain.py`、`db/db_task_gate.py`、`journal_store.py`、`experiments/blind_review_protocol.py`、
  `cli/main.py` 的 agent pid/log 与 experiments 目录、`cli/agent_registry.py`。

## 6. 数据安全

- 未移动、删除或重建 `~/.callwarden/callwarden.db` 与 `governance.db`；
- 仅经 daemon 正常 API 读写任务状态；
- 部署后 `cw refresh` 未执行（本次无源码/索引变更需要回填）。
