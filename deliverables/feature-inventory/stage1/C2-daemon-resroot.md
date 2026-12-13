# Stage1 提取：C2-daemon-resroot

处理文件数：9

## 已处理文件

- .design/daemon-resource-governance/requirements-brief.md
- .design/daemon-resource-governance/mindmap.md
- .design/daemon-resource-governance/flowchart.md
- .design/daemon-resource-governance/contracts.md
- .design/daemon-resource-governance/ac-map.md
- .design/daemon-resource-governance/symbol-anchor.md
- .design/daemon-resource-governance/task-map.md
- .design/daemon-resource-governance/test-plan.md
- .design/daemon-resource-governance/phase6-traceability-matrix.md

## 功能点

| 功能点 | 状态 | 来源文档 | 备注/证据 |
|---|---|---|---|
| REQ-RG-01 环境侦测自适应配置（detect_host_profile 侦测 RAM/核数/磁盘 → apply_profile 档位映射 → daemon.toml `[resources]` write-once 原子写回，显式覆盖优先、损坏容错回退） | 已实现 | requirements-brief.md；mindmap.md；flowchart.md（F1）；contracts.md（C1.1–C1.5）；ac-map.md；symbol-anchor.md（A5/A6/A7）；task-map.md；test-plan.md；phase6-traceability-matrix.md §2 | T1/T2 两单 closed/completed、verdict pass；AC-RG-01-1~5 全 PASS。O1 映射表数值为 assumption（可运行期调优）；O2 磁盘 IOCTL fail-soft→Unknown 按 SSD |
| REQ-RG-02 workspace 级局部性缓存（SnapshotCache 真 LRU 修正（原为 FIFO）、last_access 跟踪、空闲 30min 驱逐、cache_max_bytes 字节预算驱逐、in-flight Guard 驱逐安全） | 已实现 | requirements-brief.md；mindmap.md；flowchart.md（F3）；contracts.md（C2）；ac-map.md；symbol-anchor.md（A1）；task-map.md；test-plan.md；phase6-traceability-matrix.md §2/§4.1 | T3 + T3-R 整改单（evict_idle 锁序 AB-BA 死锁与 TOCTOU）均 closed；AC-RG-02-1/3/4/5 PASS |
| 查询路径冷加载自愈 get_store_or_load（cache miss → 单飞 → build_and_publish_blocking 重建，失败保留 snapshot_not_ready 语义） | 已实现 | requirements-brief.md（REQ-RG-02 配套）；flowchart.md（F2）；contracts.md（C4）；symbol-anchor.md（A4）；ac-map.md；task-map.md；test-plan.md；phase6-traceability-matrix.md §2 | T4 closed；AC-RG-02-2（驱逐后自愈）/02-6（并发单飞）PASS；snapshot_state.rs 20+ 调用点切换 |
| REQ-RG-03 启动加载路径盘点（证据文档 + 0-pending 不构建 snapshot 回归锁 + 启动逐 workspace built/reused/skipped 日志） | 已实现 | requirements-brief.md；mindmap.md；flowchart.md（F1）；contracts.md（C6）；symbol-anchor.md（A12）；ac-map.md；task-map.md；test-plan.md；phase6-traceability-matrix.md §2 | T6 closed；AC-RG-03-1/2 自动化 PASS，AC-RG-03-3 人工审阅 PASS（evidence/startup-load-inventory.md）；结论：启动无全量加载点 |
| REQ-RG-04 build 线程低优先级（cw-build-graph 与解析 worker 线程入口 set_build_thread_priority_low：Windows SetThreadPriority BELOW_NORMAL / Unix settid nice，fail-soft 返 false+WARN） | 已实现 | requirements-brief.md；flowchart.md（F5）；contracts.md（C1.7、C5）；symbol-anchor.md（A10）；ac-map.md；task-map.md；test-plan.md；phase6-traceability-matrix.md §2 | T7 closed；AC-RG-04-1/2 PASS；红线核验：进程级 SetPriorityClass 0 实际调用；Linux nice 分支未实机验证（链后候选）；IO 低优先级 v1 明确排除（O5，Windows 无公开 API，靠 channel_depth 背压） |
| REQ-RG-05 内存软限（current_rss_bytes 跨平台采样 + MemoryGovernor 迟滞状态机（连续 2 次进/-10% 出）+ build_memory_pressure gate 拒新 build + 驱逐联动 + worker 降档（下限 1，下一轮生效）+ health/status RPC 暴露 resources 四字段） | 已实现 | requirements-brief.md；flowchart.md（F4）；contracts.md（C1.6、C1.8、C5、C6）；symbol-anchor.md（A8/A11/A14）；ac-map.md；task-map.md；test-plan.md；phase6-traceability-matrix.md §2/§4.2 | T8 + T8-R 整改单均 closed、loop=2 PASS；AC-RG-05-1~5 PASS；不用 Job Object 红线 0 调用；RSS 真实驱动 EnterPressure E2E 未做（链后候选） |
| build worker 数四层优先级裁决：P1 `[build]` 显式 > P2 `[resources]` 显式 > P3 档位 > P4 默认 4，叠加 MemoryGovernor 运行时 override（T7 adjacent gap → T8 承接） | 已实现 | task-map.md（adjacent gap 承接登记）；phase6-traceability-matrix.md §2 跨单必答项 | resolve_parse_threads 纯函数 + compute_n_workers 接线落地（fs_handlers.rs），5 条验收要点全覆盖；override 仅内存、退出 Pressure 清除、不写回 daemon.toml |
| evictions_total 全量口径（Normal idle+budget 驱逐与 Pressure 驱逐累加同一 AtomicU64） | 已实现 | task-map.md（T8 整改回路 🟡4）；phase6-traceability-matrix.md §4.2/§9 | T8-R step#3①（1d279d9）落地；主理人裁决全量口径；跨进程聚合为链后候选 |
| T3 整改回路：SnapshotCache::evict_idle 锁序 AB-BA 死锁修复（方案 b：只持 last_access 单锁）+ TOCTOU 重验（写锁内重验空闲超限）+ 双线程并发冒烟测试 | 已实现（整改闭环） | task-map.md（T3 整改回路追加节）；phase6-traceability-matrix.md §4.1/§9 | 整改单 T-1795860336241-ffddc8e8（4 steps），loop=2 PASS（V-87bc5ac78c8432f50c9d3384），两单同关 |
| T8 整改回路：build_memory_pressure gate 集成测试断言（err.code + flights 未登记 + 复位放行）+ dispatch("health") 层四字段断言 + 降档/恢复显式数值断言 + 注释/cfg/日志二次采样顺带修 | 已实现（整改闭环） | task-map.md（T8 整改回路追加节）；phase6-traceability-matrix.md §4.2/§9 | 整改单 T-1795933493343-36f731cc（5 steps），loop=2 PASS（V-99368022aa2d2580ee0891ff）；💭8 同步路径无 gate 裁决不修仅登记 |
| SnapshotManager.history 旧 generation 自动 GC | 未开发（v1 明确排除，留待 Phase 2） | requirements-brief.md（§2.1、§5 O6）；contracts.md（§2.4 O6）；symbol-anchor.md（A2 备注） | 现状仅 gc.snapshots RPC 手动清理，无自动截断；v1 只驱逐 current |
| SIGHUP 首启误报修正 | 未开发（链后候选，待排期） | phase6-traceability-matrix.md §5/§8-1 | T2 评审 🟡#1 finding，未修，登记挂起 |
| approximate_bytes ±20% 真实大库精度实测 | 未开发（链后候选，待排期） | phase6-traceability-matrix.md §5/§8-2；test-plan.md（覆盖缺口） | T5 评审 suggestion；当前校准基于中小库（O3） |
| Linux 平台编译与运行验证（current_rss_bytes /proc 分支、setpriority Linux 分支） | 未开发（链后候选，待排期） | phase6-traceability-matrix.md §8-3；test-plan.md（平台覆盖缺口，AC-RG-04-1/05-5） | Windows 已实测；Linux 侧属「未测」非「测了没过」 |
| handle_build_graph_sync 同步路径补 gate | 未开发（评审裁决不修，仅登记） | phase6-traceability-matrix.md §5/§8-4；task-map.md（T8 整改 💭8） | 无生产调用方（CLI 直连/测试用）；若未来 CLI 直连需软限另行立单 |
| RSS 真实驱动 EnterPressure 端到端集成测试 | 未开发（链后候选，待排期） | phase6-traceability-matrix.md §8-5 | 进程内存不可控，当前以「直接 tick governor + 同源 gate/override 置位断言」替代，状态机与 gate 链路有回归锁 |
| evictions_total 跨进程聚合 | 未开发（链后候选，待排期） | phase6-traceability-matrix.md §8-6 | 现为进程内 AtomicU64，重启归零；定位为观测面而非审计口径 |
| （设计可视化，无独立功能点） | - | mindmap.md | R1 结构脑图，5 个 REQ 的可视化呈现，无新增独立功能 |
| （设计流程图，无独立功能点） | - | flowchart.md | R1 含异常分支流程图（F1–F5），内容归属 REQ-RG-01~05，无新增独立功能 |
| （验收映射记录，无独立功能点） | - | ac-map.md | 21 条 AC 验收地图（REQ↔AC↔任务），验证对象为 5 个 REQ，无新增独立功能 |
| （符号锚定分析，无独立功能点） | - | symbol-anchor.md | R2 逐元素 reuse/extend/new 判定与对 R0 设计的 3 条反馈，无新增独立功能 |
| （执行/验证记录，无独立功能点） | - | test-plan.md | 21 条 AC 执行选集映射：20 条自动化全 PASS（六条件）+ 1 条人工审阅 PASS；6 项覆盖缺口如实登记 |
| （执行/验证记录，无独立功能点） | - | task-map.md | REQ↔卡片↔task_id 唯一映射表 + 建单回执；10 单（8 主链 + 2 整改）全部 closed/completed；另含 adjacent gap 承接与整改回路记录（已在上表列功能点） |
| （执行/验证记录，无独立功能点） | - | phase6-traceability-matrix.md | Phase 6 收口追溯矩阵：10 单全 closed、33 steps 全 done、10 verdict 全 pass、21 AC 全覆盖；含 6 项链后候选与 8 项断链偏差登记（已在上表列功能点） |

## 状态分布小结

- 已实现：10 项（5 个 REQ 主功能 + worker 四层优先级裁决 + evictions_total 全量口径 + 2 条整改回路闭环）
- 未开发：7 项（history 自动 GC 留待 Phase 2；6 项链后候选：SIGHUP 首启误报、approximate_bytes 大库精度、Linux 平台验证、同步路径 gate（裁决不修）、RSS E2E、evictions_total 跨进程聚合）
- 部分实现 / 废弃 / 待核验：0 项
- 无独立功能点记录行：7 份（mindmap、flowchart、ac-map、symbol-anchor、test-plan、task-map、phase6-traceability-matrix）

## 值得注意的发现

1. 该 feature 全链已于 2026-11-30 收口：8 单主链 + 2 整改单全部 `closed/completed`，10 条 verdict 全 pass，21 条 AC 全 PASS（含 2 条 BLOCKED→整改→loop=2 PASS 回路）。
2. 文档内部证据一致且充分：task-map.md Phase 6 收口节与 phase6-traceability-matrix.md 互相印证，含逐 AC 测试名、文件行号与提交链，状态判定置信度高。
3. 全部「未开发」项均为登记在案的链后候选/范围排除（非 REQ 交付缺口），其中 Linux 平台验证与 approximate_bytes 大库精度两项同时出现在 test-plan.md 覆盖缺口登记中，后续排期可合并考虑。
4. 需求简报中 O1（映射表数值）与 O2（磁盘侦测 fail-soft）仍为 assumption 状态，属可运行期调优项，不影响「已实现」判定。
