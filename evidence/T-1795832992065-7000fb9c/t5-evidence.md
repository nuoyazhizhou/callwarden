# T5 证据清单 — REQ-RG-02 resource tick Normal 路径驱逐（T-1795832992065-7000fb9c）

日期：2026-11-29
执行者：callwarden-alm-executor-zhengdx

## 交付提交链

| step | commit | 内容 |
|------|--------|------|
| #0 | 17e8fb3 | cw_daemon.rs resource tick 300 tick 分支 + Normal 路径（evict_idle + 字节预算驱逐）+ 日志纯函数 + unix/windows 双副本同步接线 |
| #1 | e6a5f5f | 平台无关 mod resource_tick_tests：AC-RG-02-1 / 02-4 集成测试 |

## 测试结果（本机 Windows，CARGO_BUILD_JOBS=2）

| 命令 | 结果 |
|------|------|
| cargo check --bin cw-daemon | 零错误 |
| cargo test --bin cw-daemon resource_tick_tests | 2 passed / 0 failed（0.32s） |
| cargo test --bin cw-daemon | 13 passed / 0 failed（93.52s，T6/T2/T4 相关既有 11 测试零回归） |

## AC 覆盖

- **AC-RG-02-1**（空闲驱逐）：`ac_rg_02_1_idle_eviction_shrinks_cache_with_log`——
  cache 注册 ws → sleep 5ms → `run_resource_tick_normal` 以 idle_secs=0 执行 →
  cache.len() 从 1→0，idle_evicted=[ws-idle]，日志纯函数输出含
  「evict_idle 驱逐 1 个 workspace」+ ws + idle_secs=0。生产路径 idle_evict_secs
  来自 T2 的 ResourceConfig（默认 1800s，档位映射可覆盖）。
- **AC-RG-02-4**（字节预算驱逐）：`ac_rg_02_4_budget_eviction_oldest_first_until_under_budget`
  ——两个同尺寸 store（各 1 符号，独立临时 db）先后发布（get_or_create 的 touch
  保证访问序 ws-old 在前）→ 预算设为单 store+1 → tick 后按访问序只驱逐最旧
  ws-old，bytes_before=两 store 之和、bytes_after=单 store ≤ 预算；日志含
  「字节预算超支」+ 驱逐 ws。
- **联动 T4**：驱逐后查询自愈由 T4 的 `test_query_symbol_self_heals_after_eviction`
  覆盖（发布→evict_idle→query.symbol 正确返回），本单测试聚焦 tick 侧驱逐行为，
  不重复构造查询 handler。

## scope 冻结声明（C6 是 T5+T8 合并图）

- ✅ **本单实现**（C6 第 3 条 Normal 路径）：`evict_idle(idle_evict_secs)` 直接复用
  T3 API（锁序已由 T3 整改单修复，本单不重新实现驱逐逻辑）；`approx_bytes >
  cache_max_bytes` 时按 SnapshotCache 访问序（`list_workspaces` 最旧在前）逐个
  `evict` 至低于预算（复用 T1 evict API，Arc 语义保护 in-flight 查询，
  AC-RG-02-5）；驱逐日志（ws / idle_secs / 估算字节前后）。
- ❌ **T8 范围，本单留接口位不实现**：`current_rss_bytes()` RSS 采样、
  `MemoryGovernor.tick()`、EnterPressure/StayInPressure/ExitPressure 状态动作、
  build gate（`memory_gate_open`）、worker override 置位/清除。本单代码对该等
  符号**零前向引用**（grep 可核验），`run_resource_tick_normal` 的签名预留
  ResourceConfig 入参供 T8 扩展 pressure 分支。
- 300 tick = 30s 计数分支照证书巡检（21,600,000 tick / 6h）同款模式；
  unix/windows 双 serve 主循环逐处同步（初始化/递增/比较/调用/日志各 2 份）。

## 偏差登记

1. 日志断言采用纯函数 `format_resource_tick_log` 同源断言（照 T6）——
   eprintln fd 捕获跨平台不可行；生产路径实际 eprintln 的正是同一函数输出。
2. Windows 分支 `shared_snapshot_cache` 被 state_factory move，故在 move 前克隆
   `tick_snapshot_cache` 供主循环使用；unix 分支同样克隆以保持双副本逐字一致。
3. 字节预算驱逐按访问序逐个 `evict`——若同时有 in-flight 查询，Arc 语义保证
   查询仍可读（T3 已测 AC-RG-02-5）；本单只调用不改动 evict 内部锁序。
