# T-1796109792551-129f25d4 step#1（tasks.md 9.2）证据：别名与 tombstone 解析及来源标记

- 任务：T-1796109792551-129f25d4（[ADR-S2] 阶段 2：双库运行语义）
- 步骤：S-1796109792563-1355573c（step#1 / 9.2）
- 目标文件：`rust_ext/src/daemon/governance_store/resolve.rs`（新增，step 白名单）+ `governance_store/mod.rs`（接线声明，机械必要）
- Requirements：4.12（治理行引用的 symbol_hash 在图谱中不存在时仍返回治理行不报错）、17.8（绑定到 test_residue tombstone 的治理行返回时标记来源）

## 交付内容

### resolve_workspace（别名/tombstone → 存活 view）

- `kind != 'tombstone'`（active/archived view）→ `ResolveStatus::Live`；
- tombstone 带 `alias_of` → 沿链解析（≤32 层；环或超深 →
  `E_RESOLVE_ALIAS_CYCLE` fail-closed）→ `AliasResolved`（resolved_id=存活
  view id）；
- 终局 tombstone（无 alias_of）→ `Tombstoned{reason}`，reason 取自
  `workspace_aliases`（workspaces 无 reason 列；8.4 应用时终局 tombstone 的
  reason 唯一落点即该表，`WHERE workspace_id = ? LIMIT 1`）；
- 请求 id 或链上目标不存在 → `Missing`（非错误，治理行照常返回）。

### 来源标记（Req 17.8）

`ResolvedWorkspace.source_marker`：仅当终点 reason == `test_residue` 时为
`Some("test_residue")`，其余 reason（path_missing/path_alias/nested_scope 等）
为 None。治理查询按 `resolved_id` 归并到 view 并随行携带 status + source_marker。

### check_symbol_refs（Req 4.12）

- 图谱门不可用（`E_GRAPH_UNAVAILABLE` 路径）/图谱连接打开失败 → 全部
  `present=false`，**不报错**（4.12 与 4.8 协同：治理行照常返回）；
- 图谱可用但 symbol 表不存在（阶段 3 前 schema 未建）→ 全部缺失；
- 表存在 → 按 `symbol_hash` 列计数判存；返回顺序与输入一致。

## 测试

`cargo test --lib daemon::governance_store` 17/17 全绿（新增 4）：
- `test_resolve_live_alias_chain_tombstone_missing`：Live（含 archived）/
  别名解析/链解析 ws3→ws2→ws1/终局 test_residue 标记/终局 path_missing 不标记/
  缺行 Missing 非错误；
- `test_resolve_alias_cycle_fail_closed`：ws10↔ws11 环 →
  `E_RESOLVE_ALIAS_CYCLE`；
- `test_check_symbol_refs_missing_from_graph_no_error`：图谱门不可用全部缺失
  不报错；
- `test_check_symbol_refs_with_graph_fixture`：表存在时存在/缺失区分 + 表不存在
  时全部缺失。
