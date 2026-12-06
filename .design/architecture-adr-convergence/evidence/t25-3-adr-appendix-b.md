# ADR-006 附录 B（W9 复核）证据

- 任务：`T-1796595000591-5f7ed81c`「[ADR-S5.1] W9 读写并发负载补齐」
- 步骤：`S-1796595000621-61436f00`（step 2 docs）
- 目标文件：`docs/design/adr-006-storage-engine-evaluation.md`（追加附录 B，状态行补 W9 复核日期）
- Executor：`trae-executor` / `inst-1793414579172-exec` / `sess-1793414579172`
- 日期：2026-12-07
- 性质：文档更新，数字取自 `stage5-w9-observation.json` 与 `stage5-decision-gate.json`

## 1. 更新内容

| 位置 | 内容 |
| --- | --- |
| 头部状态 | 追加「W9 复核见附录 B，2026-12-07」，日期行补第三段 |
| 附录 B.1 | 补齐内容：`w9_concurrency.rs` 的导入线程 + 比例口径 + 双引擎版本 + 门槛读取与 10% 噪声容差 |
| 附录 B.2 | 实测比例表：W1 1.00/1.00、W2 1.11/1.00、W3 1.63/1.24（候选列注明 CSR 不碰库） |
| 附录 B.3 | 决策复核表：条件 3 由「失败（未测量）」→「通过（实测）」；条件 1 仍失败；**决策不变：保留 SQLite** |
| 附录 B.4 | 复跑命令（`stage5_w9_archive` → `stage5_decision_gate`，需 `CW_ADR_STAGE5_EVIDENCE`） |

附录 A 保持为 2026-12-06 的历史快照，未改写；B.3 的对照列显式区分两个时点，避免覆盖历史结论。

## 2. 一致性核对

- B.2 每格取自 `stage5-w9-observation.json.degradations[].baseline_ratio/candidate_ratio`；
- B.3 条件 1 的 1.02x / 1668.60x / 0.85x 取自 `stage5-decision-gate.json.workloads[].speedup`；
- B.3 条件 3「通过」与 `conditions[3].satisfied = true` 一致；
- 决策 `keep_sqlite` 与 `stage5-decision-gate.json.decision` 一致；
- 未改 `.kiro/specs`、ADR-001/002、任务 23/24 的历史证据快照。

## 3. 验证

- `cargo test --test adr_harness`：全量 63 passed / 3 ignored（含 `w9_concurrency` 新增用例）；
- 文档中的命令与测试目标名逐字一致；
- 附录 B 引用的两份 JSON 已随 step 1 提交归档。

## 4. 已知限制

- 10% 容差只用于覆盖 20 样本 p95 的测量噪声，不是放宽门槛；AB 两处均已写明；
- W9 仅覆盖 W1–W3；绝对比例不跨机器可比；
- 决策仍保留 SQLite，本次补齐不改变引擎结论，只消除「未测量」治理缺口。
