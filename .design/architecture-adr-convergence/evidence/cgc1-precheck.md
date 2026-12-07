# CG-C1 precheck：正文读取三级回源（T-1796655776892-f5505fa0 / step 0）

## 口径来源（不得在卡内重开）

- `.design/architecture-adr-convergence/codegraph-cutover-plan.md` §9 决策 2：
  `blobs` 不新增 `content` 列；文件正文读取顺序 = ① workspace 磁盘当前文件 → ②
  `git show <commit>:<path>`（历史版本）→ ③ CAS（`cas.db` `cas_file_cache`）；
  符号正文 = 文件正文 + `[start_line, end_line]` 行范围重切。
- §3.1 G2（2026-12-04 更正）：legacy `file_contents` 同样只存 `content_hash/language/
  total_lines`，**从不存正文**；graph.db 不存正文与现状一致。

## 现状代码勘察

| 位置 | 现状 | 与目标的差距 |
| ---- | ---- | ---- |
| `rust_ext/src/daemon/fs_handlers.rs:3087` `handle_file_read` | 仅 `std::fs::read_to_string(real)`；real 经 `resolve_owned_path`（`validate_owned_path` 要求文件存在） | 缺 ② git 与 ③ CAS；文件被删/读失败直接 `file_read_failed` |
| `rust_ext/src/daemon/fs_handlers.rs:3241` `handle_file_symbol_content` | 直接查 legacy `symbols`+`symbol_contents`（symbol_hash = content_hash） | graph.db 无这两张表；需按“文件正文 + 行范围重切”，并以 CAS `cas_symbol_contents` 兜底 |
| `rust_ext/src/daemon/git_repo.rs:258/276/334` | `resolve_tree(commit)→tree_sha`、`list_tree(tree_sha)→Vec<TreeLeaf{mode,oid,path}>`、`read_blobs(&[oid])→bytes`（gix，零子进程） | 可直接复用实现 `git show <commit>:<path>` 语义 |
| `rust_ext/src/daemon/cas.rs:39` / `db/cas_schema.py:30` | `cas_file_cache` 无正文列（仅 `content_hash/file_size/total_lines/...`）；`cas_symbol_contents(content_hash, content)` 存符号级正文 | ③ 对**文件正文**结构性 miss（CAS 是增量缓存非全文库，与 §9 依据一致）；对**符号正文**可命中 |

## 事实约束（非方案重开）

`cas_file_cache` 在两个 DDL（legacy `CAS_SCHEMA_DDL` 与 graph `CAS_SCHEMA_DDL_GRAPH`）中均
**没有正文列**，CAS 也没有 path → content_hash 的映射列。因此：
- 文件正文第 ③ 级只能做“查 `cas_symbol_contents` 是否可满足”的探测；签名为整个文件时不可
  逐字节重建，按结构性 miss 处理并在错误信息中如实列出三级的失败原因。
- 符号正文第 ③ 级是真实可命中的路径：`blob_symbols.symbol_hash`（或 legacy
  `symbol_contents.content_hash`）→ `cas_symbol_contents.content`。

## 实现范围（所有权白名单）

- `rust_ext/src/daemon/fs_handlers.rs`（唯一生产文件）：新增三级回源 helper、改造
  `handle_file_read`（支持可选 `commit` 历史版本读取）、改造 `handle_file_symbol_content`
  的 graph 模式符号正文重切 + CAS 兜底；单元测试同文件 `#[cfg(test)]`。
- 不改 RPC 名称、不删既有响应字段（新增字段为加性）；legacy 磁盘命中路径字节不变。

## 验收与测试计划

1. `cargo test --lib fs_handlers`（新增/存量测试全绿）。
2. 字节相等：磁盘命中路径返回内容与 `std::fs::read_to_string` 逐字节相同；offset/limit
   分页语义不变（`str::lines`）。
3. git 级：临时 git repo 构造“已提交但工作树删除”的文件，断言可从 `HEAD` 读回原始字节。
4. CAS 级：内存 CAS schema 写入 `cas_symbol_contents`，断言符号正文在文件不可读时可命中。
5. 中文注释、无 TODO/FIXME、不新增依赖。

## 风险

- `resolve_owned_path` 要求文件存在：历史读取需改为“根内词法归一 + 存在时 owner 校验”的组合，
  不得放松越根校验（`..`/绝对路径仍经 `anchor_path_to_root` + 组件级前缀校验）。
- list_tree 为全树展开，仅在 ② 级触发（磁盘 miss / 显式 commit），不影响热路径。
