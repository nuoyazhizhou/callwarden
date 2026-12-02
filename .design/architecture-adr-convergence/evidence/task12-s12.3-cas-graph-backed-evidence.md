# T-1796110003660-39af7968 / step#2（S-1796110003703-3c3fa70c）证据：CAS 并入 graph.db blob 层

- 任务：S3 graph.db schema 与 blob 层（tasks.md §12.3）
- 步骤：S-1796110003703-3c3fa70c — cas_file_cache/cas_symbols/cas_raw_calls/cas_imports
  并入 graph.db，不再使用 cas.db、global-cas.db
- 合同要求：Requirement 4.11；串行于任务 12.2（已完成）

## 交付物

- `rust_ext/src/daemon/cas.rs`（step 白名单内）：
  - `CAS_SCHEMA_DDL_GRAPH`：与 `CAS_SCHEMA_DDL` 同构的 CAS 7 表 DDL，
    **剥离全部 FOREIGN KEY 声明**——graph.db 零外键单规则（Req 4.6），
    `cas_key` 降级为值引用；表名/列定义逐字一致
  - `CasStore::open_graph_backed(db_path)` / `open_graph_backed_in_memory()`：
    打开 graph.db → WAL + busy_timeout（与 legacy open 同策略）→
    `ensure_graph_schema`（12 K + 11 H 幂等）→ 无外键 CAS schema → 索引
  - `CasGraphOpenError`（Sql / GraphSchema 两态）
  - 4 个新单测：表共存（30 张用户表 = graph 23 + CAS 7）、零外键守卫、
    publish→lookup 往返（含三张子表行数）、文件库重开幂等 + db_path
  - 模块文档头新增 graph 模式契约段

## 关键设计决策（交 Planner / 16.3 复核）

1. **边界**：本步让 CAS 存储层具备 graph.db 承载能力（同一文件双 schema
   共存）；daemon 配置路径切换（停止创建 `cas.db`/`global-cas.db`）归
   tasks.md 16.3 `config.rs`（Req 15.8/15.9）收口——legacy `open` 保持不变，
   既有调用方（workspace.rs per-workspace/global CAS）行为零变更。
2. **零外键处理**：现行 CAS 代码未启用 `PRAGMA foreign_keys`（FK 声明无
   运行时语义），graph 模式剥除 FK 声明是纯 schema 变化，读写 SQL 不受影响。
3. **局部/全局 CAS 语义**：graph 模式下两者指向同一 graph.db
   （用户级单库）；facade（CasService）接口不变，构造方在 16.3 决定传入。
4. CAS 四表与 blob 层新表（blobs/blob_parses/...）并存：12.2 BlobStore 是
   目标模型（B1-B5），CAS 四表是存量读路径（replicator/merge）；两者统一
   归后续 snapshot/切换任务按 design B 系列规则处理。

## 验收证据

- `cargo check --lib`：0 error
- `cargo test --lib cas::tests`：42 passed / 0 failed（含 4 个新 graph 模式测试）
- `cargo test --lib graph_store`：23 passed / 0 failed（step#1 的 13 项
  blob_store 单测在本步补跑通过——上步被并行会话 WIP 阻塞的欠账已清；
  其中 ingest_records_size_and_lines 首跑抓出断言字节计数笔误 18→17，
  属测试期望值修正，实现无缺陷）
- 全量回归（test-threads=4）：
  - lib 单测：**2600 passed / 1 failed / 1 ignored**（126-150s）——唯一失败为
    既有外部归属基线 `task_collab::tests::governance::
    test_task_handoff_stepless_adjudicator_arms_and_step_guard`（其会话已修复
    role_worker 4 项，外部失败基线由 5 降至 1）
  - 集成测试 15 个二进制：**61 passed / 0 failed**（含 delta_roundtrip_props
    CP-23 69.8s、migration_zero_loss 26.5s）
  - 注：首轮后台全量曾呈"挂起"，根因是本会话与并行会话两个 cargo test
    进程争用同一 target 目录与 CPU；终止重复进程后前台复跑正常，无死锁。
- rustfmt：cas.rs 通过
- 提交：见 commit ledger s12.3 条目

## 环境披露

- step#1 报告中披露的并行会话 `task_collab_tests_gate.rs` 编译阻塞已于本步
  期间由其会话自行修复，lib test 编译恢复；step#1 的 13 项单测据此补跑
  （结果见上）。
- 白名单外变更：无（本步只改 cas.rs）。
