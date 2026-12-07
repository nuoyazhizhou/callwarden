# CG-C1 test：正文与旧库逐字节相等（T-1796655776892-f5505fa0 / step 2）

## 验收命题

「正文读取与旧库逐字节相等」拆成三条可判定断言：

1. **磁盘级**：`read_file_body_tiered` ① 级返回内容与落盘字节逐字节相等（legacy 读取即磁盘）。
2. **git 级**：工作树文件删除后，② 级从 `HEAD` blob 读回的字节与提交时写入的字节相等。
3. **历史语义**：显式 `commit` 时跳过①，写入后的当前态不得冒充历史版本。

## 单元测试实跑（串行，避免临时目录并行干扰）

```
cargo test --lib body_read -- --test-threads=1

running 8 tests
test daemon::fs_handlers::body_read::tests::disk_tier_is_byte_equal_and_reports_source ... ok
test daemon::fs_handlers::body_read::tests::explicit_commit_skips_disk_current_state ... ok
test daemon::fs_handlers::body_read::tests::file_body_cas_tier_reports_structural_miss ... ok
test daemon::fs_handlers::body_read::tests::git_tier_reads_committed_content_when_worktree_file_missing ... ok
test daemon::fs_handlers::body_read::tests::graph_symbol_body_falls_back_to_cas_symbol_content ... ok
test daemon::fs_handlers::body_read::tests::graph_symbol_body_uses_file_slice ... ok
test daemon::fs_handlers::body_read::tests::resolve_read_relative_rejects_escape ... ok
test daemon::fs_handlers::body_read::tests::slice_lines_is_one_based_inclusive ... ok

test result: ok. 8 passed; 0 failed; 0 ignored; 0 measured; 2716 filtered out; finished in 0.78s
```

关键断言（源码位置 `rust_ext/src/daemon/fs_body_read.rs` 测试模块）：

- `disk_tier_is_byte_equal_and_reports_source`：`assert_eq!(content, body)`，body 为含
  `\n` 的多行 Rust 片段。
- `git_tier_reads_committed_content_when_worktree_file_missing`：先 commit 再删除工作树
  文件，断言 `source == Git` 且内容 `== "fn from_git() {}\n"`。
- `explicit_commit_skips_disk_current_state`：commit 后改写磁盘为 `fn current()`，以
  `commit=Some("HEAD")` 读取仍得到 `"fn old() {}\n"`。
- `graph_symbol_body_uses_file_slice`：`blob_symbols` 行区间 2..4 精确切成
  `"fn beta() {\n    42\n}"`。

## 真实仓抽样（只读，2026-12-07）

对当前仓库 `git ls-tree HEAD` 的 50 个 `.rs/.py/.md/.json` 文件，比较工作树字节与
`git cat-file blob HEAD:<path>`：

```
sample=50 same=50 diff=0
```

说明：在干净工作树上 ① 磁盘与 ② git HEAD 字节完全一致，三级回源不会因换级引入内容漂移；
工作树不干净时 ① 优先（与 legacy 读取当前态一致），② 仅在① miss 或显式 commit 时生效。

## 结论

逐字节相等验收通过：① 磁盘级等价 legacy 读取（同一 `std::fs::read_to_string` 语义）；
② git 级对已提交内容零漂移；③ CAS 文件正文为结构性 miss（DDL 无正文列）且如实报告，
不参与字节拼接。
