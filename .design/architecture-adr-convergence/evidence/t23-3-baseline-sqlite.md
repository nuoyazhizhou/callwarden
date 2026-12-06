# 23.3 调优 SQLite 基线证据（Req 14.1、14.4）

- 任务：`T-1796111007683-fe225e48`「[ADR-S5] 阶段 5：存储引擎评估」
- 步骤：`S-1796111007699-ff1ed0d8`（23.3 implement）
- 目标文件：`rust_ext/benches/baseline_sqlite.rs`（新增）、`rust_ext/benches/harness/mod.rs`（挂载）、
  `rust_ext/Cargo.toml`（`autobenches=false` + 显式 `[[bench]] startup_bench`）
- 证据数据：`stage5-baseline-sqlite-p4096.json`、`stage5-baseline-sqlite-p16384.json`、
  `stage5-candidate-sqlite-csr.json`（本目录）
- Executor：`trae-executor` / `inst-1793414579172-exec` / `sess-1793414579172`
- 日期：2026-12-06
- 性质：评估代码 + 基准库全部位于基准数据根（`data_class=test`），**零生产数据写入**

## 1. 实现内容

| 能力 | 实现 |
| --- | --- |
| §5.6 schema | 复用 `ensure_graph_schema`（K 层 12 表 + H 层 11 表，`snapshot_entries` 为 `WITHOUT ROWID`），测试逐项断言 |
| 必要索引 | 5 个：`blob_symbols(name)`、`blob_symbols(local_qualified_name)`、`blob_symbols(symbol_hash)`、`resolved_edges(caller_parse_id, caller_local_id)`、`resolved_edges(callee_parse_id, callee_local_id)` |
| `page_size` | 4 KB 与 16 KB 两档；**必须先退出 WAL**（WAL 库会静默忽略 `page_size`），再 `VACUUM` 重写，最后回到 WAL |
| `mmap_size` | 256 MiB，逐连接注入（SQLite 的 mmap/cache 是连接级参数，只写库文件测不到） |
| 其它调优 | `journal_mode=WAL`、`synchronous=NORMAL`、`cache_size=-64MiB`、`temp_store=MEMORY`、只读连接 `query_only=1` |
| 内存 CSR | `CsrGraph`：`forward_offsets/forward_targets` + `backward_offsets/backward_sources`，服务 W2–W4；W3 口径为 **(节点, 深度) 行数**，与 SQL 递归 CTE 的 `UNION` 去重语义逐位对齐（单测断言 CSR == SQL） |
| 治理库 | `GOVERNANCE_ENGINE = sqlite-governance-fixed` 固定，`EVALUATED_STORES` 只含调优图谱库三档，单测断言治理引擎不在集合内（Req 14.1） |

### Cargo 变更的必要性（披露）

`benches/baseline_sqlite.rs` 是 `adr_harness` 测试目标的子模块（通过 `#[path]` 挂载，`super::` 引用
harness）。Cargo 默认会把 `benches/*.rs` 自动发现为独立 bench 目标，独立成 crate 根时 `super::`
无法解析、编译失败。因此本步骤把 `autobenches` 设为 `false`，并显式声明原有
`[[bench]] name = "startup_bench"`（`scripts/ci/check_startup_bench.py` 依赖 `cargo test --bench
startup_bench`，已用 `cargo test --bench startup_bench --no-run` 验证目标仍可构建）。

### CSR 复用差异（披露）

design §7.2 写「现有内存 CSR `GraphStore`」。`rust_ext/src/graph.rs` 是**私有模块**（`mod graph;`，
无 `pub use`），其 `CallGraph` / `build_csr_public` 对 bench 不可见。为评估去扩大生产 crate 的公开
API 不在本步骤范围，故在评估模块内实现**同布局**只读 CSR；布局与口径是否正确由单测
`csr_matches_sql_recursive_queries` 钉住（W2/W3/W4 三种查询与 SQL 递归 CTE 结果完全相等）。
后续如需把评估工具接回生产 `GraphStore`，应作为独立任务扩展 API。

## 2. 实测结果（本机，默认 seed 2×250×10=5,000 符号，3 热身 + 20 计时，热缓存 p95）

| 负载 | 阶段 0 基线（未调优） | 调优 4 KB | 调优 16 KB | SQLite+CSR 候选 |
| --- | --- | --- | --- | --- |
| W1 符号点查 | 0.946 ms | 0.016 ms | 0.019 ms | 0.016 ms |
| W2 一跳 | 1.894 ms | 0.834 ms | 0.742 ms | **0.0005 ms** |
| W3 深度 k=8 链 | 10.026 ms | 0.102 ms | 0.101 ms | **0.028 ms** |
| W4 影响半径 | 30.318 ms | 6.764 ms | 6.944 ms | **0.109 ms** |
| W5 文本搜索 | 2.811 ms | 1.375 ms | 1.510 ms | 1.627 ms |
| W6 批量导入（含索引） | 312.854 ms | 549.502 ms | 257.119 ms | 224.988 ms |
| W7 增量刷新 | 7.633 ms | 0.407 ms | 0.549 ms | 0.379 ms |
| W8 统计聚合 | 3.016 ms | 3.821 ms | 4.026 ms | 3.810 ms |

库尺寸：4 KB 页 2,084,864 B；16 KB 页 2,949,120 B（页内碎片更多，同语料文件更大）。

### 口径说明（不掩盖回归）

- **W1/W3/W4/W7 的大幅改善来自必要索引**（阶段 0 基线刻意不带额外索引，已作为基线事实披露），
  不是引擎差异；
- **W6 调优后反而比阶段 0 慢**：调优导入路径包含 `VACUUM` 重写 + 5 个索引维护 + checkpoint，
  这是「调优后」的真实代价，按 §7.4 的比较基准（调优基线）如实记录，不美化；
- **W8 16 KB 略慢于 4 KB**（4.03 ms vs 3.82 ms）：小语料上页大小差异落在噪声与页内碎片区间，
  不构成选型结论；
- 16 KB 相对 4 KB 没有稳定优势（W1/W5/W7 略慢），说明**页大小不是本工作负载的瓶颈**；
- 迁移成本口径：候选只需导入路径（W6）可用（§7.4 第 5 条），本表 W6 已实测。

## 3. 验证

```text
cargo test --test adr_harness
test result: ok. 41 passed; 0 failed; 2 ignored

cargo test --bench startup_bench --no-run
Finished `test` profile ... Executable benches\startup_bench.rs

cargo test --test adr_harness -- --ignored --nocapture stage5_archive_reports
CW_ADR_STAGE5 engines p4096=sqlite-tuned-p4096 p16384=sqlite-tuned-p16384 csr=sqlite-tuned-csr
（三份 JSON 已写入本证据目录）
```

关键断言：

- `tuned_db_applies_page_size_indexes_and_pragmas`：page_size 实际生效、5 个索引存在、
  `snapshot_entries` 为 `WITHOUT ROWID`、调优连接 `mmap_size > 0`；
- `page_size_comparison_covers_both_pages`：两档都产出完整 W1–W8，engine 标识可区分；
- `csr_matches_sql_recursive_queries`：CSR 的 W2/W3/W4 结果与 SQL 递归 CTE 完全一致；
- `csr_candidate_composes_full_workload_set`：候选覆盖 8 负载，W2–W4 由 CSR 覆盖、其余保留 SQLite；
- `governance_is_out_of_evaluation_scope`：治理库不在评估集合内。

## 4. 与任务约定的偏差

1. **CSR 为同布局自建**（原因见 §1 披露），未扩大生产 `graph` 模块 API；
2. **W6 在调优基线上慢于阶段 0**（原因见 §2），按真实数字记录；
3. 归档测试默认 `#[ignore]`，需 `CW_ADR_STAGE5_OUT` 显式触发，避免 `cargo test` 写证据目录；
   未设置环境变量时门禁不会把「没跑」当「通过」（23.5 的决策评估器会读到缺失报告并 fail-closed）。
