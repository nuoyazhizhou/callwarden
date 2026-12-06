# 23.5 引擎决策门槛证据（Req 14.5、14.6）

- 任务：`T-1796111007683-fe225e48`「[ADR-S5] 阶段 5：存储引擎评估」
- 步骤：`S-1796111007699-ff1f97ac`（23.5 implement）
- 目标文件：`rust_ext/benches/decision_gate.rs`（新增）、`rust_ext/benches/harness/mod.rs`（挂载）
- 证据数据：`stage5-decision-gate.json`（本目录）
- Executor：`trae-executor` / `inst-1793414579172-exec` / `sess-1793414579172`
- 日期：2026-12-06
- 性质：纯函数评估 + 读取已归档基准报告；**零数据库写入**

## 1. 实现内容（design §7.4 五条门槛）

| 条件 | 实现 | 缺失时行为 |
| --- | --- | --- |
| 0. 报告可比性 | schema 版本一致、语料（label+commit）一致、引擎不同 | 失败 |
| 1. 前三频繁负载 ≥2 项 p95 ≤ 基线 1/5 | 按 `GateConfig.top_workloads` 逐项算加速比，命中数 ≥2 | 候选缺失/基线未测 → 不计命中 |
| 2. 其余负载 p95 退化 ≤ 20% | 非前三负载逐项算退化比例 | 候选缺失 → 失败（不可证明） |
| 3. W9 读负载退化 ≤ 基线退化幅度 | `W9Observation` 逐负载比较退化比例 | 未测量 → **失败**（fail-closed） |
| 4. 运维条件 | 复用 23.4 的三态 `OperationalFacts` | 未核实 → 失败 |
| 5. 导入路径 W6 可用 | 候选中 W6 存在且 `work_units > 0` | 缺失 → 失败 |
| 6. 治理库不参与评估 | 基线/候选引擎都不得等于 `sqlite-governance-fixed` | 失败 |

- 任一失败 → `GateDecision::KeepSqlite`（Req 14.6），失败原因逐条进 `failed_conditions`；
- 「前三频繁负载」频率来源：仓库内无归档 daemon RPC 日志，默认取 W1/W2/W5（点查 + 一跳 +
  文本搜索，均为读路径），并在报告 `frequency_source` 中显式记录该事实，不冒充日志统计。

## 2. 实测决策结果（基线 = 调优 SQLite 4 KB，候选 = SQLite + 内存 CSR）

```text
CW_ADR_STAGE5_GATE decision=KeepSqlite hits=1
failed=[
  "1. 前三频繁负载至少 2 项 p95 ≤ 基线 1/5：命中 1 项：w1 1.02x < 5x；w2 1668.60x ✓；w5 0.85x < 5x",
  "3. W9 读写并发下读负载退化不超过基线：未测量：第 23 阶段未实现 W9 并发负载；按 fail-closed 视为未满足"
]
```

| 负载 | 加速比 | 退化 | 结论 |
| --- | --- | --- | --- |
| W1 符号点查（前三） | 1.02x | — | 未达 5x |
| W2 一跳（前三） | **1668.60x** | — | 达到 5x |
| W3 深度链 | 3.63x | — | 非前三，无退化 |
| W4 影响半径 | **62.00x** | — | 非前三，无退化 |
| W5 文本搜索（前三） | 0.85x | +18.3% | 未达 5x（退化仍在 20% 内） |
| W6 批量导入 | 2.44x | — | 非前三，无退化（导入路径可用） |
| W7 增量刷新 | 1.07x | — | 非前三 |
| W8 统计聚合 | 1.00x | — | 非前三 |

**决策：保留 SQLite。** 关键失败项：

1. 前三频繁负载只有 W2 达到 5 倍（W1/W5 是持久化点查与文本扫描，内存 CSR 不覆盖），
   不满足「至少两项」；
2. W9 未实现并发负载，按 fail-closed 视为未满足（不把「没测」当「通过」）。

补充观察（写入 ADR-006 附录）：图遍历负载 W2/W3/W4 的 CSR 收益显著（1668x / 3.6x / 62x），
但**它们不是前三频繁负载的全部**；若未来 RPC 日志证明图遍历占前三中的两项，候选才有资格进入
替换评估——这正是本门槛的设计意图，而不是「SQLite 一定更好」。

## 3. 验证

```text
cargo test --test adr_harness decision_gate
running 11 tests（含 1 ignored 归档）
... 10 passed
test result: ok. 10 passed; 0 failed; 1 ignored

cargo test --test adr_harness -- --ignored --nocapture stage5_decision_gate
CW_ADR_STAGE5_GATE decision=KeepSqlite hits=1 ...
test result: ok. 1 passed
```

用例覆盖：全条件满足 → Replace；单命中 / 其余负载退化 20.1% / 非前负载缺失 / W9 未测 /
W9 退化更大 / 运维事实未核实 / 候选无 W6 / 治理库混入 → 全部 KeepSqlite；
JSON 往返比对语义字段（浮点尾数差异不影响判定）。

## 4. 已知限制

- **W9 未实现**：`workloads.rs` 只覆盖 W1–W8（阶段 0 范围即如此），本步骤不伪造并发测量；
  门槛因此对「SQLite+CSR」判失败。W9 并发负载应作为独立任务补齐，补齐后复跑本评估；
- 频率来源为保守默认值（无 RPC 日志），报告已显式披露；
- 评估只使用合成语料（5,000 符号）；真实 git 语料索引属于后续性能回归门禁扩展项，不在本步骤伪造。
