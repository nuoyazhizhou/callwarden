# F2 整改证据（T-1795744094146-4722555c）

- 关联卡：T-1795744094146-4722555c（parent=T-1795507699058-41d9fcbc Step 3）
- finding：F2 🔴 BLOCKER host 级防双实例守卫实际不可用，双 daemon bypass 未消除
- executor：executor-roofix-alm01 / sess-executor-roofix-alm01-20261125
- 依赖：F1（T-1795744093604-26d3cb28）已闭环（3/3 done、review_pending）

## 三步改动与提交

1. step#0 `daemon_autostart.py:spawn_http_daemon` — commit 12315a2（+7 注释）。
   评估结论：F1 修复后代码已自然满足，无逻辑改动。所有活跃 daemon 拉起路径
   （mcp_server:93 / cli:639 / daemon_client:1941）汇聚 spawn_http_daemon，
   其内部 :553-567 用 acquire_host_daemon_mutex() 的 host 级锁串行化
   「判活→bind→Popen→注册→health」全临界区，finally 释放，是唯一权威守卫。
   legacy _start_daemon_platform 裸 Popen(:317) 经追踪无调用方（死代码）。
2. step#1 `daemon_client.py:call_with_autostart` — commit 4fed720（+19/-1 注释/文档）。
   两处 endpoint 级 DaemonMutex(:511/:1942) 显式标注为非权威请求期去重锁；
   docstring 补双锁职责：唯一权威是 spawn 内 host 锁，不存在两套锁各自放行
   第二个 daemon 的路径。保留 endpoint 锁仅为同 endpoint 并发去重，不产生绕行。
3. step#2 `tests/test_host_process_registry.py:concurrent_spawn` — commit 0a693d5（+82）。
   test_concurrent_spawn_two_endpoints_only_one_daemon：两线程模拟两会话不同
   endpoint，barrier 同步、关闭 cooldown、不 mock 真实 host 锁，只 mock
   Popen/注册表/health；断言 Popen 恰好 1 次。

## 实证

- host 锁真实互斥：5 线程竞争 acquire_host_daemon_mutex，winners=1/5。
- 并发负向测试：真实锁 → Popen 1 次；host 锁被 mock 失效 → Popen 2 次
  （证明测试有判别力，非假阳性）。
- 全量回归：55 passed / 9 skipped（基线 54 + 新增 1，零破坏）。
- 各步编译 OK。

## check items

- F1 后 spawn 内 host 锁为唯一权威守卫、临界区真实生效：满足（step#0）。
- endpoint 锁标注非权威、spawn 前统一走 host 锁、无两套锁各自放行：满足（step#1）。
- 并发负向测试（两会话不同 endpoint 仅一个 daemon 启动，不 mock 锁）：满足（step#2）。
