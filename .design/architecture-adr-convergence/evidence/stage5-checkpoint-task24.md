# 阶段 5 验收检查点（任务 24）证据

- 任务：`T-1796111112868-7bae3a2c`（step `S-1796111112911-7e3e16f4`，audit）
- 日期：2026-12-06
- 依赖：23.1–23.6（阶段 5 存储引擎评估）
- Executor：`trae-executor` / `inst-1793414579172-exec` / `sess-1793414579172`

## 1. 验收项与结果

| # | 验收项（Req 15.7） | 证据 | 结果 |
| --- | --- | --- | --- |
| 1 | 基准结果已写入 ADR-006 | `docs/design/adr-006-storage-engine-evaluation.md` 附录 A（提交 `b1996fd`）：A.1 条件、A.2 p95 对比表、A.3 门槛判定、A.4 结论 | ✅ |
| 2 | 引擎决策已写入 ADR-006 | 附录 A.3「决策：保留 SQLite（`GateDecision::KeepSqlite`）」+ 状态行改为「已实测并决策」；与 `stage5-decision-gate.json` 的 `decision=keep_sqlite` 一致 | ✅ |
| 3 | 阶段 5 不涉生产数据，无需回滚 | 所有基准库在 `%USERPROFILE%\.callwarden-bench`（`data_root.json` = `{"data_class":"test"}`），生产根 `%USERPROFILE%\.callwarden` 无 `data_root.json`、未被写入；`preconditions`/`corpus` 只读或写基准根 | ✅ 无需数据回滚 |
| 4 | 零容忍门禁 | `python scripts/ci/check_migration_freeze.py --mode zero` | ✅ 通过（模式 zero，四类信号 0 命中） |
| 5 | Cargo 产物门禁 | `python scripts/ci/check_cargo_bins.py` | ✅ `autobins=false, [[bin]]=cw-daemon, crate-type 无 cdylib` |
| 6 | 发布物门禁 | `python scripts/ci/check_release_artifacts.py --path dist` | ✅ 无 `cw.exe` / `cw-client.exe` / `callwarden_core` |
| 7 | 客户端纯度 | `python scripts/check_client_purity.py` | ✅ `server/tools + cw.py + cli/` 0 违例 |
| 8 | 全部目标可编译（autobenches 变更回归） | `cargo check --all-targets`（`rust_ext/`） | ✅ Finished |
| 9 | 阶段 5 测试 | `cargo test --test adr_harness` | ✅ **56 passed / 0 failed / 3 ignored** |
| 10 | Python 子集 | `pytest tests/test_migration_manifest.py tests/convergence/test_m2_client_purity.py -q` | ✅ 26 passed |
| 11 | 归档复跑能力 | `--ignored stage5_archive_reports` / `stage5_decision_gate`（需 `CW_ADR_STAGE5_OUT` / `CW_ADR_STAGE5_EVIDENCE`） | ✅ 两份归档测试均实跑通过 |

## 2. 阶段 5 提交与证据索引

| 步骤 | 提交 | 证据 |
| --- | --- | --- |
| 23.1 前置检查 | `506a0b0` | `t23-1-preconditions.md` |
| 23.2 固定语料 + 基准数据根 | `91aefb4` | `t23-2-corpus.md` |
| 23.3 调优 SQLite 基线 + 内存 CSR | `4cd7b2f` | `t23-3-baseline-sqlite.md`、`stage5-baseline-sqlite-p4096.json`、`stage5-baseline-sqlite-p16384.json`、`stage5-candidate-sqlite-csr.json` |
| 23.4 候选适配器 | `f0e7abb` | `t23-4-candidates.md` |
| 23.5 决策门槛 | `8d5d0d3` | `t23-5-decision-gate.md`、`stage5-decision-gate.json` |
| 23.6 ADR-006 附录 | `b1996fd` | `t23-6-adr-appendix.md` |

台账：每个步骤均按「白名单 add → 含 task_id 的 commit → rev-parse → 文本级追加 → ledger commit → `cw refresh --all`」执行。

## 3. 决策结论摘要

- **保留 SQLite**（Req 14.6 默认结论），依据 design §7.4：
  - 门槛 1 失败：前三频繁负载（W1/W2/W5）仅 W2 达 1668.60x；W1 1.02x、W5 0.85x；
  - 门槛 3 失败：W9 并发负载未实现，按 fail-closed 视为未满足；
  - 门槛 4 对外部候选（DuckDB / Kùzu）失败：未引入依赖，运维事实未核实。
- 调优基线的真实收益：索引 + mmap 让 W1 提升 ~59x、W3 ~98x、W7 ~19x；16 KB 页无稳定优势；
  调优 W6 因索引维护/VACUUM 慢于阶段 0（已如实记录，不美化）。
- 内存 CSR 的图遍历收益显著（W2 1668x / W3 3.6x / W4 62x），但按其覆盖范围不足以满足
  「前三频繁负载至少两项」——作为查询路径优化另行立项，不改变引擎决策。

## 4. 回滚条件

- **数据回滚：不需要**。阶段 5 未写生产数据根、未改 `callwarden.db` / `governance.db` / `registry.db`；
  基准库位于独立的 `data_class=test` 根，可随时删除。
- **代码回滚（如需）**：`git revert b1996fd 8d5d0d3 f0e7abb 4cd7b2f 91aefb4 506a0b0`（逆序）只影响
  `rust_ext/benches/`、`rust_ext/Cargo.toml`（`autobenches` + `[[bench]] startup_bench`）与 ADR 附录。
  特别注意：`autobenches=false` 与 `[[bench]] startup_bench` 必须成对回退，否则
  `scripts/ci/check_startup_bench.py`（`cargo test --bench startup_bench`）找不到目标，属显式人工决策。

## 5. 如实记录的既有基线红（非本阶段引入）

1. `tests/convergence/test_m1_route_matrix.py`：矩阵期望 245，注册实测 257（`docs/mcp_tools.md` 权威口径 257），
   属 RP-08 之后既有漂移，阶段 4 检查点已登记。
2. `tests/convergence/test_t4_multi_workspace_agent.py::test_lease_in_a_does_not_block_b`：本机 daemon 超时（环境）。
3. 本机全量 `pytest -n auto` 在 xdist teardown 报 `OSError: cannot send (already closed?)`，故检查点采用
   门禁脚本 + Rust 目标 + Python 子集取证。

## 6. 遗留项（交后续角色，不阻塞阶段 5 关闭）

- **W9 并发负载未实现**（`workloads.rs` 只覆盖 W1–W8）：导致门槛 3 永远 fail-closed；补齐后应复跑
  `stage5_archive_reports` + `stage5_decision_gate`。owner：性能回归门禁任务。
- **真实 git 语料未索引**：清单已固定 4 个 commit（callwarden/hermes-agent/orca/GitNexus），本轮基准用固定
  合成语料（与阶段 0 同口径）；真实语料索引属性能回归门禁扩展项。
- **TokenSlim 未克隆**：清单显式 `not_cloned`，不参与本轮。
- **DuckDB / Kùzu 未实测**：依赖引入需单独评审（原生库/三平台分发/许可证）；当前登记为不可运行，
  决策 fail-closed。
- `benches/harness/mod.rs` 顶部文档与 `tasks.md 1.8` 仍写「W1–W9 接口」，实际 W9 只有枚举无负载，
  属文档与实现口径差异；建议在补齐 W9 时一并校正。
