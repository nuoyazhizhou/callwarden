# W9 并发负载实现证据（Req 14.5 条件 3）

- 任务：`T-1796595000591-5f7ed81c`「[ADR-S5.1] W9 读写并发负载补齐」
- 步骤：`S-1796595000620-61392824`（step 0 implement）
- 目标文件：`rust_ext/benches/w9_concurrency.rs`（新增）、`rust_ext/benches/harness/mod.rs`（挂载）、
  `rust_ext/benches/baseline_sqlite.rs`（新增 `measure_read_p95` 复用入口）
- Executor：`trae-executor` / `inst-1793414579172-exec` / `sess-1793414579172`
- 日期：2026-12-07
- 性质：并发测量代码；库全部在基准数据根 / `tempfile` 沙箱，**零生产数据写入**

## 1. 实现内容

design §7.1：W9 = 「W6 进行中同时执行 W1–W3」，指标为 W1–W3 的 p95 退化比例；§7.4 第 3 条
要求候选在 W9 下的读退化不超过基线。

| 能力 | 实现 |
| --- | --- |
| 静默态 | 先在无写入负载时测 W1–W3 的 p95（复用调优 SQLite 读路径，连接带 mmap/cache/temp_store） |
| 并发态 | `ImportLoad` 线程循环跑**完整 W6 导入路径**（schema + 语料 + 5 索引 + checkpoint，库文件 `stage5/w9-import-N.db` 反复建删）；`wait_ready(1)` 确认至少完成 1 次导入后才开始读测量 |
| 基线版本 | `measure_w9_sqlite`：W1–W3 全部走 SQLite |
| 候选版本 | `measure_w9_sqlite_csr`：W1 走 SQLite，W2/W3 走内存 CSR（候选真实组成） |
| 比例口径 | `combine()`：`ratio = max(1, 并发 p95 / 静默 p95)` —— 并发时测得更快只是噪声/缓存效应，不构成「负退化」；退化幅度按非负量处理 |
| 合并校验 | 任一侧缺某个负载 → 报错（不允许用缺测数据参与决策） |
| 归档 | `archive_w9()` 写 `stage5-w9-observation.json`（`--ignored stage5_w9_archive`，需 `CW_ADR_STAGE5_EVIDENCE`） |

`baseline_sqlite::measure_read_p95` 是本次新增的唯一公共入口：把 `TunedReadWorkload` 的构造
收拢在一个函数里，供 W9 复用；W6 等写负载调用会明确报「不是只读负载」。

## 2. 验证

```text
cargo test --test adr_harness w9
running 7 tests（含 1 ignored 归档）
w9_concurrency::tests::sqlite_w9_measures_all_read_workloads_under_import_load ... ok
w9_concurrency::tests::csr_w9_reads_are_not_degraded_by_imports ... ok
w9_concurrency::tests::combine_computes_ratios_and_rejects_missing_workloads ... ok
w9_concurrency::tests::write_workload_is_rejected_as_read ... ok
test result: ok. 6 passed; 0 failed; 1 ignored
```

关键断言：

- 基线 W9：3 个读负载都有静默/并发两组测量，导入线程至少完成 1 次导入；
- 候选 W9：CSR 读（W2/W3）在写入负载下无数量级退化（<10x 硬上限，实测 ≈1.0）；
- `combine`：两侧比例独立计算；并发更快钳到 1.0；缺负载报错；
- W6 作为「读负载」被拒绝。

## 3. 已知限制

- W9 只覆盖 W1–W3（design §7.1 的读集合），写负载并发语义不在范围；
- 每轮计时 20 次（design §7.2），20 样本 p95 存在噪声，故比例下限钳 1.0、并给门槛留 10% 容差
  （见 step 1 证据）；
- 导入负载与读测量共用一台开发机，绝对比例不宣称跨机器可比。
