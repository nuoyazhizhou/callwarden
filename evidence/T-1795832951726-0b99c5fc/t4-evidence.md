# T4 证据清单 — REQ-RG-02 查询路径冷加载自愈（T-1795832951726-0b99c5fc）

日期：2026-11-29
执行者：callwarden-alm-executor-zhengdx（sess-executor-zhengdx-t1-20261128）

## 交付提交链

| step | commit | 内容 |
|------|--------|------|
| #0 | 70bff09 | get_store_or_load 冷加载自愈 + rebuild_locks per-ws 单飞互斥（C4） |
| #1 | 10aae41 | 8 处查询 handler 调用点切换 + open_query_connection 自愈 + 前置判据严格匹配（rowid 碰撞联调修复） |
| #2 | 26da8eb | 集成测试 3 个（AC-RG-02-2/02-6/失败不恶化）+ query.symbol/query.impact 两处驱逐自愈 |

## 测试结果（本机 Windows，CARGO_BUILD_JOBS=2）

| 命令 | 结果 |
|------|------|
| cargo test --lib test_cold_load_concurrent_single_flight | ok（161.60s） |
| cargo test --lib test_cold_load_build_failure_returns_snapshot_not_ready | ok（同上批次） |
| cargo test --lib self_heals_after_eviction | ok（332.49s） |
| cargo test --lib snapshot_not_ready -- --test-threads=1 | 11 passed / 0 failed（904.63s，含新增失败路径测试） |
| cargo test --bin cw-daemon | 11 passed / 0 failed（164.64s，T6/T2 回归锁无损） |

## AC 覆盖

- **AC-RG-02-2**（驱逐后查询自愈）：`test_query_symbol_self_heals_after_eviction`——
  临时库发布 → `evict_idle(Duration::ZERO)` 全量驱逐 → `query.symbol` 冷加载重建
  并返回与驱逐前一致的正确结果（signature=alpha()、calls_out target=a.beta）。
  覆盖取数路径：get_store handler 8 处 + open_query_connection 48 个 handler +
  query.symbol/query.impact 直连 manager 两处。
- **AC-RG-02-6**（并发单飞）：`test_cold_load_concurrent_single_flight`——
  两线程同时 miss 同一 ws → 均成功，且 cache meta generation=1（若重复 build
  会 alloc 到 generation=2）。单飞依赖 per-ws rebuild_locks + double-check。
- **失败不恶化**：`test_cold_load_build_failure_returns_snapshot_not_ready`——
  主库有匹配数据（严格判据过）但 symbols 表缺失 → build 失败仍返回
  snapshot_not_ready（现状错误码，可重试）。

## 关键设计决策

1. **严格匹配前置判据（无 fallback）**：client_view_root 必须在主库 workspaces
   表严格匹配且该 id 有非 archived file_instances 数据，才触发重建。
   原因（实测暴露）：in-memory registry ROWID 与真实主库 workspace_id 空间无关联，
   resolve_true_workspace_id 的 fallback rowid 会碰撞到真实库 rowid=1 的 91 万
   符号数据，导致「从未发布」被误判为可重建（还污染真实库 WAL）；同时打破既有
   15+ 个 snapshot_not_ready 测试语义。严格匹配后既有测试全绿。
2. **签名偏差**：契约 C4 原文 `&mut self`，实落 `&self`——SnapshotCache 全部 API
   为 &self（内部锁），&mut 会使全部 &self 查询 handler 无法调用，且无必要性。
3. **失败语义**：ACL 失败保持 workspace_forbidden、db path 失败保持
   codegraph_db_unconfigured（均原样传播）；仅构建/发布失败转 snapshot_not_ready。
4. **snapshot.stats 管理面不触发自愈**（保持「告知未发布」语义）。

## 偏差登记

1. **并行跑 snapshot_not_ready 组曾出现一次进程异常退出（0xffffffff）**：
   单线程重跑 11 passed / 0 failed（904.63s）稳定通过。根因未定位（疑与并行
   测试共享真实库 probe / 环境资源竞争有关）；建议 reviewer 关注并行稳定性。
2. **report 记账偏差（已修正）**：step#1 内容曾误 report 到 step#0 的 step ID
   （S-1795832951730-0bd3cc48），已向正确 step ID（S-1795832951730-0bd47a80）
   补报（req-ca479a067116）；step#0 本身 report（req-b38583c1073d）不受影响。
3. **query.symbol/query.impact 自愈属 step#1 调用的延伸**：AC-RG-02-2 点名
   query.symbol，这两处不经 get_store/open_query_connection，故在 step#2
   补切换（随 26da8eb 提交）。
