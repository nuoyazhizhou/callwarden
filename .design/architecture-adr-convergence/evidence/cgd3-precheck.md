# CG-D3 precheck：停写旧库观察期与 #6 移库

- 任务：`T-1796654835333-bc0f8c10`「[ADR-S3] CG-D3：停写旧库观察期与 #6 移库（阶段 3 后置收口）」
- 步骤：`S-1796654835344-bcaf306c`（precheck，序号 0）
- Executor：`executor-adr-s3` / `executor-adr-s3-inst1` / `executor-adr-s3-20261203`
- 日期：2026-12-07
- 性质：只读核验（治理库 SQL 只读 + 数据根文件清点 + 历史证据复核），**零库文件移动/删除、零生产写入**
- 结论：**PRECHECK FAILED（fail-closed）**——前置卡未全部 closed、观察期未开始、
  冷加载链仍以旧库为权威源；本步不进入 rollback drill / observation / move

## 1. 前置核验（卡内「第一步为前置核验」）

| 前置 | 要求 | 实测 | 判定 |
| --- | --- | --- | --- |
| CG-C1 正文三级回源 | closed | `T-1796655776892-f5505fa0` = closed（5/5 steps，adjudicator applied/closed） | PASS |
| CG-C2 FTS5 检索 | closed | `T-1796655777228-095ac9f4` = closed（4/4 steps，adjudicator applied/closed） | PASS |
| CG-D1 全量双读对拍 | closed 且全绿 | `T-1796655786003-145dc7b4` = **in_progress**（precheck fail-closed，见 `cgd1-precheck.md`） | **FAIL** |
| CG-D2 灰度开关 | closed | `T-1796655786359-29a34824` = **open**（0/4 steps，尚未实现） | **FAIL** |
| 观察期 ≥7 天零回退 | 已完成 | **尚未开始**（无停写部署、无观察指标、无起算日） | **FAIL** |

## 2. 历史实测事实（阶段 3 检查点任务 18 已演练过一次移库并回滚）

来源：`stage3-checkpoint-task18.md` §19.2 / §19.3 / §19.4（2026-12-06，用户已授权移库的演练）：

| 环节 | 实测结果 |
| --- | --- |
| 回滚演练（graph.db 改名） | PASS：`query.status=ok`、`file_count=2563`（K 层丢失后 fail-soft 回落旧表）、`cw search` 2 结果 |
| 移库（旧库 3 文件 → `backups/callwarden.pre-cutover-20261206_085954{,-wal,-shm}`） | **服务不可用**：`query.status` 报 `snapshot_not_ready`（等待 15s 无效） |
| 移库后恢复尝试 | `build_and_publish 失败: no such table: file_instances`；`cw task show` 失败 `no such table: workspaces` |
| 回滚 | PASS：停 daemon → 删自动创建空库（<1MB 守卫）→ 旧库 3 文件移回 → 重启，`query.status=ok`、`cw search` rc=0、`cw task show` rc=0 |
| 结论（§19.4） | 「A 组闭环 ≠ 可移库」；daemon 快照**冷加载**仍以旧库为权威源；观察期**尚未开始** |

根因（§19.3）：`snapshot_state.rs` L268-404 `get_store_or_load` 冷加载链要求
`resolve_codegraph_db_path`（当前默认 = 旧库 `callwarden.db`）可打开且含 `file_instances`；
旧库移走后该链必失败，且 SQLite 会自动创建空库（实测 77KB）。

## 3. 当前数据根清点（只读，2026-12-07）

| 文件 | 字节 | 说明 |
| --- | --- | --- |
| `callwarden.db` | 1,712,381,952 | legacy 代码图谱权威（当前 `cw status files=1479` 为 A3 K 层覆盖，legacy 实为 2,300 文件） |
| `callwarden.db-wal` | 18,947,912 | 旧库 WAL |
| `callwarden.db-shm` | 32,768 | 旧库 SHM |
| `graph.db` | 17,408,000 | K 层图库（1 snapshot / 1,479 路径 / 25,166 符号；无 FTS5） |
| `cas.db` | 126,443,520 | 增量 CAS 缓存（C1 第③级回源） |

红线核对：本次**未移动、未改名、未删除任何库文件**。

## 4. 判定

按卡内规则「未满足则 fail-closed 并登记缺口，不得跳过」：

- **PRECHECK FAILED**；不执行 `test`（回滚演练）、`implement`（观察期）、`verify`（移库）与 `audit`。
- 观察期最早起算条件：D1 全绿 + D2 灰度按决策 5 顺序放量 + 停写旧库部署完成；
  起算后连续 ≥7 天零回退事件，方可评估移库；移库后旧库在 `backups/` 保留 30 天。
- 本卡保持 open。

## 5. 缺口登记（owner_route=planner）

| 编号 | 缺口 | 影响 | 建议修复 |
| --- | --- | --- | --- |
| G-D3-1 | **冷加载链仍以旧库为权威源**（`snapshot_state.rs` L268-404 `get_store_or_load` 要求旧库 `file_instances` 可读） | 旧库一旦移走，daemon 冷启动 / `cw search` / `cw task show` 不可用（§19.3 已实测） | 独立卡：冷加载改为 K 层/overlay 起点的 fail-closed 链，禁止 SQLite 自动建空库 |
| G-D3-2 | D1 未全绿、D2 未交付 | 缺少「全量对拍 + 灰度回退」前置 | 先闭环 D1/D2 |
| G-D3-3 | 「停写旧库」无机制与观测 | 无法证明观察期内旧库零写入 | 独立卡：旧库写路径拦截（file.refresh/build/remove 等）+ 写入事件计数 |
| G-D3-4 | 「回退事件」无指标定义与采集 | 观察期「零回退」不可判定 | 独立卡：回退事件埋点（灰度级、命令、workspace、原因）与日聚合 |
| G-D3-5 | 观察期 ≥7 天为真实时间窗口 | 本会话无法压缩或伪造 | 起算日确定后自然日满足再进入 verify |

## 6. 本步未执行的动作

- 未做 `graph.db` 改名/删除演练（D1 未全绿，禁止在 D1 未全绿前执行 #6 前置动作）。
- 未移动 `callwarden.db` 三文件、未修改 daemon 配置、未启停 daemon。
- 未产出 `cgd3-rollback-drill.md` / `cgd3-observation.md` / `cgd3-move.md` / `cgd3-checkpoint.md`。

## 7. 用户决策（2026-12-08）

用户选择：**先建前置卡再排期 D3**（不跳过、不单做回滚演练）。据此本卡保持 open，等待：

1. 新建「冷加载解耦」卡（G-D3-1）：`snapshot_state.rs` L268-404 冷加载以 K 层/overlay 为起点，
   禁止旧库缺失时 SQLite 自动建空库；
2. 新建「旧库停写拦截」卡（G-D3-3）：file.refresh/build/remove 等写路径拦截 + 写入事件计数；
3. 新建「回退事件埋点」卡（G-D3-4）：灰度级/命令/workspace/原因 + 日聚合；
4. D1 全绿 + D2 灰度按 §9 决策 5 顺序放量（每级 ≥3 天零回退）后，起算 ≥7 天观察期；
5. 观察期满零回退事件 → 回滚演练 → 移库（旧库 3 文件进 `backups/`，保留 30 天，不删除）→ audit。

另：`daemon.json.task_db_path=governance.db` 与真实任务库 `callwarden.db` 不一致（G-D2-ENV-1），
用户决定**交后续部署卡统一修正**，本卡不动配置。
