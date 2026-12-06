# 23.6 ADR-006 附录（评估结果与决策）证据（Req 14.6、15.7）

- 任务：`T-1796111007683-fe225e48`「[ADR-S5] 阶段 5：存储引擎评估」
- 步骤：`S-1796111007699-ff1ffcd8`（23.6 docs）
- 目标文件：`docs/design/adr-006-storage-engine-evaluation.md`（追加附录 A，更新状态行）
- Executor：`trae-executor` / `inst-1793414579172-exec` / `sess-1793414579172`
- 日期：2026-12-06
- 性质：文档更新，数字全部取自 23.3/23.5 已归档 JSON

## 1. 更新内容

| 位置 | 内容 |
| --- | --- |
| 头部状态 | 「引擎选择待实测」→「已实测并决策——**保留 SQLite**（见附录 A，2026-12-06）」 |
| 附录 A.1 | 评估条件：前置检查（阶段 3 closed + Req13 诊断）、固定 commit 语料（含 TokenSlim `not_cloned` 披露）、基准数据根隔离、调优基线参数、候选与依赖策略、治理库固定、测量口径（3+20，冷/热两组，5,000 符号） |
| 附录 A.2 | 热缓存 p95 对比表：阶段 0 未调优 / 调优 4 KB / 调优 16 KB / SQLite+CSR，含库尺寸与「16 KB 无稳定优势」「调优 W6 慢于阶段 0」的口径说明 |
| 附录 A.3 | 门槛判定表（条件 0–6）与决策 `KeepSqlite`，失败项为条件 1（前三频繁负载仅 W2 达 5x）与条件 3（W9 未实现，fail-closed） |
| 附录 A.4 | 结论与后续：继续 SQLite；CSR 收益作为查询路径优化另行立项；补齐 W9 与 RPC 频率后可复跑；真实 git 语料索引属后续回归扩展 |

## 2. 与证据数据的一致性

- W2 加速比 `1668.60x`、W3 `3.63x`、W4 `62.00x`、W5 退化 `+18.3%` 均直接取自
  `stage5-decision-gate.json` 的 `workloads[].speedup/regression`；
- p95 表中每一格取自 `stage5-baseline-sqlite-p4096.json` / `p16384.json` /
  `stage5-candidate-sqlite-csr.json` 的 `workloads[].hot.p95_ns`（纳秒换算为毫秒）；
- 决策字符串 `keep_sqlite` 与 `stage5-decision-gate.json` 的 `decision` 字段一致；
- 库尺寸 2,084,864 B / 2,949,120 B 取自 `t23-3` 证据的归档输出（`CW_ADR_STAGE5_SUITE` 行）。

## 3. 验证

- 文档中的命令名与实际测试目标一致：`cargo test --test adr_harness -- --ignored stage5_archive_reports`
  （需 `CW_ADR_STAGE5_OUT`）与 `stage5_decision_gate`（需 `CW_ADR_STAGE5_EVIDENCE`）；
- 未改动 design 规格文件（`.kiro/specs`）与需求基线；
- ADR-001 / ADR-002 未触碰。

## 4. 已知限制

- 附录数字是本机（Windows、开发构建、合成语料）单次归档结果，不宣称跨机器可比的绝对性能；
- W9 与真实 git 语料未测量，已在附录 A.4 与 `t23-5` 中显式登记为后续项；
- 状态行更新只改「待实测 → 已决策」，不改变原决策条目（治理库固定 SQLite、默认保留 SQLite）。
