# ADR-006: 存储引擎评估方法与决策门槛

> 任务：T-1796109168740-d49b904c Step #10（tasks.md 1.11）
> 状态：方法已决策（D-S3）；引擎选择已实测并决策——**保留 SQLite**（见附录 A，2026-12-06）
> 日期：2026-12-01（方法）／2026-12-06（实测与决策）
> 来源：`.kiro/specs/architecture-adr-convergence/design.md` §2 ADR-006（需求 ADR-004）

## 背景

是否用 DuckDB、嵌入式图数据库等替代 SQLite，目前没有数据支撑。现有 daemon 已有内存 CSR 图（`GraphStore`，`arc-swap` 原子发布快照），图遍历的热路径可能根本不经过 SQL。

## 决策

1. 治理库固定使用 SQLite，不在评估范围内。理由：体量小、事务语义清楚、已有大量 fail-closed 门禁依赖其事务。
2. 图谱库的引擎选择以 §7 的基准结果为准。默认保留 SQLite；候选引擎只有在同时满足 §7.4 的全部门槛时才替换。
3. 评估在 ADR-005 的新模型落地、并完成 §3 的诊断之后进行，避免用膨胀的数据和缺索引的 schema 去和别的引擎比较。

## 被否决方案

「凭经验直接换 DuckDB / 图数据库」。否决理由：当前已知慢点（全量指纹、数据膨胀、绝对路径重复）都与引擎无关；先换引擎会把模型缺陷带进新引擎。

## 后果

需要建立一个可重复的基准语料与基准工具（§7.2），这也是后续性能回归门禁的基础。

## 实施映射

- 阶段 5（tasks.md 23–24）：存储引擎评估与检查点验收。
- 基准工具已在阶段 0 落地（tasks.md 1.8）：`rust_ext/benches/harness/` 提供 W1–W9 负载接口、3 热身 + 20 计时、冷/热两组与 JSON 报告（schema_version=1）；阶段 5 的对比结果作为本 ADR 的附录证据。

---

## 附录 A：阶段 5 基准结果与决策（2026-12-06）

> 任务：`T-1796111007683-fe225e48`（tasks.md 23.1–23.6，Req 14.1–14.7、15.7）
> 证据：`.design/architecture-adr-convergence/evidence/`
> `t23-1-preconditions.md`、`t23-2-corpus.md`、`t23-3-baseline-sqlite.md`、`t23-4-candidates.md`、`t23-5-decision-gate.md`；
> 数据：`stage5-baseline-sqlite-p4096.json`、`stage5-baseline-sqlite-p16384.json`、
> `stage5-candidate-sqlite-csr.json`、`stage5-decision-gate.json`

### A.1 评估条件

- **前置检查**（Req 14.7）：阶段 3 检查点已 closed（5/6 PASS + #6 移交 CG-D3）；需求 13 诊断文档
  `docs/design/perf-diagnosis-baseline.md` 已归档。两项由 `preconditions::verify` fail-closed 校验。
- **语料**（Req 14.2、11.7）：固定 commit —— callwarden `43deccd0…`、hermes-agent `31a161a6…`、
  orca `02a1251c…`、GitNexus `30296929…`；TokenSlim 本机未克隆，显式登记 `not_cloned` 不参与；
  另有 2 个 C repo 的合成固件 project（`fw-app` 跨仓库 include `fw-core` 头文件）。
  所有数据只写入基准数据根（`data_root.json` 声明 `data_class=test`），生产根与遗留
  `C:\var\lib\callwarden` 被拒绝（`E_BENCH_ROOT_PRODUCTION`）。
- **基线**（Req 14.4）：调优 SQLite —— §5.6 schema（`snapshot_entries` 为 `WITHOUT ROWID`）、
  5 个必要索引、`mmap_size=256MiB`、`cache_size=64MiB`、`temp_store=MEMORY`、WAL + `synchronous=NORMAL`，
  `page_size` 4 KB 与 16 KB 两档（变更页大小需先退出 WAL 再 `VACUUM`）。
- **候选**（Req 14.5）：`SQLite + 内存 CSR`（图遍历 W2–W4 走 CSR，其余沿用调优 SQLite）；
  DuckDB / Kùzu 未引入依赖（原生库分发与许可证复核属单独评审），登记为不可运行 + 运维事实未核实。
- **治理库**（Req 14.1）：固定 SQLite（`sqlite-governance-fixed`），不在评估集合，决策器有运行时守卫。
- **测量**：3 热身 + 20 计时，冷缓存（重启后首次）与热缓存两组；语料 2×250×10 = 5,000 符号。
  本机 Windows / 开发构建。

### A.2 热缓存 p95（纳秒 → 表中为毫秒）

| 负载 | 阶段 0 未调优基线 | 调优 4 KB | 调优 16 KB | SQLite+CSR |
| --- | --- | --- | --- | --- |
| W1 符号点查 | 0.946 | 0.016 | 0.019 | 0.016 |
| W2 一跳 | 1.894 | 0.834 | 0.742 | **0.0005** |
| W3 深度 k=8 链 | 10.026 | 0.102 | 0.101 | **0.028** |
| W4 影响半径 | 30.318 | 6.764 | 6.944 | **0.109** |
| W5 文本搜索 | 2.811 | 1.375 | 1.510 | 1.627 |
| W6 批量导入（含索引） | 312.854 | 549.502 | 257.119 | 224.988 |
| W7 增量刷新 | 7.633 | 0.407 | 0.549 | 0.379 |
| W8 统计聚合 | 3.016 | 3.821 | 4.026 | 3.810 |

库尺寸：4 KB 页 2,084,864 B；16 KB 页 2,949,120 B。16 KB 相对 4 KB 无稳定优势（W1/W5/W7 略慢），
**页大小不是本工作负载的瓶颈**。调优基线 W6 慢于阶段 0 未调优基线（`VACUUM` + 5 索引维护 + checkpoint），
按真实数字记录；决策门槛按调优基线比较，不按阶段 0 比较。

### A.3 决策门槛判定（design §7.4）

| # | 条件 | 结果 |
| --- | --- | --- |
| 0 | 报告可比（schema/语料一致、引擎不同） | 满足 |
| 1 | 前三频繁负载 ≥2 项 p95 ≤ 基线 1/5 | **失败**：命中 1 项（W2 1668.60x；W1 1.02x；W5 0.85x） |
| 2 | 其余负载 p95 退化 ≤ 20% | 满足（W3/W4/W6/W7/W8 均无退化） |
| 3 | W9 读写并发下读负载退化 ≤ 基线 | **失败**：W9 并发负载未实现，按 fail-closed 视为未满足 |
| 4 | 运维条件（嵌入式/三平台/许可证/绑定/在线备份） | 满足（SQLite+CSR 为进程内组合） |
| 5 | 导入路径 W6 可用 | 满足（W6 `work_units > 0`） |
| 6 | 治理库不参与评估 | 满足 |

**决策：保留 SQLite（`GateDecision::KeepSqlite`）。**

理由：

1. 内存 CSR 的收益集中在图遍历（W2 1668x、W3 3.6x、W4 62x），但 W1 点查与 W5 文本搜索仍由 SQLite
   承担，前三频繁负载只有 1 项达到 5 倍，不满足门槛 1；
2. W9（W6 进行中并发执行 W1–W3）没有并发负载，无法证明「读退化不超过基线」，门槛 3 fail-closed；
3. DuckDB / Kùzu 在本轮没有可复核的运维证据（尤其 Kùzu 的 Windows 支持与维护状态），门槛 4 fail-closed。

### A.4 结论与后续

- 图谱库继续使用 SQLite；`SQLite + 内存 CSR` 的图遍历收益可作为**查询路径优化**（而非换引擎）保留，
  但这超出了本 ADR 的决策范围，需单独立项评估；
- 若未来补齐 W9 并发负载、并以生产 RPC 日志（一周窗口）确定前三频繁负载，可复跑本评估：
  评估入口 `cargo test --test adr_harness -- --ignored stage5_archive_reports` 与
  `stage5_decision_gate`（分别需 `CW_ADR_STAGE5_OUT` / `CW_ADR_STAGE5_EVIDENCE`）；
- 真实 git 语料（4 个 pinned repo）的索引与回归门禁属于后续性能回归扩展项，本轮以固定合成语料
  保证可复现，未伪造真实语料数字。
