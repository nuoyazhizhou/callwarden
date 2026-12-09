# CG-D1P-GOV-1-M2 audit：切库与回滚演练收口

- 任务：`T-1796784656200-02ad6114`
- 步骤：`S-1796784656220-03e1449c`（audit，序号 4）
- Executor：`executor-adr-s3`
- 日期：2026-12-09
- 结论：任务库已切回 `governance.db`（ADR-004 权威），回滚演练通过，终态稳定。

## 1. 硬门禁

| 门禁 | 结论 | 依据 |
| --- | --- | --- |
| D1 切库成功 | PASS | B-only 卡 `…sub-1` 经 daemon 可见；B 步骤状态为 `done/done/done/in_progress/pending`；A 停留在切库前 |
| D2 治理观测面恢复 | PASS | `graph-model workspace list`（42 条）与 `repo list` 成功，不再返回 `E_GOVERNANCE_DB_UNAVAILABLE` |
| D3 可回滚 | PASS | 回滚到 `callwarden.db` 7.0s 恢复服务、A 侧视图正确；再前向切回 `governance.db` 3.2s，B 侧状态与 verdict 保留 |
| D4 数据完整 | PASS | `governance.db` tasks=2031、FK=433（基线一致）；`callwarden.db` tasks=1975 冻结；第三次同步 0/0 |
| D5 留痕 | PASS | 三次切换的 PID、配置 sha256、备份目录、同步计数、就绪尝试与耗时均记录 |

## 2. 终态

| 项 | 值 |
| --- | --- |
| `daemon.json.task_db_path` | `C:\Users\wanpi\.callwarden\governance.db` |
| daemon PID | 49760 |
| 配置 sha256 | `54d4f534da97376ea7c3f248e6e3328d5e7b13b107b3edad38fb296b8aae2038`（与首次切库一致） |
| `governance.db` | tasks 2031 / FK 433 |
| `callwarden.db` | tasks 1975（只读历史库） |

## 3. 关键设计点（复核）

- 重启必须清理 `CW_DAEMON_TASK_DB`，否则 `setdefault` 会让环境变量压过 `daemon.json`（已在脚本内处理）；
- 切库前幂等增量同步是必要步骤：`governance.db` 只承接切库前状态，M1 收尾与 M2 卡必须显式同步；
- 回滚只改一个配置键 + 重启，不迁移数据，因此可重复执行且不丢 B 侧数据；
- 判别探针使用「B-only 卡」与「M2 步骤状态」双证据，不依赖计数巧合。

## 4. 红线核对

- 未删除任何库/数据行；`callwarden.db` 仅回滚窗口内被 daemon 读取（无写入，第三次同步 0/0 佐证）；
- 未改 `graph_db_path`（仍为默认解析）、`toolchain_db_path`、`audit_db_path`、`data_root`、`registry_db_path`；
- 未执行 `cw refresh --all`；未触碰 EPIC `T-1796108999469-6b442af4` 与 CG-D1 其它卡；
- 3 个无关 untracked 未吸收。

## 5. 相邻缺口（owner_route=planner）

| 编号 | 缺口 | 说明 |
| --- | --- | --- |
| G-D1P-GOV-1-M2-TC | `toolchain_db_path` 仍指向 `callwarden.db` | D3 退休前必须评估 toolchain 数据的迁移目标（治理库或独立库），否则退休后 toolchain RPC 失效 |
| G-D1P-GOV-1-M1-FK | `governance.db` 历史 FK 违例 433 | 迁移前既有，需独立治理卡清理 |
| G-D3-GRAY | `cw status` K 层文件计数需 `CW_CODEGRAPH_SOURCE=graph` | 属 CG-D2/D3 灰度放量，本卡未开启 |
| G-D1P-GOV-1-M2-API | 无独立 RPC 报告当前任务库路径 | 本次以 daemon.json + 判别探针取证；如需看板化可加 `daemon.info.task_db` |

## 6. 后续建议

1. `callwarden.db` 自此进入只读写保护，CG-D3 观察期可正式起算（需停写拦截观察 + 零回退事件）；
2. 在 M2-TC 卡完成前不要执行 D3 的「移入 backups」动作；
3. 观察期看板可直接使用 `graph_model.*` RPC 与 `cw task show` 判别当前任务库。
