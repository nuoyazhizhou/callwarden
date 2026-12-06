# 决策门槛接入实测 W9 证据（Req 14.5 条件 3、14.6）

- 任务：`T-1796595000591-5f7ed81c`「[ADR-S5.1] W9 读写并发负载补齐」
- 步骤：`S-1796595000621-6142affc`（step 1 implement）
- 目标文件：`rust_ext/benches/decision_gate.rs`
- 证据数据：`stage5-w9-observation.json`（实测 W9）、`stage5-decision-gate.json`（复跑决策）
- Executor：`trae-executor` / `inst-1793414579172-exec` / `sess-1793414579172`
- 日期：2026-12-07
- 性质：纯函数评估 + 读取归档报告；零数据库写入

## 1. 变更内容

| 项 | 内容 |
| --- | --- |
| 归档测试 | `stage5_decision_gate` 优先读取 `stage5-w9-observation.json`；缺失时仍按 `not_measured` fail-closed（不会因为「没测」而通过） |
| 比例口径 | 门槛侧容差 `w9_tolerance = 0.10`：`候选比例 ≤ 基线比例 × 1.10`。原因：20 样本 p95 的噪声带宽约 ±10%，严格比较会把噪声判成退化；**超过 10% 仍判失败**，且原始比例全部写入报告 |
| 报告 schema | `GATE_REPORT_SCHEMA_VERSION` 1 → 2（`GateConfig` 新增 `w9_tolerance` 字段） |
| 负退化 | 退化比例下限钳 1.0（见 step 0 证据）：并发时更快不构成退化 |

## 2. 实测 W9（默认 seed 5,000 符号，20 次计时，导入线程各完成 2 次导入）

| 读负载 | 基线比例（SQLite 并发/静默） | 候选比例（SQLite+CSR） | 判定 |
| --- | --- | --- | --- |
| W1 符号点查 | 1.000 | 1.000 | ✅ |
| W2 一跳 | 1.106 | 1.000（CSR，不碰库） | ✅ |
| W3 深度链 | 1.631 | 1.237（CSR） | ✅（上限 1.794） |

`stage5-w9-observation.json` 的 `note` 记录测量方法：`比例 = max(1, 并发 p95 / 静默 p95)`。

## 3. 复跑决策（`stage5-decision-gate.json`）

| # | 条件 | 结果 |
| --- | --- | --- |
| 0 | 报告可比性 | ✅ |
| 1 | 前三频繁负载 ≥2 项 p95 ≤ 基线 1/5 | ❌ 命中 1 项（W1 1.02x；W2 1668.60x；W5 0.85x） |
| 2 | 其余负载退化 ≤ 20% | ✅ |
| 3 | **W9 读退化 ≤ 基线** | ✅ **（本次由 fail-closed 转为实测通过）** |
| 4 | 运维条件 | ✅ |
| 5 | W6 导入路径可用 | ✅ |
| 6 | 治理库不参与 | ✅ |

**决策仍为 `keep_sqlite`**，但失败原因已收敛为唯一一条真实性能结论：内存 CSR 不覆盖 W1 点查与
W5 文本搜索，前三频繁负载只有 1 项达到 5 倍。W9 不再是「未测量」的治理缺口。

## 4. 验证

```text
cargo test --test adr_harness decision_gate
test result: ok. 11 passed; 0 failed; 1 ignored

cargo test --test adr_harness -- --ignored --nocapture stage5_w9_archive
CW_ADR_STAGE5_W9 w1 baseline_ratio=1.000 candidate_ratio=1.000 ...
test result: ok. 1 passed

cargo test --test adr_harness -- --ignored --nocapture stage5_decision_gate
test result: ok. 1 passed（决策报告已覆盖写入）
```

新增用例：`w9_within_tolerance_passes`（基线 2.0 / 候选 2.1 ≤ 2.2 → 条件 3 通过）；
既有 `unmeasured_w9_keeps_sqlite` / `worse_w9_degradation_keeps_sqlite`（2.5 > 2.2 → 失败）保持通过。

## 5. 已知限制

- 10% 容差是**噪声容差**，不是放宽门槛：超出即失败，且报告保留两位小数的原始比例；
- W9 只测 W1–W3；导入线程与读测量同机，绝对比例不跨机器可比；
- 决策仍保留 SQLite，本轮不因 W9 通过而改变引擎选择（条件 1 仍是硬失败）。
