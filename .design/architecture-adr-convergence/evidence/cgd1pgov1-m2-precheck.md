# CG-D1P-GOV-1-M2 precheck：切库与回滚演练基线（只读）

- 任务：`T-1796784656200-02ad6114`
- 步骤：`S-1796784656219-03dd3974`（precheck，序号 0）
- Executor：`executor-adr-s3`
- 日期：2026-12-09
- 性质：只读核对（进程查询、配置读取、RPC 调用、`mode=ro` SQL），零写入、未改配置、未启停 daemon

## 1. 当前运行态

| 项 | 值 |
| --- | --- |
| daemon 进程 | `cw-daemon` PID **36564** |
| 可执行文件 | `C:\Users\wanpi\.callwarden\runtime\current\cw-daemon.exe` |
| 配置文件 | `C:\Users\wanpi\.callwarden\daemon\daemon.json` |
| `task_db_path` | `C:\Users\wanpi\.callwarden\callwarden.db` |
| `graph_db_path` / `governance_db_path` | 均未声明（按默认解析） |
| `toolchain_db_path` | `C:\Users\wanpi\.callwarden\callwarden.db`（**本卡不动**） |

## 2. 任务库现状（判别探针）

| 探针 | `callwarden.db` | `governance.db` | 用途 |
| --- | --- | --- | --- |
| `tasks` 总数 | 1,975 | 2,030 | 切换后计数应指向 B |
| `T-1796108999469-6b442af4-sub-1` | **0** | **1** | **B-only 判别卡**：切换成功后 daemon 必须能读到 |
| `T-1796784656200-02ad6114`（本 M2 卡） | 1（当前） | 0（切库前） | 切库前重跑增量后应出现在 B |
| `T-1796784039310-6131fba4`（M1 卡） | 1 | 1 | 已并集 |

**A-only 判别（回滚方向）**：切库后 A 不再接收新写入，M2 的 `switch`/`verify` 步骤状态在 A 停留于
`in_progress`/`pending`，而 B 中会推进为 `done`。`cw task show` 的步骤状态即可区分当前任务库。

## 3. 重启机制（读代码确认）

- `server/daemon_autostart.py` `_start_daemon_windows()`：
  - `child_env.setdefault("CW_DAEMON_TASK_DB", _config_declared_task_db(cfg_path) or DB_PATH)`；
  - 即：**配置已声明 `task_db_path` 时以配置为准**，但若启动进程环境里已有 `CW_DAEMON_TASK_DB`，
    `setdefault` 不会覆盖 → 切换脚本必须先 `os.environ.pop("CW_DAEMON_TASK_DB", None)`；
  - 启动方式：`_popen_detached_win32([daemon_bin], child_env)`（脱离 job object）。
- 停止方式：`taskkill /PID <pid> /F`（或 `/IM cw-daemon.exe /F`），停止后轮询进程消失；
- 就绪探针：`cw task show <M2 卡>` 成功返回（经 daemon RPC 读任务库）。

## 4. 切换与回滚步骤（将落为脚本）

1. **增量同步**：运行 `cgd1pgov1_m1_union.py`（幂等），把 M1 收尾步骤 + 本 M2 卡及步骤写入 B；
2. **备份配置**：`~/.callwarden/backups/m2-<ts>/daemon.json`（记录 sha256）；
3. **改配置**：仅改 `task_db_path` → `C:\Users\wanpi\.callwarden\governance.db`，其余键原样保留；
4. **重启**：停止 PID → `_start_daemon_windows()`（已清理 `CW_DAEMON_TASK_DB`）→ 轮询 `cw task show`；
5. **验收**：`cw graph-model workspace list --json`、B-only 卡可见、M2 卡步骤状态、`cw status`；
6. **回滚演练**：`task_db_path` 切回 `callwarden.db` → 重启 → 验证 M2 卡在 A 侧步骤状态（pending）；
   再切回 `governance.db` → 重启 → 验证 B 侧状态保留（done）。

每步记录：时间戳、PID、配置 sha256、命令输出摘要；失败即按 §6 回滚并停止。

## 5. 验收基线（切换前实测）

| 命令 | 当前结果（task_db=callwarden.db） |
| --- | --- |
| `cw graph-model workspace list --json` | **失败** `E_GOVERNANCE_DB_UNAVAILABLE: no such column: canonical_root` |
| `cw status` | `files: 2302 / symbols: 38961 / codegraph_source: legacy` |
| `cw task show <B-only 卡>` | 不可见（A 无此卡） |

> 注：`cw status` 的 K 层文件计数需要 `CW_CODEGRAPH_SOURCE=graph`，属 CG-D2/D3 灰度范围，
> **不在本卡**；本卡只验证治理库可用性（graph-model RPC）与任务库切换。

## 6. 失败与回滚

- 重启后 30s 内 `cw task show` 仍失败 → 立即把 `task_db_path` 改回原值并重启（脚本内置 `--rollback`）；
- 配置损坏 → 用 `m2-<ts>/daemon.json` 覆盖还原；
- 不删除任何库/数据；`governance.db` 已有 M1 备份 `m1-20261209_104119/` 兜底。

## 7. 声明写入对象

- `~/.callwarden/daemon/daemon.json`（仅 `task_db_path` 键）；
- daemon 进程重启；
- `~/.callwarden/governance.db`（daemon 正常任务写入）；
- `~/.callwarden/backups/m2-<ts>/daemon.json`；
- 回滚窗口内 `callwarden.db` 接收短时 daemon 任务写入（演练后冻结）。

## 8. 本步未执行的动作

- 未改 `daemon.json`、未启停 daemon、未写任何库；未触碰 EPIC 与 CG-D1 其它卡。
