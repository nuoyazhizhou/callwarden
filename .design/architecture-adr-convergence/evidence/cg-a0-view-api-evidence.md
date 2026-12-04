# 交付证据：CG-A0 K-native 只读视图 API（path_id → blob_id → parse_id）

- 任务：T-1796380203323-fc9ffb78（[CG-A0] K-native 只读视图 API）
- 提交：b2d704b4a8dd368d13b5a59cb72e6ec6bed9970c
- 日期：2026-12-04
- 需求：REQ-ADR-14.2 / 14.3（spec=architecture-adr-convergence），来源规划 §5 A 组首卡
- 基线 HEAD：4307529（决策定稿）+ b0473ec（决策证据）

## 1. 交付物（白名单内，+401/-0）

| 文件 | 变更 |
| --- | --- |
| `rust_ext/src/daemon/graph_store/view_api.rs` | **新增** 399 行：`view_files()` + `ViewFileEntry` / `ParsedBlob` / `ViewApiError` + 5 个单测 |
| `rust_ext/src/daemon/graph_store/mod.rs` | +2 行：`pub mod view_api;` 与 `pub use view_api::{view_files, ParsedBlob, ViewApiError, ViewFileEntry};` |

无 schema 改动、无现有 RPC/handler 改动、无新表。

## 2. API 契约

```rust
pub fn view_files(
    store: &BlobStore,
    workspace_id: i64,
    base_snapshot_id: Option<i64>,
    scope_prefix: &str,
) -> Result<Vec<ViewFileEntry>, ViewApiError>

pub struct ViewFileEntry { rel_path: String, path_id: i64, blob_id: i64, parses: Vec<ParsedBlob> }
pub struct ParsedBlob    { parse_id: i64, language: String, status: String }
```

数据流：`workspace_view::files_of`（base snapshot ⊕ overlay，按 rel_path 升序）
→ `paths.rel_path`（全局唯一，`schema.rs:120-123`）批量反查 `path_id`
→ `blob_parses` 按 `blob_id` 批量取 parse 集合并按 `parse_id` 升序。
批量 `IN (...)` 按 `SQL_CHUNK = 500` 分块，规避 SQLite 变量上限。

## 3. 失败语义（fail-closed）

| 场景 | 行为 |
| --- | --- |
| `base_snapshot_id` 指向不存在的 snapshot | 透传 `files_of` 的 `E_WORKSPACE_VIEW_FAILED`（含"不存在"） |
| `scope_prefix` 非法（绝对路径 / 尾斜杠 / `..` / 反斜杠） | 透传 `E_WORKSPACE_VIEW_FAILED` |
| `paths` 反查缺失 `rel_path` | `E_VIEW_API_FAILED`（不静默丢条目） |
| 空集合 | 返回空 `Vec`，不报错 |

## 4. 验收执行

```
cargo test --no-default-features --features sqlite-bundled --lib graph_store::view_api
→ 5 passed; 0 failed（missing_snapshot_fails_closed / reports_non_ok_parse_status /
  base_snapshot_returns_path_id_and_parses / overlay_override_and_deletion / scope_prefix_boundary）

cargo test --no-default-features --features sqlite-bundled --lib graph_store
→ 91 passed; 0 failed（含 workspace_view / blob_store / scope_resolver / snapshot_* 回归）
```

覆盖卡内 4 类必测：① base snapshot 的 path/blob/parse 集合；② overlay 覆盖（blob 与
parse 均换新、`path_id` 稳定）与删除标记（条目消失）；③ snapshot 不存在 fail-closed；
④ `scope_prefix` 边界（`sub` 含 `sub/deep`、不含 `sub2`）。额外补 ⑤ 非 ok 解析状态
（`skipped_too_large`）透出，防止视图层隐藏失败事实。

## 5. 规模与回滚

- 新文件 399 行 < 规则 47 软阈值 800 行，无拆分需求；
- 回滚 = `git revert b2d704b`，纯新增模块，删除后无调用点残留（接线在 CG-A1/A2/A3）。
