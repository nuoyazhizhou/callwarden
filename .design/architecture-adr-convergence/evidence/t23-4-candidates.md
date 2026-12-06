# 23.4 候选引擎适配器证据（Req 14.5）

- 任务：`T-1796111007683-fe225e48`「[ADR-S5] 阶段 5：存储引擎评估」
- 步骤：`S-1796111007699-ff1f2f60`（23.4 implement）
- 目标文件：`rust_ext/benches/candidates/mod.rs`（新增）、`rust_ext/Cargo.toml`（dev-dependencies 策略注释）、
  `rust_ext/benches/harness/mod.rs`（挂载）、`rust_ext/benches/baseline_sqlite.rs`（把 `Anchor` /
  `anchor_of` 提升为 `pub` 供适配器复用）
- Executor：`trae-executor` / `inst-1793414579172-exec` / `sess-1793414579172`
- 日期：2026-12-06
- 性质：仅评估用代码；测试库全部在 `tempfile` 基准根内，**零生产数据写入**

## 1. 实现内容

### 候选注册表（design §7.3 / §7.4）

| 候选 | 可用性 | 嵌入式 | Rust 绑定 | 三平台 | 许可证 | 在线一致性备份 | W6 导入 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `sqlite-tuned-csr` | **Available** | 满足 | 满足 | win/linux/macos | SQLite public domain + 内置 CSR（兼容） | 满足（SQLite backup API） | 满足（23.3 已实测） |
| `duckdb` | Unavailable（未引入 crate） | 满足 | 未核实 | 已核实仅 linux/macos | MIT（兼容） | 未核实 | 未核实 |
| `kuzu` | Unavailable（未引入 crate） | 满足 | 未核实（维护状态/绑定成熟度） | 已核实仅 linux/macos | MIT（兼容） | 未核实 | 未核实 |

三态事实 `Fact { Verified(bool), Unverified(reason) }`：**只有 `Verified(true)` 算满足**，
未核实一律 fail-closed；`CandidateEngine::disqualifiers()` 逐条输出原因，`eligible()` 要求
「可运行 + 运维条件全满足」。

### 可运行适配器

- `CsrAdapter`：从调优库装载 `CsrGraph`（复用 23.3 的同布局 CSR），按语料锚点定位起点，
  只支持 W2/W3/W4；其它负载明确返回「不支持（由调优 SQLite 承担）」，不静默返回 0；
- `FnWorkload`：把适配器查询接进既有 `Workload` 计时框架（3 热身 + 20 计时 + 冷/热两组），
  `run_adapter_report()` 产出可归档报告；
- `assert_governance_excluded()`：运行时守卫候选集合不含治理库（Req 14.1）。

### 依赖策略（Cargo dev-dependencies）

**不新增外部引擎依赖**。DuckDB / Kùzu 的 Rust crate 需下载/编译原生库并引入三平台二进制分发，
属于必须单独评审的依赖变更；本轮按 §7.4 把二者登记为不可运行 + 事实未核实，决策门槛因此
fail-closed 保留 SQLite。这不是「跳过评估」，而是「没有可复核证据就不替换」的既定默认结论。

## 2. 验证

```text
cargo test --test adr_harness candidates -- --nocapture
running 5 tests
candidates::unverified_fact_never_satisfies ... ok
candidates::candidate_registry_has_expected_shape ... ok
candidates::unavailable_candidates_explain_themselves ... ok
candidates::csr_adapter_runs_supported_workloads ... ok
candidates::adapter_workloads_feed_harness ... ok
test result: ok. 5 passed; 0 failed; 0 ignored
```

关键断言：

- 候选集合 = 3 个，治理库不在其中；本轮仅 `sqlite-tuned-csr` 有资格；
- DuckDB / Kùzu 都给出「本轮不可运行」原因与平台证据不足原因；
- `Unverified` 事实把 `satisfies_all()` 翻为 false（三态语义）；
- CSR 适配器 W2/W3/W4 返回非零工作量，W1 明确报不支持；
- 适配器负载经 `run_workload` 产出 3 个负载、冷/热两组完整报告。

## 3. 与任务约定的偏差

1. **未新增 dev-dependencies**（原因见 §1 依赖策略）：任务允许「评估用」，但依赖变更需单独评审；
2. **DuckDB / Kùzu 未实测**：登记为 Unavailable + Unverified，阈门 fail-closed，不伪造数字；
3. `baseline_sqlite.rs` 的 `Anchor` / `anchor_of` 提升为 `pub` 属 23.4 的复用需求（可见性调整，
   无行为变化）。
