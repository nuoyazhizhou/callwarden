# 13.4 workspace_view.rs 证据（T-1796110066832-ef0e7350 / step#3）

## 交付物

- `rust_ext/src/daemon/graph_store/workspace_view.rs`（新增）：`files_of(store, workspace_id, base_snapshot_id, scope_prefix)`
  - Req 10.4 / 5.4-AC4：Scoped_View 不拥有 Snapshot、Overlay、Blob——纯只读
    （不写任何表），文件集 = 父 checkout 文件集在 `scope_prefix` 下的子集
  - Req 5.4：scope_prefix 为 POSIX 相对子目录前缀、无尾斜杠、空串为整仓；
    非法前缀（`/`、`\`、尾斜杠、`.`/`..`/空段）报 `E_WORKSPACE_VIEW_FAILED`
  - 合并语义：base snapshot 条目 → BTreeMap；overlay 行覆盖同名路径，
    `blob_id=NULL`（删除标记）把路径移除；输出按 rel_path 升序
  - fail-closed：`base_snapshot_id=Some(id)` 指向不存在的 snapshot 报错，
    不静默当空集
  - scope 边界：目录前缀语义——`sub` 匹配 `sub/lib.rs`，不匹配 `sub2/other.rs`
    与裸文件 `sub`
- `rust_ext/src/daemon/graph_store/mod.rs`：注册 `workspace_view` 模块导出
  （`files_of` / `WorkspaceFile` / `WorkspaceViewError`）

## 决策披露（交 13.5 / Planner 复核）

1. **workspace 行不在本模块解析**：`workspaces` 表属治理库（Layer_G），graph.db
   无此表；本模块只收 `(workspace_id, base_snapshot_id, scope_prefix)` 三元组。
   scoped_view → 父 checkout workspace 的解析（找同 repo 的 `kind=checkout` 行）
   归 13.5/14.1 接线。
2. **scope_prefix 边界语义**：按目录前缀匹配（design §5.1 定义其为「子目录
   前缀」）。
3. **删除标记语义**：overlay `blob_id=NULL` 在合并中表现为路径移除。
4. **base 为空语义**：`None` 表示未索引（文件集只含 overlay）；`Some` 指向
   不存在 snapshot 报错。

## 验收

```
cargo test ... --lib graph_store::workspace_view -- --test-threads=4
→ test result: ok. 6 passed; 0 failed (5.62s)

cargo test ... --lib graph_store -- --test-threads=4
→ test result: ok. 69 passed; 0 failed (16.95s)  [41 + 8 git + 6 plain + 8 overlay + 6 view]
```

6 测试覆盖：overlay 覆盖 base（main.rs blob 变化、sub/lib.rs 不变）、overlay
删除标记隐藏 base 文件、scope_prefix 过滤（含 sub2 边界与空前缀整仓）、无 base
snapshot 仅 overlay、不存在的 snapshot 报错、非法 scope_prefix 六种形态拒绝。

## 提交

见 commit ledger `T-1796110066832-ef0e7350:s13.4`。
