# CG-D1P-RUNTIME precheck：任务库权威统一 + 部署含 C1/C2/D2 的 runtime

- 任务：`T-1796686653832-0e661544`「[ADR-S3] CG-D1P-RUNTIME：任务库权威统一 + 部署含 C1/C2/D2 的 runtime」
- 步骤：`S-1796686653857-0fddaae0`（precheck，序号 0）
- Executor：`executor-adr-s3` / `executor-adr-s3-inst1` / `executor-adr-s3-20261203`
- 日期：2026-12-08
- 性质：**只读核验**（进程/文件清点 + 两个任务库 `mode=ro` 计数 + 仓库静态核对），零配置修改、零部署、零生产数据写入

## 1. 当前运行态

| 项 | 实测值 |
| --- | --- |
| daemon 进程 | `cw-daemon.exe` pid=27584，Created 2026-12-08 00:28:55 |
| 可执行路径 | `C:\Users\wanpi\.callwarden\runtime\current\cw-daemon.exe` |
| 命令行 | `C:\Users\wanpi\.callwarden\runtime\current\cw-daemon.exe`（**无 `--config`**，靠默认配置根） |
| exe 大小 / mtime | 56,235,520 B / 2026-12-06 08:09:10 |
| exe SHA-256 | `E6744F6D5FB20185A9CDB5C1F26F2E89280A5C7A93F96992CF0EFAEA7969E95B` |
| 客户端 shell `CW_DAEMON_TASK_DB` | 未设置（空），故当前任务库由「配置/默认」决定 |
| `cw status` | `status=ok`，`workspace_instance_id=4baea3ff12c2ea5c`，files=2301 / symbols=38875 / calls=290416 |

结论：当前运行的是 **12-06 旧二进制**，早于 CG-C1（`b624f6a`，12-07 23:19）、CG-C2（`8e4cec4`，12-07 23:39）
与 CG-D2（`60b5bff`，12-08），因此生产 daemon 不含 C1/C2/D2 能力（缺口 G-D1-5）。

## 2. `daemon.json` 现状（缺口 G-D2-ENV-1）

路径：`C:\Users\wanpi\.callwarden\daemon\daemon.json`，SHA-256
`54D4F534DA97376EA7C3F248E6E3328D5E7B13B107B3EDAD38FB296B8AAE2038`

关键字段：

```json
{
  "task_db_path":   "C:\\Users\\wanpi\\.callwarden\\governance.db",
  "toolchain_db_path": "C:\\Users\\wanpi\\.callwarden\\callwarden.db"
}
```

## 3. 任务库权威证据（`mode=ro` 计数，2026-12-08）

| 库 | `tasks` 总数 | `title LIKE '%CG-D%'` | `title LIKE '%CG-C%'` | 说明 |
| --- | --- | --- | --- | --- |
| `callwarden.db` | 1,959 | **5** | **2** | 当前 D1/D2/D3 + 本卡 + FTS 前置卡；CG-C1/C2 |
| `governance.db` | 2,008 | 11 | 0 | 11 张均为**旧阶段已 closed 的部署卡**（CG-D1/`1F`..`1M`、`1N/O/P/Q/R`），与当前 D 组无关；无 CG-C 卡 |

交叉验证：经 daemon（当前进程）查询 `cw task list` 可见 D1（`T-1796655786003-145dc7b4`）、
D2（`T-1796655786359-29a34824`，closed）、D3（`T-1796654835333-bc0f8c10`）与本卡 / FTS 前置卡，
`cw task show` 正常 ⇒ **当前任务权威 = `callwarden.db`**。

⇒ 配置声明 `governance.db` 与真实权威不一致。若按配置重启（不显式钉 env），任务权威会被切到
`governance.db`，D 组卡不可见（D2 演练已实测 `E_TASK_NOT_FOUND_OR_UNAUTHORIZED` /
`E_TASK_WORKSPACE_UNBOUND`）。

## 4. 待部署新二进制

| 项 | 实测值 |
| --- | --- |
| 路径 | `C:\git_work\callwarden\rust_ext\target\release\cw-daemon.exe` |
| 大小 / mtime | **55,747,072 B** / 2026-12-08 00:20:38 |
| SHA-256 | `89CC0D8B55072BBF79D0B95DCB98D6F2F4050E984C186C3B8BE8299DBBB33433` |
| 内容 | 含 CG-C1（正文三级回源）、CG-C2（FTS5 trigram）、CG-D2（`CW_CODEGRAPH_SOURCE` 灰度开关） |

## 5. 任务库解析链（静态核对，决定实施方式）

`rust_ext/src/daemon/config.rs`：

- `resolve_authority_task_db_path()` 优先级 = `CW_DAEMON_TASK_DB` env > `--config` 显式 `task_db_path` > `default_authority_task_db_path()`（`~/.callwarden/callwarden.db`）；
- 旧配置 JSON 缺该键时 `#[serde(default = "default_authority_task_db_path")]` 直接落权威路径。

`server/daemon_autostart.py`：

- `_config_declared_task_db(cfg_path)` 读取配置声明值；
- `_start_daemon_windows()` 以 `child_env.setdefault("CW_DAEMON_TASK_DB", <配置声明值> or <权威默认>)` 注入 ⇒ **客户端进程 env 优先**，未设置时按配置；
- `spawn_http_daemon()` 显式传 `--config <data_root>/daemon.json`（当前运行进程为 `_start_daemon_windows` 裸启动，仍读取默认配置根）。

⇒ 修复方式：把 `daemon.json.task_db_path` 改为 `C:\Users\wanpi\.callwarden\callwarden.db`，
并在**未设置** `CW_DAEMON_TASK_DB` 的干净客户端环境中重启，即可证明「按配置重启不丢卡」。

## 6. 数据根基线（用于不变性比对）

| 文件 | 字节 | SHA-256 |
| --- | --- | --- |
| `graph.db` | 17,408,000 | `38304578568EAC7841176B87A70D4D2B85F1E3E20833FF5BD688F596BF172ADC` |
| `cas.db` | 126,443,520 | `5A571FC8FA76015D6EE97CC6E964B04925B298EDA47B1D985EFD1155E7EC355A` |
| `callwarden.db` | 1,712,381,952 | 未固定（治理写入会变；以大小 + WAL checkpoint 说明） |
| `governance.db` | 78,401,536 | 不参与本卡判定（旁路过期库） |

## 7. 实施计划（后续步骤）

1. **implement**：备份 `daemon.json` → 改 `task_db_path` 为 `callwarden.db` → 停 daemon →
   备份 `runtime/current` → 替换为新 exe → 在干净 env（显式清除 `CW_DAEMON_TASK_DB`）下按配置重启 →
   `cw daemon ping` / `cw status` 就绪；
2. **test**（重启不丢卡与能力冒烟）：
   - `cw task show` D1 / D2 / D3 + 本卡 + FTS 卡，`lifecycle_status` 与 `workspace binding` 正常；
   - `cw status` 含 `codegraph_source`（D2 观测面）；
   - C1 正文三级回源冒烟（读 `rust_ext/src/daemon/services/search.rs` 符号正文）；
   - C2 `search_symbols` 冒烟（`query_graph_search` 命中 `search.rs:52`）；
   - 再重启一次，确认第二/第三次重启仍不丢卡（配置持久生效）；
   - `graph.db` / `cas.db` hash 不变性；
3. **audit**：汇总 + 回滚预案（恢复 `previous-*` 与备份 config）。

## 8. 回滚预案

- 配置：`daemon.json` 备份后原样恢复（SHA-256 应回到 `54D4F534…2038`）；
- runtime：`runtime/previous-<ts>` 目录整体回滚 `cw-daemon.exe`，按回滚脚本以显式
  `CW_DAEMON_TASK_DB=callwarden.db` 启动（D2 演练已验证治理面恢复）；
- 库文件：本卡**不移动、不改名、不删除**任何 `*.db`。

## 9. 红线核对

- 本步只读：未修改 `daemon.json`、未替换 exe、未启停 daemon、未写任何库；
- 未触碰 EPIC `T-1796108999469-6b442af4`（保持 `in_progress`）；
- D1 `T-1796655786003-145dc7b4`、D3 `T-1796654835333-bc0f8c10` 保持 `open/in_progress`，本卡不 claim 它们。
