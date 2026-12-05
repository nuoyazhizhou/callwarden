# T-1796109792551-129f25d4 step#0（tasks.md 9.1）证据：图谱库访问降级层

- 任务：T-1796109792551-129f25d4（[ADR-S2] 阶段 2：双库运行语义）
- 步骤：S-1796109792563-13530c20（step#0 / 9.1）
- 目标文件：`rust_ext/src/daemon/governance_store/graph_access.rs`（新增，step 白名单）+ `governance_store/mod.rs`（接线声明，机械必要）
- Requirements：4.6（graph.db 只以整数值引用 repo 与 workspace，不声明外键）、4.7（不使用跨库事务）、4.8（图谱库缺失或打不开 → 图谱 RPC 返回 `graph_unavailable`，治理 RPC 保持可用）

## 交付内容

### GraphAccess 探测与门（Req 4.8）

- `GraphAccess::probe(path)`：`mode=ro` 探测（无副作用：不创建文件、不建
  schema）——文件不存在 → `Unavailable`（缺失）；文件存在但打不开/损坏 →
  `Unavailable`（带原因）；可打开 → `Available`。
  - 实现细节：可用性确认用 `SELECT COUNT(*) FROM sqlite_master`（读库文件
    头）——SQLite 惰性打开，常量查询（SELECT 1）不会触碰损坏文件的错误页，
    曾导致损坏文件被误判 Available，已修正并有测试固定。
- `require_graph()`：Unavailable → `E_GRAPH_UNAVAILABLE`（图谱 RPC 降级路径）；
  Available → 放行（调用方拿路径自行打开连接）。
- 治理 RPC **不经**本模块——不变量「治理操作正确性不依赖图谱库存在」由
  `test_governance_side_unaffected_when_graph_unavailable` 固定。

### 无跨库事务（Req 4.7）

本模块不提供任何跨连接事务 API；`test_no_cross_db_transaction_governance_commit_stands`
固定：治理连接 `BEGIN IMMEDIATE ... COMMIT` 独立提交，图谱侧连接指向坏文件
不影响治理事务结果。

### 图谱库禁外键守卫（Req 4.6）

`ensure_no_governance_foreign_keys(graph_conn)`：扫描图谱库 `sqlite_master`
DDL，凡 `REFERENCES` 指向治理表即 `E_GRAPH_FK_FORBIDDEN` fail-closed。禁止
目标 = 聚合 `LAYER_G_*` 八组静态常量 + 迁移身份特判 `authority_meta`——
K/H 层表阶段 3 后与图谱同库（graph.db），同库外键合法，不在禁止目标内。
阶段 3 建表（任务 12.1）后调用本守卫。

## 测试

`cargo test --lib daemon::governance_store` 13/13 全绿（新增 6）：
- `test_missing_graph_reports_unavailable`：缺失 → `E_GRAPH_UNAVAILABLE`；
- `test_empty_graph_file_available`：0 字节合法空库 → `Available`；
- `test_corrupt_graph_reports_unavailable`：垃圾字节 → `Unavailable`；
- `test_governance_side_unaffected_when_graph_unavailable`：图谱缺失时治理库
  读写独立可用；
- `test_no_cross_db_transaction_governance_commit_stands`：治理事务独立提交；
- `test_ensure_no_governance_foreign_keys`：`REFERENCES workspaces` 拒绝 /
  整数值引用放行。

## 说明

- 图谱 schema 本身归阶段 3（tasks.md 12.1 `graph_store/schema.rs`）；本模块
  只定义访问降级语义与 DDL 守卫，不建表。
- `LAYER_G_*` 静态清单聚合为禁止目标来源（而非从图谱库 sqlite_master 动态
  读）——图谱库中不存在治理表，动态读取会得到空集合使守卫失效。
