# 性能诊断基线与待测项分类（ADR 阶段 0 · tasks.md 1.9）

- 依据：`.kiro/specs/architecture-adr-convergence/design.md` §1（现状事实 F/M）、§3（诊断方法）、§3.4（定性判据）、§3.5（初步定性）、§12（风险与待确认）
- Requirements：12.11、13.7、13.8
- 阶段：0（只读采集，无写入，无需回滚）
- 生成基线：HEAD `3788febbd2beed5055847ef7e98066527ea8d880`（建单基线）+ 阶段 0 分支 `run/adr-s0-task1`

本文档只做两件事：把**已知问题**按 §3.4 的三类判据定性，并把**尚未取得计时证据**的项按可复现的测量规程排队。凡结论依赖尚未采集的数据，一律标「待证」，不预先给结论。

---

## 1. 可用工具（阶段 0 已落地，均为只读）

| 能力 | 代码位置 | 用途 |
| --- | --- | --- |
| 四段耗时 `TimingReport` | `rust_ext/src/daemon/diagnostics/timing.rs`（tasks.md 1.2） | S1 CLI 启动 / S2 传输 / S3 daemon 分发 / S4 SQL 与业务，`X-CW-Timing: 1` 或 `CW_TIMING=1` |
| CLI `--timing` | `cli/timing_option.py` + `cli/main.py`（tasks.md 1.3） | 客户端合并 S1–S4 输出一行 JSON |
| 只读库统计 | `rust_ext/src/daemon/diagnostics/db_stats.rs`（tasks.md 1.4） | `mode=ro` + `query_only=1`，逐表 `count(*)`、页统计、副本上的 `dbstat`，单语句 30 s 预算 |
| workspace 分布表 | `rust_ext/src/daemon/diagnostics/workspace_distribution.rs`（tasks.md 1.5） | §3.3 分布表 + 路径别名率 / 内容重复率 / 越界收录率 |
| 治理表摘要 | `rust_ext/src/daemon/migration/digest.rs`（tasks.md 1.6） | `governance_table_digest`，与行序 / rowid / `VACUUM` / 页布局无关（CP-14） |
| 阶段 0 备份 | `rust_ext/src/daemon/migration/baseline_backup.rs`（tasks.md 1.7） | `VACUUM INTO` 一致性快照 + 源/备份 SHA-256 + `integrity_check` 门禁 + 摘要/分布清单 |
| 基准框架 | `rust_ext/benches/harness/`（tasks.md 1.8） | W1–W9 负载接口、3 热身 + 20 计时、冷/热两组、JSON 报告 |

这些工具的共同约束：**只读**（`mode=ro` / `PRAGMA query_only=1`）、**不打断生产写入**（`VACUUM INTO` 与只读连接都不持写锁）、**证据可归档**（分布表、摘要、基准报告都是 JSON）。

---

## 2. 已知问题的定性（§3.4 判据）

判据回顾：**架构** = 开销随与请求无关的数据规模增长，或组件边界/拓扑导致竞争；**设计** = 组件内算法、数据模型或身份键选错（改契约/schema，不改拓扑）；**实现** = 设计正确但代码偏离（缺陷、漏索引、N+1、平台路径处理错误）。

| 问题 | 证据 | 根因（文件:符号） | 类别 | 修复阶段 | 状态 |
| --- | --- | --- | --- | --- | --- |
| daemon 启动对主库 + WAL 做全量 SHA-256（O-06 卡实测启动 187 s） | F-01、F-02 | `rust_ext/src/daemon/dispatch.rs:3203 task_db_fingerprint_from_env`（对整个库 + WAL 流式哈希）；被 `dispatch.rs:3179 authority_and_fingerprint_from_env` → `dispatch.rs:218 DaemonState::default` 调用 | **设计**（用内容哈希表达「库的身份」）+ **架构**（治理身份被迫覆盖图谱数据） | 阶段 1（§6.6 新指纹；`CW_DAEMON_AUTHORITY_ID` pin 过渡） | 定性完成 |
| 符号与调用边膨胀（`symbols` 43.6 万、`calls` 259 万；`testcode/` 占约 85% 符号） | M-02、M-04、M-05、M-06 | 收录边界：被忽略的 `testcode/` 又以独立 workspace 身份完整入库（`rust_ext/src/daemon/workspace.rs` 注册路径 + `db/db_build.py` 忽略基线）；`file_instances.rel_path` 允许绝对路径（`db/schema.py:34` 无约束、写入侧未校验 P1–P3） | **设计**（workspace 收录边界缺失；rel_path 契约缺校验）+ **实现**（忽略基线漏 `.venv_*` 变体，F-12，当前未造成数据） | 阶段 1（路径校验、忽略基线收敛）；阶段 3（重新索引剔除越界数据） | 定性完成 |
| 249 个 workspace、`C:\var\lib\callwarden` 被当生产数据根（1,688 文件 / 145.5 MB） | M-07、M-08 | `rust_ext/src/daemon/config.rs` 的 `DEFAULT_DATA_ROOT` 在 Windows 解析为 `/var/lib/callwarden`；登记流程不做 realpath、不拒绝相对 root（id 908 root 为 `.`）、不检测嵌套、测试与生产共用数据根 | **实现**（平台默认路径解析错误）+ **设计**（登记契约缺 realpath/嵌套/测试隔离） | 阶段 1（§5.5 `data_root.json` + 测试客户端拒绝） | 定性完成 |
| 治理表悬空引用（`task_workspace_bindings` 等 12+ workspace id 已不存在） | M-09 | `db/schema.py:1792 task_workspace_bindings` 等外键未强制/删除路径绕过；测试在生产库建任务 | **设计**（workspace 可被删除而治理行仍引用；缺生命周期约束） | 阶段 2（§8.3 合并去重 + tombstone；U-03 已确认保留并标记 `test_residue`） | 定性完成 |
| 图谱与治理同库（1.6 GB 单文件） | F-03、F-08 | 单库承载 K/H/O 与 G 层；写锁竞争、启动指纹、备份粒度三项耦合 | **架构** | 阶段 2（拆 `governance.db`）与阶段 3（`graph.db`），ADR-004 | 定性完成 |
| `cw grep` 超过 90 s 超时，watchdog 判死 | 背景 | `cli` 侧 `cw grep` 组合 rg 二进制 + `find_symbols_at_lines`；daemon 侧 SQL 未定位 | **待证**（S4 占比决定归类） | 阶段 1 定性；修复视定性结果 | 待测 |
| `cw stats` 被 watchdog 判死，且数字与表行数不一致 | 背景、M-11 | `cw stats` handler 的 SQL 与数据源未核对 | **待证**（口径差异先核，再判实现/设计） | 阶段 0 收口定性；修复按定性 | 待测 |
| 只读聚合 168.6 s（`symbols JOIN file_instances GROUP BY workspace_id`，`symbols` 上已有 `idx_symbols_file`） | M-10 | 同上 SQL；未见复合索引，冷缓存随机 I/O 与计划选择均可能 | **待证**（缺索引=实现；数据模型=设计；冷 I/O 则不改结构） | 阶段 0 定性；索引/查询改写按结果进阶段 2 或 3 | 待测 |

> 「待证」不等于「无问题」：三项都已确认存在，只是现有证据只到「约 90 s / 168.6 s」的量级，未拆分到 S1–S4 与 SQL 计划，按 §3.4 不能先给类别。

### 2.1 三项待测项的测量规程（可复现）

统一前置：在**阶段 0 备份副本**上跑（`migration::baseline_backup` 产出），绝不在生产库上做重查询。

1. **`cw grep` 超时**
   - `cw --timing grep <pattern>` 记录 S1–S4，判定超时发生在客户端组合（S1）、传输（S2）还是 daemon SQL（S4）。
   - 在副本上对 `find_symbols_at_lines` 涉及的 SQL 跑 `EXPLAIN QUERY PLAN`（`db_stats` 的副本约束见 §3.2）。
2. **`cw stats` watchdog 失败 + 口径（M-11）**
   - 先核对口径：读 `cw stats` handler 源码里每个数字的 SQL，在副本上逐条执行并与 `db_stats::table_row_counts` 对照；同时确认 `cw stats` 读的是哪个库文件。
   - 再计时：`cw --timing stats`，区分「口径不同」与「同一 SQL 太慢」。
3. **168.6 s 只读聚合（M-10）**
   - 副本上 `EXPLAIN QUERY PLAN SELECT fi.workspace_id, COUNT(*) FROM symbols s JOIN file_instances fi ON fi.id = s.file_instance_id GROUP BY fi.workspace_id`；
   - 冷缓存与热缓存各跑 3 次，同一进程内取 p50；若热缓存显著下降则归 **实现**（冷 I/O 放大）以外的缓存因素，若仍慢且计划为全表扫描则查索引（**实现**），若计划合理但数据规模使然则需评估数据模型（**设计**）。

---

## 3. `authority_id` 与指纹的消费方清单（Req 12.11 / R-03）

迁移会把「内容哈希即库身份」换成元数据指纹（§6.6）。前提是确认**没有消费方依赖「内容变则指纹变」**。现状存在三个同名但不同语义的 authority，必须分开核对。

### 3.1 概念区分

| 概念 | 取值 | 是否含库内容哈希 |
| --- | --- | --- |
| `get_http_authority_id()` / `http_authority_id()` | Windows 用户 SID；Unix `uid-{uid}` | **否** |
| `get_daemon_authority()` | 部署选择器：`windows-host` / `wsl-local` / `linux-system` | **否** |
| dispatch `authority_id` | `<host>/<platform>/<user>/<task_db_fingerprint>`（或 `CW_DAEMON_AUTHORITY_ID` pin） | **是**（`task_db_fingerprint`） |

### 3.2 含内容哈希的 dispatch authority：消费方

| 消费方 | 位置 | 用法 | 是否依赖「内容变→指纹变」 |
| --- | --- | --- | --- |
| `DaemonState` 字段 | `rust_ext/src/daemon/dispatch.rs:202`、`:218` | 启动时一次性派生 | 否（只是取值） |
| ping/hello 响应 | `dispatch.rs:488-489`（`authority_id`、`task_db_fingerprint`） | 回给客户端做诊断/比对 | 否（回传值） |
| 测试 daemon 空指纹 | `daemon/workspace.rs:2092-2116`、`http_server.rs:6262`、`:7156`、`dispatch.rs:4143` | 非任务库场景置空串表示「不可写 authority」 | 否（空串语义，与内容无关） |
| 单元测试 | `dispatch.rs:5639-5724`、`workspace.rs:4819-4859` | 断言 64 位 hex、pin 短路、派生一致 | 否（仅断言形态） |

**结论**：`task_db_fingerprint` 目前只在 daemon 内部派生并随 ping/hello 回传，**没有** Python 侧的「内容变则拒绝客户端」逻辑；仓库内不存在 `task_db_fingerprint` / `db_fingerprint` 的 Python 消费点（全仓 grep 无匹配）。因此 §6.6 换成元数据指纹不会破坏「内容变→指纹变」的隐式契约——该契约本来就不存在。

### 3.3 纯用户身份 authority：消费方（不受 §6.6 影响）

| 消费方 | 位置 |
| --- | --- |
| manifest 路径与校验 | `config.py:1781 get_http_authority_id`、`:1802 get_http_manifest_path`；`rust_ext/src/daemon/http_server.rs:2357/2371/2384` |
| autostart 守卫与诊断 | `server/daemon_autostart.py:876 _authority_id`、`:882 authority_daemon_diagnostic`、`:1342 compare_with_manifest`、`:1394-1398` mismatch 拒绝 |
| host 级进程注册表分区 | `server/host_process_registry.py:247/266/307/323/359/371` |
| 客户端 manifest 校验 | `server/daemon_client.py:1458/1468/1475/1516/2333` |
| Web 网关注册 | `server/web_gateway.py:438-442` |
| 单实例锁 | `rust_ext/src/daemon/single_instance.rs:301` |
| daemon 启动写 manifest | `rust_ext/src/bin/cw_daemon.rs:1402/1436/1918/3639/3671/4112` |
| CLI 诊断输出 | `cli/daemon_commands.py:458-459` |

这些都只比较「当前本地用户/会话作用域」，与库内容无关；§6.6 改指纹不影响它们。

### 3.4 需要随迁移一起改的消费点

- `dispatch.rs:3179 authority_and_fingerprint_from_env` 与 `:3141 authority_id_from_env`：新指纹实现落在这里，`CW_DAEMON_AUTHORITY_ID` pin 短路语义必须保持（阶段 1 用 pin 维持客户端连续性，R-03）。
- `authority_meta` 表（§6.6）：`restore_epoch` 递增后 pin 失效，属预期行为；迁移与恢复脚本需在恢复后调用 `on_restore_from_backup`。

---

## 4. 阶段 0 采集产物（证据清单）

| 产物 | 产出方式 | 验收 |
| --- | --- | --- |
| 4 类库的备份 | `migration::baseline_backup::build_baseline_manifest`（`VACUUM INTO`） | 备份可打开且 `PRAGMA integrity_check = ok`；记录源/备份 SHA-256 与大小 |
| 治理表摘要清单 | 同上（在备份副本上算 `GOVERNANCE_TABLES`） | 与备份同源；缺表跳过而非伪造 |
| workspace 分布表 | 同上（`workspace_distribution::collect_from`） | registry + main_db 双侧；三项指标可复核 |
| 冻结门禁 | `scripts/ci/check_migration_freeze.py`（tasks.md 1.1） | no-new 模式在 CI 通过 |
| 基准框架 | `rust_ext/benches/harness/`（tasks.md 1.8） | `cargo test --test adr_harness` 通过；报告 JSON 可归档 |

---

## 5. 阶段 0 收口结论

1. 五类结构性问题（启动指纹、数据膨胀、249 workspace、治理悬空、图谱治理同库）定性完成，与 design §3.5 一致，类别与修复阶段见 §2。
2. 三项「待测」已给出可复现规程（§2.1），阶段 0 结束时仍保留「待证」标记；任何提前给出的类别都视为越权结论。
3. 指纹消费方已逐点核对：**不存在**依赖「内容变则指纹变」的逻辑；§6.6 的新指纹只需保持 `CW_DAEMON_AUTHORITY_ID` pin 语义与「空指纹 = 不可写 authority」语义。
4. 阶段 1 的入口条件（§8.1）：Windows 默认数据根改为 `%USERPROFILE%\.callwarden\daemon`、`data_root.json`、测试客户端写拒绝、登记路径规范化和新指纹。以上均以本文件的 §2、§3 为事实基线。
