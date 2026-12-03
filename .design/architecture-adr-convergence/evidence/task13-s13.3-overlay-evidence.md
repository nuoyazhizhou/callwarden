# 13.3 overlay.rs 证据（T-1796110066832-ef0e7350 / step#2）

## 交付物

- `rust_ext/src/daemon/graph_store/overlay.rs`（新增）：`refresh_overlay(store, root, workspace_id, rules)`
  - Req 7.3：`git status --porcelain=v2 -z --untracked-files=all --no-renames`（只读，Req 7.7）
    驱动变化集；应用忽略规则与语言过滤后，overlay 文件集合等于磁盘文件集合
  - Req 7.4：mtime 与 size 均未变化 → 跳过重读（`skipped` 计数，blob_id 不变）
  - 删除语义：磁盘不存在的路径 upsert `blob_id=NULL`（overlay_entries 删除标记行）
  - 剪除：`DELETE ... path_id NOT IN (json_each(changes))`——已提交/已还原路径的旧行移除
  - overlay_hash：排序后逐行 `path \0 blob_hash 或 "" \n` 的 SHA-256
  - symlink：`fs::symlink_metadata` 不跟随判定，跳过（与 git snapshot 跳过 120000 一致）
  - porcelain=v2 解析：`?`/`1`/`2`/`u` 记录取固定前置字段之后的剩余整体为 path
    （`-z` 模式路径不转义、可含空格）；`!` 与 rename origPath 段丢弃；去重保序
- `rust_ext/src/daemon/graph_store/mod.rs`：注册 `overlay` 模块导出
  （`refresh_overlay` / `OverlayError` / `OverlayRefresh`）

## 决策披露（交 13.4 / Planner 复核）

1. **scope_prefix 未接线**：design §6.2 伪代码的 `scope` 参数在本任务中未实现，
   workspace 范围过滤归 13.4（repo registry）/14.1（接线）落实。
2. **磁盘存在性驱动**：design 伪代码按 porcelain XY 状态区分删除/修改；实现改为
   stat 磁盘存在性驱动（存在且非 symlink → 读入，不存在 → 删除标记），对
   unmerged/阶段混乱状态更鲁棒（按磁盘现状读入，披露 4）。
3. **overlay_hash 口径**：design 只规定「排序后的清单哈希」；具体编码
   `path \0 blob_hash 或 "" \n` 为本任务自定，同一实现内稳定。
4. **unmerged 路径**：`u` 记录按磁盘现状读入（取工作区文件），不解析 stage 哈希。
5. **plain overlay 不在本任务**：plain 仓库的 overlay 刷新（无 git status 可用）
   归后续任务，本任务只覆盖 git 仓库。

## 验收

```
cargo test ... --lib graph_store::overlay -- --test-threads=4
→ test result: ok. 8 passed; 0 failed (6.76s)

cargo test ... --lib graph_store -- --test-threads=4
→ test result: ok. 63 passed; 0 failed (16.65s)  [41 + 8 git + 6 plain + 8 overlay]
```

8 测试覆盖：untracked+modified 纳入（reread=2）、删除标记（blob=NULL）、已提交路径
剪除（pruned=1）、mtime+size 未变跳过重读（等长内容 + set_modified 恢复 mtime）、
忽略规则与语言过滤（reread=0）、内容变化改变 overlay_hash、非 git 目录报错
（E_OVERLAY_FAILED）、porcelain=v2 解析含空格路径（`1`/`u`/`?`/`!` 四类记录）。

## 提交

见 commit ledger `T-1796110066832-ef0e7350:s13.3`。
