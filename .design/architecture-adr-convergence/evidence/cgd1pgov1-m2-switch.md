# CG-D1P-GOV-1-M2 switch：任务库切回 governance.db

- 任务：`T-1796784656200-02ad6114`
- 步骤：`S-1796784656220-03dfeda4`（switch，序号 1）
- Executor：`executor-adr-s3`
- 日期：2026-12-09
- 脚本：`cgd1pgov1_m2_switch.py`（`--target governance --sync`，失败自动还原配置并重启）

## 1. 执行摘要

| 项 | 值 |
| --- | --- |
| 目标 | `C:\Users\wanpi\.callwarden\governance.db` |
| 配置备份 | `~/.callwarden/backups/m2-20261209_105157/daemon.json` |
| 配置 sha256（前 → 后） | `ee02040f…d22e` → `54d4f534…2038` |
| 增量同步（切库前） | inserted **75** / updated **5** / FK **433** |
| 旧 daemon PID | 36564 |
| 新 daemon PID | **13356** |
| 就绪轮询 | 成功，第 1 次尝试即通过（`cw task show M2` 返回） |
| 总耗时 | 3.6s |

增量同步报告：`~/.callwarden/backups/m2-20261209_105157/sync-before-switch.json`
（把 M1 收尾步骤、M2 卡及步骤、executor 后续 lease/report 事件写入 governance.db）。

## 2. 切换后即时验证

| 检查 | 切换前 | 切换后 |
| --- | --- | --- |
| `cw graph-model workspace list --json` | `E_GOVERNANCE_DB_UNAVAILABLE: no such column: canonical_root` | **成功**，返回 workspaces 列表（含 `canonical_root`/`repo_id`/`kind`） |
| `cw task show T-1796108999469-6b442af4-sub-1`（B-only 卡） | 不可见 | **可见**（Status: closed） |
| `cw task show T-1796784656200-02ad6114`（本卡） | 可见（A 侧） | 可见；步骤 #3/#4 为 pending，治理投影 `lifecycle_status=in_progress` |

B-only 卡可见是「daemon 实际读取 governance.db」的直接证据（该卡只存在于 B）。

## 3. 配置变更（仅一个键）

```diff
- "task_db_path": "C:\\Users\\wanpi\\.callwarden\\callwarden.db"
+ "task_db_path": "C:\\Users\\wanpi\\.callwarden\\governance.db"
```

其余键（`graph_db_path` 未声明、`toolchain_db_path`、`data_root`、`registry_db_path`、
`stage_toggle_db_path`、`audit_db_path` 等）保持不变。

## 4. 重启方式（与 precheck §3 一致）

1. `taskkill /IM cw-daemon.exe /F` 停止 PID 36564，轮询进程消失；
2. 清理 `CW_DAEMON_TASK_DB` 环境变量后调用
   `callwarden.server.daemon_autostart._start_daemon_windows()`（`daemon.json` 已声明
   `task_db_path`，配置优先）；
3. `cw task show M2` 轮询就绪，新 PID 13356。

## 5. 失败回滚能力

脚本内置：任一步异常 → 用本步骤备份 `daemon.json` 覆盖还原 → 停止并以原配置重启 →
再次轮询就绪后才退出（本次未触发）。整库兜底：`m1-20261209_104119/governance.db`。

## 6. 红线核对

- 未删除任何数据；未改 `graph_db_path` / `toolchain_db_path` / `audit_db_path`；
- 未执行 `cw refresh --all`；未触碰 EPIC 与 CG-D1 其它卡。
