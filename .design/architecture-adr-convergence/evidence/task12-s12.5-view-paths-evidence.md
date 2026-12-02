# T-1796110003660-39af7968 / step#4（S-1796110003703-3c405030）证据：视图层模块路径派生

- 任务：S3 graph.db schema 与 blob 层（tasks.md §12.5）
- 步骤：S-1796110003703-3c405030 — 由 (language, rel_path) 派生模块路径，
  不写入 blob 数据
- 合同要求：Requirement 6.5；依赖任务 12.4（已完成）

## 交付物

- `rust_ext/src/daemon/graph_store/view_paths.rs`（新增，step 白名单内）：
  - `derive_module_path(language, rel_path)`：**委托**
    `cas_merge::module_path_from_rel`（daemon 增量刷新契约，与 Python
    `_module_path_from_rel` 一致）——不在视图层复制第二套路径规则，防口径
    漂移（设计披露：委托而非重写）
  - `qualify_symbol(language, module_path, local_qualified_name)`：视图层
    限定名组合——rust 用 `::`、其他用 `.`；嵌套 local 名已带前缀去重不双拼；
    空 module_path / `(root)` 原样
  - `is_path_derived(language)`：B3 内容派生语言（Java/C#）判定——其
    package/namespace 来自字节（存于 local_qualified_name），视图层不重写
  - `derive_symbol_view_name`：便捷三参组合
  - 5 个单测，含 **Req 6.5 守卫测试**：blob 层 `local_qualified_name` 对同一
    字节恒为本地名（解析输入无路径，B1），同一 blob 在不同 rel_path 下由
    视图层派生出不同模块路径（`server.main` vs `api.main`）——路径信息只
    存在于视图层，不进 blob 数据
- 白名单外披露：`graph_store/mod.rs`（`pub mod view_paths` + re-export）

## 设计决策披露（交 Planner / 12.6+ 复核）

1. `derive_module_path` 委托 `module_path_from_rel` 保持唯一口径（新增规则
   只改 cas_merge.rs 一处）；视图层如需与 daemon 增量契约分叉，必须先修订
   契约本身。
2. 内容派生语言集合 = {java, csharp}（B3 明示的两种）；其余语言按路径派生。
3. 去重规则：local 名已以 `module_path+分隔符` 开头（含裸模块段+分隔符）时
   不双拼——防止 `server.server.handler`。
4. 纯函数无 DB 写入；视图名落库（symbols.qualified_name/module_path 列）归
   后续 merge/视图接线任务。

## 验收证据

- `cargo test --lib graph_store`：35 passed / 0 failed（blob_store 13 +
  schema 10 + gc 7 + view_paths 5）
- 全量 lib（test-threads=4）：**2612 passed / 1 failed / 1 ignored**（204s）
  ——唯一失败仍为既有外部归属基线 stepless adjudicator（非本步交付范围）
- 集成测试 20 个二进制：**120 passed / 0 failed**（含 CP-23 76.9s、
  migration_zero_loss 26.1s）
- rustfmt：view_paths.rs / mod.rs 通过
- 提交：见 commit ledger s12.5 条目

## 测试期望值修正记录

- 首跑 3 处期望值笔误（模块路径保留 basename：`src/server/main.py` →
  `server.main`；rust 全段 `::`：`lib::server::main`；mod.py 剥除 →
  `pkg`）——均属测试断言与 daemon 契约对齐，实现（委托）无缺陷。
