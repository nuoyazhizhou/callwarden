# T-1796110003660-39af7968 / step#5（S-1796110003703-3c409b94）证据：图谱批量导入分批提交

- 任务：S3 graph.db schema 与 blob 层（tasks.md §12.6）
- 步骤：S-1796110003703-3c409b94 — 图谱批量导入分批提交，单批事务时长
  不超过 200 ms、可配置
- 合同要求：Requirement 4.9；design §5 ADR-003 决定 4、§12 U-07

## 交付物

- `rust_ext/src/daemon/graph_store/batch_writer.rs`（新增，step 白名单内）：
  - `BatchWriter::write_batched(items, apply_item)`：逐项投喂，事务存续达到
    `max_batch_ms` 即 `COMMIT` 并 `BEGIN IMMEDIATE` 新批（Req 4.9）；时间口径
    = BEGIN 到提交决策点（apply 完成时刻），提交 fsync 不计入
  - `DEFAULT_MAX_BATCH_MS = 200`（U-07 建议默认），`set_max_batch_ms` 运行时
    可调；`BatchReport{items, batches, max_batch_ms_observed, total_ms}`
  - 失败语义：`apply_item` Err → 回滚当前批，已提交历史批保留，
    `BatchWriterError.committed_batches` 报告准确（模块披露 2）
  - 事务管理用显式 `BEGIN IMMEDIATE`/`COMMIT`/`ROLLBACK` 语句（语句级管理，
    避免 rusqlite `Transaction` 的 &mut 借用横跨循环的 E0499；单写者语义与
    blob_store 一致）
  - 6 个单测：默认 200ms + 可配置、快导入合并单批、0ms 上限每项一批
    （确定性分批）、中途失败双场景（0ms=60 批已保留 / 200ms=单批全回滚）、
    零外键守卫、空输入无空事务
- 白名单外披露：`graph_store/mod.rs`（`pub mod batch_writer` + re-export）

## 语义披露（交 Planner / 13.x 快照构建复核）

1. 上限是**软上限**：单条 apply 超时长时批观测时长可超上限（项粒度截断）；
   `max_batch_ms_observed` 记录峰值供审计。
2. 失败回滚粒度 = 当前批；导入幂等性由调用方保证（13.1 snapshot 按 blob
   内容寻址，重跑幂等）。
3. 不跨库（Req 4.7）：BatchWriter 只持一个 graph.db 连接。

## 验收证据

- `cargo test --lib graph_store`：41 passed / 0 failed（blob_store 13 +
  schema 10 + gc 7 + view_paths 5 + batch_writer 6）
- 全量 lib（test-threads=4）：**2618 passed / 1 failed / 1 ignored**（117s）
  ——唯一失败仍为既有外部归属基线 stepless adjudicator
- 集成测试 20 个二进制：全绿无 FAILED（120 tests）
- rustfmt：batch_writer.rs / mod.rs 通过
- 提交：见 commit ledger s12.6 条目

## 测试修正记录

- 首跑 2 处：BatchWriter 测试连接未建 graph schema（补 ensure_graph_schema）、
  items 0..=59 计 60 批的计数笔误——均属测试修正，实现无缺陷。
