# 任务 16.2 交付证据：重新索引与符号数比对工具 `reindex_compare`

- 任务：T-1796110459899-73b1db28（[ADR-S3] 阶段 3：H 层迁移、重新索引与图谱切换）
- 步骤：S-1796110459926-75473514（16.2 实现重新索引与符号数比对工具）
- 提交：2db1931bb08d225bb47a4b8d5e835bc964f6a4a9
- 日期：2026-12-03
- 需求：Req 15.5；设计：design.md §8.1 阶段 3、§12 U-11（1%）

## 交付物

- `rust_ext/src/daemon/migration/reindex_compare.rs`（新增，白名单内，939 行）
- `rust_ext/src/daemon/migration/mod.rs`（接线 `pub mod reindex_compare;` + 模块清单注释，白名单外，result 披露）

## 实现内容

1. **三类数据源**（均只读连接，仅 `SELECT`）：
   - 旧库：`symbols` × `file_instances` × `workspaces`；
   - `graph.db`：`snapshots` → `snapshot_entries` → `blob_parses(status='ok')` →
     `blob_symbols`，每个 repo 只取**最新** snapshot；每个 blob 只取最新一条 ok
     parse（解析器指纹升级留下多条 parse 时避免重复计数）；
   - `governance.db`：`repos.data_class='production'` + `workspaces` 的
     `root_path` / `canonical_root` / `display_root` 建立「生产 repo ↔ 旧 workspace
     root」映射（依赖 13.4 / 13.5 / 14.1 已交付）。
2. **过滤口径**（tasks.md 16.2 原文）：
   - 排除绝对路径重复行：`rel_path` 以 `/`、盘符（`GLOB '[A-Za-z]:*'`）或 UNC
     双反斜杠开头的旧库行不计入；
   - 排除 `testcode/`：旧库 `rel_path` / `root_path` 与图库 `paths.rel_path`
     统一分隔符后含 `testcode/` 一律不计（design §5.5 / U-04）。
3. **偏差判定**：`deviation = |graph-legacy| / legacy`（legacy=0 时 graph=0 → 0，
   graph>0 → ∞），阈值 `DEFAULT_SYMBOL_COUNT_TOLERANCE = 0.01`（U-11），
   `deviation <= tolerance` 为通过。
4. **基线语义**：repo 在旧库有 workspace 登记但 0 符号 → 参与比对（图库 >0 即失败）；
   repo 完全没有旧登记 → `NoLegacyBaseline`，不阻塞但计入报告审计；旧库存在但
   未匹配 production repo 的 root 记入 `unmatched_legacy_roots`。
5. **Layer_H 计数对照**（Req 15.5）：`compare_h_layer_counts(legacy, 16.1 报告)`
   独立重新 `COUNT(*)` 旧库，判定 `legacy_rows == inserted + skipped` 且
   `target_rows >= legacy_rows`，检出迁移后漂移。
6. **路径入口**：`compare_from_paths(legacy, graph, governance, options)` 全部以
   `SQLITE_OPEN_READ_ONLY` 打开，失败码
   `E_REINDEX_COMPARE_{LEGACY,GRAPH,GOVERNANCE}_UNREADABLE`。

## 过程披露（提交卫生）

- 复跑期间发现并发会话把 `docs/handoff-2026-12-03.md` 预置到 index；首次 `git commit`
  误将其吸入。已 `git reset --soft HEAD~1` 撤销该提交、`git restore --staged`
  移除该文件后重新提交，**最终提交仅含上述 2 个白名单文件**（`git show --stat` 可核）。
- 期间 `index.lock` 由并发会话残留（无 git 进程持有），按 stale lock 处理后继续提交。

## 行数门禁披露（docs/agent-lessons.md 规则 47）

- `reindex_compare.rs` 939 行，超过 800 行软阈值（硬阈值 1500 未触碰）。
- 拆分建议（下一轮修改该文件时执行，不在本 step 扩大白名单）：
  实现段与测试段约 1:1，建议把 `mod tests` 抽到
  `reindex_compare_tests.rs`（`#[cfg(test)] #[path = "reindex_compare_tests.rs"] mod tests;`），
  保留 `reindex_compare.rs` 只负责数据源采集与偏差判定，可回落至 ~500 行。

## 验收

- `cargo test -p callwarden-core --lib --no-default-features --features sqlite-bundled reindex_compare`：
  6/6 passed, 0 failed（2694 filtered out，1.11s）；
- `rustfmt --check` 通过（reindex_compare.rs、mod.rs）；
- 仅白名单精确路径 `git add`，最终提交 2 文件。

## 测试覆盖（6 例）

生产 repo 映射 + 绝对路径/testcode 过滤 + 多 workspace 汇总 + 未匹配 root 披露、
1% 阈值边界（99/100 通过、98/100 失败）、无基线不阻塞 vs 0 对正数失败、
图库取最新 snapshot 且排除 failed parse/testcode、Layer_H 计数一致与漂移检出、
三库路径入口只读比对。
