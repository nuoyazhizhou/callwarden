# CG-C1 implement：正文三级回源落地（T-1796655776892-f5505fa0 / step 1）

## 变更清单

| 文件 | 变更 | 说明 |
| ---- | ---- | ---- |
| `rust_ext/src/daemon/fs_body_read.rs` | **新增**（约 600 行，含测试） | 三级回源核心：`BodySource`、`resolve_read_relative`、`read_file_body_tiered`、`read_file_body_from_git`、`cas_file_body_miss_reason`、`default_cas_db_path`、`read_symbol_body_from_graph`、`slice_lines` |
| `rust_ext/src/daemon/fs_handlers.rs` | 改 | ① `#[path = "fs_body_read.rs"] pub mod body_read`（同 build_flight/build_journal 挂载式，不动 daemon/mod.rs 白名单外文件）；② `handle_file_read` 改为三级回源 + 可选 `commit`；③ `handle_file_symbol_content` 改为 legacy 优先 + graph 行范围重切 + CAS 兜底；④ 删除因此不再被引用的私有 helper `resolve_owned_path` |

## 行为口径（§9 决策 2）

1. **① 磁盘**：`commit` 缺省时先读 `root/rel_path`；命中返回 `content_source=disk`。
2. **② git**：`git_repo::resolve_tree(rev)` → `list_tree` → 按 `/` 归一化相对路径精确匹配 →
   `read_blobs` 取字节（gix，零子进程）。显式 `commit` 时跳过①，不得用当前态冒充历史。
3. **③ CAS**：`cas_file_cache` 两版 DDL 均无正文列且无 path→content_hash 映射（precheck
   事实约束）⇒ 文件正文为结构性 miss，`cas_file_body_miss_reason` 查询 ready 行数并如实
   报告；三级全 miss 的错误信息逐级列出 `disk(...) | git(...) | cas(...)`。
4. **符号正文**：legacy 库（`symbol_contents` 表存在）保持原查询与字段；graph.db
   （`blob_symbols` 存在）用 `blob_symbols.start_line/end_line` + 文件正文重切；文件正文
   三级全 miss 时用 `blob_symbols.symbol_hash` 命中 `cas_symbol_contents.content` 兜底
   （`content_source=cas`）。`symbol_hash` 与 CAS 的 `content_hash` 同口径
   （`compute_symbol_content_hash`，见 `blob_store.rs` 披露 3）。

## 兼容性

- 响应字段只做**加性**变更：`file_read` 增加 `content_source`；`file_symbol_content`
  增加 `content_source`。legacy 磁盘命中内容、offset/limit 分页（`str::lines`）语义不变。
- 路径安全不放松：已存在路径仍走 `validate_owned_path_any`（canonicalize + owner ACL）+
  `ensure_root_containment`；不存在路径做纯词法根内前缀 + 拒绝 `.`/`..`/空段（fail-closed）。

## 测试与构建结果（本步骤实跑）

```
cargo test --lib body_read
running 8 tests
... all ok
test result: ok. 8 passed; 0 failed; 0 ignored; 0 measured; 2716 filtered out

cargo test --lib daemon::fs_handlers
test result: ok. 72 passed; 0 failed; 1 ignored; 0 measured; 2651 filtered out
```

新增 8 项覆盖：磁盘逐字节相等、工作树删除后 git 读回、显式 commit 不读当前态、CAS 结构性
miss 与三级错误枚举、行切片 1-based 闭区间、graph 符号正文重切、CAS 符号正文兜底、越根路径拒绝。
