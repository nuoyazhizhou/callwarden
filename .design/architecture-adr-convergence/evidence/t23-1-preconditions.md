# 23.1 阶段 5 前置检查证据（Req 14.7）

- 任务：`T-1796111007683-fe225e48`「[ADR-S5] 阶段 5：存储引擎评估」
- 步骤：`S-1796111007699-ff1bcbcc`（23.1 implement）
- 目标文件：`rust_ext/benches/harness/preconditions.rs`（新增）、`rust_ext/benches/harness/mod.rs`（导出）
- Executor：`trae-executor` / `inst-1793414579172-exec` / `sess-1793414579172`
- 日期：2026-12-06
- 性质：只读文件检查，**零生产数据写入、零数据库访问**

## 1. 实现内容

`preconditions::verify(workspace_root)` 在评估开始前 fail-closed 核验两项：

| # | Requirement | 检查对象 | 通过判据 |
| --- | --- | --- | --- |
| 1 | Req 14.7「阶段 3 已完成」 | `.design/architecture-adr-convergence/evidence/stage3-checkpoint-task18.md` | 含「阶段 3 检查点关闭」或「任务 18 已 closed」，且含 `PASS` 判定 |
| 2 | Req 14.7「需求 13 诊断结论已记录」 | `docs/design/perf-diagnosis-baseline.md` | 含「性能诊断基线与待测项分类」「TimingReport」「定性判据」三个章节标记 |

- 两项任一不满足 → `PreconditionError { code: "E_STAGE5_PREREQ_MISSING", missing: [...] }`，一次列全缺口；
- 只读 `fs::read_to_string`，不打开数据库、不访问 daemon、不写任何文件；
- `default_workspace_root()` 由 `CARGO_MANIFEST_DIR` 的父目录推导，避免硬编码路径。

阶段 3 依据：任务 18 证据 §19–§20 记录「任务 18 已 closed，阶段 3 检查点关闭（5/6 PASS + #6 移交 CG-D3）」。

## 2. 验证

```text
cargo test --test adr_harness preconditions -- --nocapture
running 4 tests
test preconditions::tests::real_workspace_passes_preconditions ... ok
test preconditions::tests::empty_workspace_fails_closed_with_both_items ... ok
test preconditions::tests::stage3_evidence_without_closed_marker_is_rejected ... ok
test preconditions::tests::diagnostics_doc_without_markers_is_rejected ... ok
test result: ok. 4 passed; 0 failed; 0 ignored
```

- 真实仓库根通过两项检查；
- 空工作区两项都报缺失，错误码为 `E_STAGE5_PREREQ_MISSING`；
- 阶段 3 证据只写「NOT PASSED」时拒绝（不把未通过当完成）；
- 诊断文档为空壳时拒绝，并指出缺失的章节标记。

## 3. 边界与已知限制

- 本检查只看**已归档证据文本**，不查询任务数据库（bench 目标不持有 daemon 连接）；
  任务状态以证据文档记录为权威，符合阶段 0–4 的证据链约定；
- 不对证据文件做哈希钉死：阶段 3 证据是只追加文档，后续复评会追加章节，钉死哈希会误伤；
- 未纳入本步骤：阶段 0 基线报告存在性（由 23.3/23.5 使用与校验）。
