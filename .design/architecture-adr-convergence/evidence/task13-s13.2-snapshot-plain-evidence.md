# 13.2 snapshot_plain.rs 证据（T-1796110066832-ef0e7350 / step#1）

## 交付物

- `rust_ext/src/daemon/graph_store/snapshot_plain.rs`（新增）：`build_plain_snapshot(store, root, repo_id, rules)`
  - Req 7.9：文件系统扫描生成清单，清单哈希直接作为 `tree_sha`（plain 无 git tree）
  - 复用语义：同 `(repo_id, tree_sha=manifest_hash, ignore_rules_hash)` 命中即复用；并发 UNIQUE 撞约束回读复用
  - manifest_hash 口径与 git snapshot 完全一致（共享 `manifest_hash_of`：排序后 `path\0blob_hash\0mode\n` sha256），mode 统一 100644
  - 扫描：递归 `read_dir`，symlink 跳过（与 git 跳过 120000 一致），应用 `IgnoreRules` + 语言过滤，rel path 统一 `/` 分隔（与 git `ls-tree` 口径一致）
  - 入库：读文件 → `canonicalize_bytes` → `ingest_canonical` → blob_id → `ensure_parsed`（同步，失败记录不阻塞，Req 6.6）；`commit_sha` 为 NULL
  - U-08：plain blob 原始字节不缓存——读后即规范化入库，字节即弃；`blobs` 表只存哈希行
- `rust_ext/src/daemon/graph_store/mod.rs`：注册 `snapshot_plain` 模块导出
- `rust_ext/src/daemon/graph_store/snapshot_git.rs`（披露性重构）：`query_snapshot_by_tree`/`load_blob_hashes` 改 `pub(crate)`；manifest 计算提取为共享 `manifest_hash_of`（等价重构，snapshot_git 8 测试全绿验证）

## 验收

```
cargo test ... --lib graph_store::snapshot_plain -- --test-threads=4
→ test result: ok. 6 passed; 0 failed (1.75s)

cargo test ... --lib graph_store -- --test-threads=4
→ test result: ok. 55 passed; 0 failed (5.38s)  [41 + 8 git + 6 plain]
```

6 测试覆盖：确定性（同内容两次构建同 snapshot_id，第二次 reused）、内容变化产生新 snapshot 且
旧 snapshot 保留（历史只追加）、忽略规则与语言过滤、子目录递归 + rel path `/` 分隔排序、
mode 100644、根不存在报错（E_SNAPSHOT_PLAIN_FAILED）。

## 提交

见 commit ledger `T-1796110066832-ef0e7350:s13.2`。
