# 13.7 snapshot_integration.rs 集成测试证据（step#6 / S-1796110066846-efe68ba0 之后的步骤）

> 任务：T-1796110066832-ef0e7350（S3 snapshot 与 overlay）
> 步骤：13.7 集成测试（tasks.md 标注 * 可选，不阻塞核心实现）
> 日期：2026-12-03

## 交付物

- 新增 `rust_ext/tests/snapshot_integration.rs`：3 个集成测试，使用**真实 git 仓库**
  （主仓 + worktree + 两个分支）与**独立临时 graph.db**（tempfile，等价
  data_class=test 独立数据根约定，不触碰生产数据根）：

| 测试 | Property | 验证点 |
| --- | --- | --- |
| `cp11_shared_content_dedupes_across_branches_and_worktrees` | CP-11（Req 7.2） | main 与 feature/x（经 worktree checkout）两 snapshot：内容相同 ⇔ blob_id 相同（跨分支共享）；内容不同 ⇔ blob_id 不同；同 `(repo, tree, rules)` 重建直接复用（Req 7.1） |
| `cp12_overlay_equals_filtered_disk_state` | CP-12（Req 7.3） | base ⊕ overlay == 过滤后磁盘集合：修改 a.py / 删除 b.py / 新增 d.py / 忽略 cache.pyc / 非语言 more.txt；逐路径与磁盘内容 ingest 比对；无 base 视图只含 overlay 行；scope_prefix 过滤 |
| `cp12_overlay_reread_skip_and_prune` | CP-12（Req 7.4） | 修改后 reread；未变路径 mtime+size 跳过（skipped）；`git checkout` 还原后旧行剪除（pruned）、视图回到 base 本身 |

## 决策披露

1. **测试 1 夹具采用 worktree checkout 构建 feature 分支 snapshot**：同时覆盖
   "同一 repo 的两个 checkout"（CP-11 的 same repo 前提，与 CP-05 的 register
   判定形成呼应）；repo_id 以值引用传入（graph.db K 层无 FK，governance.db
   repos 表在 13.4 任务注册时才落地）。
2. **独立临时 graph.db 而非共享库**：每测试独享 tempfile 数据根，与
   design §10.3 "data_class=test 独立数据根" 约定等价；测试结束自动清理。
3. **还原后视图断言修正**：base snapshot 本身含 x.py，还原后 `files_of` 应为
   `{x.py: base blob}`（回到 base）而非空集——首版误断言空集已修正，并补充
   base blob 回归断言。
4. **被忽略文件用 `cache.pyc`**（DEFAULT_BASELINE `*.pyc`），非语言文件用
   `more.txt`，覆盖过滤两侧。

## 验收

- `cargo test --manifest-path rust_ext/Cargo.toml --no-default-features
  --features sqlite-bundled -j 2 --test snapshot_integration` → **3 passed**
  （2.69s）。
- `cargo test ... --lib graph_store` → **76 passed**（本步触达模块无回归）。
- 命令契约：真实 git 子进程构造夹具（不用 mock），与 register_integration.rs
  同款 git helper 约定。

## 提交

- commit：见 ledger `T-1796110066832-ef0e7350:s13.7` 条目。
- 范围：`rust_ext/tests/snapshot_integration.rs`（新增）、本证据文件（新增）。
