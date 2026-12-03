# 任务 15.1 交付证据：跨仓库调用解析器 ScopeResolver

- 任务：T-1796110370698-aedb3f24（[ADR-S3] 阶段 3：跨仓库调用解析）
- 步骤：S-1796110370719-b01aa334（15.1 实现 ScopeResolver）
- 提交：28adc3b8b488619c168056f03c4bc8a476bdbd31
- 日期：2026-12-03
- 需求：Req 8.1/8.2/8.4/8.5/8.6；设计：design.md §6.5（两步解析）、§12 U-09

## 交付物

- `rust_ext/src/daemon/graph_store/scope_resolver.rs`（新增，白名单内）
- `rust_ext/src/daemon/graph_store/mod.rs`（接线 `pub mod scope_resolver;` + pub use 导出，白名单外，result 披露）

## 实现内容

1. **两步解析算法**（design §6.5）：
   - 第一步 `build_member_index`：按成员 snapshot 循环，载入 `snapshot_entries` →
     `blob_parses`（仅 `status='ok'`）→ `blob_symbols` / `blob_imports`，
     构建 `MemberIndex`（同名符号索引 / 文件路径后缀索引 / parse 级符号与 import 表）；
   - 第二步 `resolve_scope` / `resolve_scope_members`：逐成员逐 parse 取
     `blob_raw_calls` 调用点，按查找顺序解析后写入 `resolved_edges`。
2. **查找顺序**（design §6.5 L1101）：同文件命中 → `exact`；import 规范化后按路径后缀
   命中目标 parse 的符号 → `import_resolved`（本/跨成员均可）；同名同成员 / 跨成员
   同名 → `name_only`；无任何命中 → `external_symbols` 兜底（`callee_external_text` 落值，
   `confidence='name_only'`，与 U-09 一致：默认不参与影响半径）。
3. **import 匹配语义**（design §6.5 L1116）：跨 repo 匹配依据是 import；`normalize_import`
   将 `::` → `/`、去 `./` 前缀、ASCII 小写，与 `path_suffix_keys`（路径 `/` 分段后缀）
   匹配，兼容 `fw/hal/uart.h` ← `hal/uart.h` 与 `src/util.rs` ← `util.rs`。
4. **scope 生命周期**（design §6.5 L1118）：
   - `compute_scope_key(entity, members)` = `{entity}:{sha256(entity + 排序去重成员)}`，
     成员顺序无关、确定性；
   - `open_scope`：同 key 复用（`created=false`）；新 key 创建时按 entity 前缀
     （`substr(scope_key,1,length(?1))=?1`）把同 entity 旧 scope 置 `stale`；
   - `mark_scope_stale`：失效触发时可单独置 stale（Req 8.6），不参与影响半径；
   - 增量重算：`resolve_scope_members(scope_id, members)` 事务内先 DELETE 指定成员的
     旧边再重算，未变化成员的边保留（Req 8.2 增量条件）；完成后 `status='ready'`。
5. **零外键**（Req 8.4）：全部以值引用（scope_id / snapshot_id / parse_id / path_id /
   symbol_hash），无任何 FOREIGN KEY 声明。
6. **顶层调用编码**：`blob_raw_calls.caller_local_id` NULL（顶层调用）在
   `resolved_edges.caller_local_id`（NOT NULL）中以 `0` 编码（schema.rs 披露项）。
7. 错误码：`E_SCOPE_RESOLVE_FAILED` / `E_SCOPE_NOT_FOUND` / `E_SCOPE_INVALID`；
   非法 kind / 空 members / 成员不属于 scope 一律 fail-closed。

## 语义边界披露

- `exact` 不要求 import 证据（同文件命中即 exact）；`import_resolved` 以 import 命中为
  唯一途径；external 兜底记 `name_only`——confidence 三值映射在实现层固化，交 15.2/15.3
  与 Reviewer 复核；
- 跨成员同名匹配（无 import 证据）记 `name_only`，默认不参与影响半径（U-09）；
- 解析仅消费 K 层已落库数据，不做 tree-sitter 实时解析；失败 parse（status != 'ok'）
  的调用点不参与解析；
- `ResolveReport` 返回 `edges_written` / `members_resolved` 供增量调用方审计。

## 验收

- `cargo test -p callwarden-core --lib graph_store::scope_resolver`：10/10 passed, 0 failed；
- `rustfmt` 通过（scope_resolver.rs + mod.rs 均已格式化）；
- 全量 lib 测试无回归（本轮仅跑定向子集，编译单元整体通过）。

## 测试覆盖（10 例）

scope_key 确定性与顺序无关、open_scope 复用 + 同 entity 旧 scope 置 stale +
其他 entity 不受影响 + 空 members 拒绝、mark_scope_stale、同文件 exact、
import_resolved（同成员 / 跨成员 import 命中）、name_only（同成员 / 跨成员同名）、
external 兜底、顶层调用 caller_local_id=0 编码、增量只重算指定成员（未变化成员边保留）、
不存在 scope 读成员/解析 fail-closed。
