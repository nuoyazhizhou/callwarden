# 任务 15.2 交付证据：K 层影响半径（name_only 默认排除）

- 任务：T-1796110370698-aedb3f24（[ADR-S3] 阶段 3：跨仓库调用解析）
- 步骤：S-1796110370720-f3f0a56e（15.2 impact.rs）
- 提交：61e8628（feat(daemon): K 层影响半径 + 跨仓库解析集成测试）
- 日期：2026-12-03
- 需求：Req 8.3、U-09；设计：design.md §6.5、§12 U-09；tasks.md L458-461

## 交付物

- `rust_ext/src/daemon/impact.rs`（新增，白名单内）
- `rust_ext/src/daemon/mod.rs`（接线 `pub mod impact;`，白名单外，result 披露）

## 实现内容

1. **公开 API**：`blast_radius(conn, scope_id, source_hash, max_depth, include_name_only)
   -> Result<BlastRadiusReport, ImpactError>`；
2. **默认排除 name_only**（Req 8.3）：confidence 过滤默认 `IN ('exact',
   'import_resolved')`；`include_name_only=true` 时加入 `'name_only'`；
3. **多层 BFS**：`VecDeque` frontier + `visited` 去重，逐层展开；
   `resolved_edges` JOIN `blob_symbols`（caller_parse_id + caller_local_id）取上游
   符号 hash，DISTINCT 去重；
4. **输出形状对齐 Python**（`db/db_impact.py` blast_radius）：
   `BlastRadiusReport { source_hash, depth, layers, total_impacted }`，
   `layers` 为 `ImpactLayer { depth, symbols }`，layer 0 含源符号自身，
   `total_impacted` 含源；
5. **源符号不存在**：返回空结构（layer 0 为空、total_impacted=0），与 Python 行为一致；
6. **scope 边界**：所有边查询限定 `re.scope_id = ?1`，不跨 scope 污染；
7. 错误码：`E_IMPACT_FAILED`（数据库错误），稳定错误码 + 人类可读消息。

## 语义边界披露

- 本模块只实现 K 层（graph.db `resolved_edges`）影响半径计算；RPC 接线属任务
  26828ea0（tasks.md 16.x），本步骤不涉及 transport 层；
- `name_only` 含两类：无 import 证据的同名匹配 + external 兜底（15.1 语义），
  默认均不参与影响半径；
- BFS 逐层排序保证输出确定性（同层符号按 hash 排序）。

## 验收

- `cargo test -p callwarden-core --lib daemon::impact`：5/5 passed, 0 failed；
- `cargo test -p callwarden-core --test scope_resolver_integration`：3/3 passed
  （含 name_only 默认排除/开启的端到端断言）；
- `rustfmt` 通过。

## 测试覆盖（5 例）

默认排除 name_only（include_name_only=false 时 name_only 上游不计入）、
include_name_only=true 纳入、多层 BFS（2 层链式传播）、max_depth=0 只含源、
未知源符号返回空结构、scope 边界（其他 scope 的同名边不污染）。
