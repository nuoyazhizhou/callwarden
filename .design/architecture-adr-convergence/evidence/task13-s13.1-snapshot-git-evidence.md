# 13.1 snapshot_git.rs 证据（T-1796110066832-ef0e7350 / step#0）

## 交付物

- `rust_ext/src/daemon/graph_store/snapshot_git.rs`（新增）：`build_snapshot(store, repo_root, repo_id, commit, rules)`
  - Req 7.1：同 `(repo_id, tree_sha, ignore_rules_hash)` 复用同一 `snapshot_id`（事务 UNIQUE 撞约束回读复用）
  - Req 7.2：未变路径跨 snapshot 同一 `blob_id`（`git_oid_cache` 命中 + `git_oid_cache_hits` 计数）
  - Req 7.5：跳过 symlink（mode 120000）与 submodule/gitlink（mode 160000）
  - Req 7.7：manifest_hash = 排序后逐条 `path\0blob_hash\0mode\n` 的 sha256（口径披露见模块文档）
  - 流程：`rev-parse <commit>^{tree}` → 复用检查 → `ls-tree -r -z --full-tree` 过滤（type/mode/ignore/语言）
    → git_oid_cache 查找（miss 则 `cat-file --batch` → canonicalize → ingest + INSERT OR IGNORE cache）
    → schedule_parse 同步化（ensure_parsed 自带 find_parse 快路径；cache 命中但无 parse 行的条目补一次 cat-file）
    → 事务插入 snapshots/paths/snapshot_entries
- `rust_ext/src/daemon/graph_store/mod.rs`：注册 `snapshot_git` 模块导出

## 设计决策披露（模块文档头部）

1. manifest_hash 编码口径自定（排序后 `path\0blob_hash\0mode\n` sha256）
2. `CANON_RULES_VERSION = "v1"`（`git_oid_cache.canon_rules_version`）
3. hash_algo 由 `rev-parse --show-object-format` 探测，失败回落 "sha1"
4. schedule_parse 同步化（design §6.2 伪代码为异步调度；13.1 单体实现内联）
5. 非 UTF-8 路径 lossy 解码（精确保留归 13.3）
6. cat-file 头解析用 LF 协议，不依赖 git ≥ 2.36 的 `--batch-command` 变体

## 验收

```
cargo test --manifest-path rust_ext/Cargo.toml --no-default-features --features sqlite-bundled -j 2 --lib graph_store::snapshot_git -- --test-threads=4
→ test result: ok. 8 passed; 0 failed (2.77s)

cargo test --manifest-path rust_ext/Cargo.toml --no-default-features --features sqlite-bundled -j 2 --lib graph_store -- --test-threads=4
→ test result: ok. 49 passed; 0 failed (4.21s)  [41 原有 + 8 新增]
```

8 测试覆盖：snapshot_id 确定性（Req 7.1，含规则集维度）、未变路径复用 blob_id（Req 7.2）、
symlink/submodule 跳过（Req 7.5）、忽略规则与语言过滤、git_oid_cache 二次命中、
manifest_hash 内容敏感 + 解析只调度一次、非仓库目录报错、cat-file 缺失对象行跳过。

## 提交

见 commit ledger `T-1796110066832-ef0e7350:s13.1`。
