# Stage1 提取：C2-daemon-resevidence

处理文件数：23

## 已处理文件

- .design/daemon-resource-governance/evidence/AC-RG-01-1.md
- .design/daemon-resource-governance/evidence/AC-RG-01-2.md
- .design/daemon-resource-governance/evidence/AC-RG-01-3.md
- .design/daemon-resource-governance/evidence/AC-RG-01-4.md
- .design/daemon-resource-governance/evidence/AC-RG-01-5.md
- .design/daemon-resource-governance/evidence/AC-RG-02-1.md
- .design/daemon-resource-governance/evidence/AC-RG-02-2.md
- .design/daemon-resource-governance/evidence/AC-RG-02-3.md
- .design/daemon-resource-governance/evidence/AC-RG-02-4.md
- .design/daemon-resource-governance/evidence/AC-RG-02-5.md
- .design/daemon-resource-governance/evidence/AC-RG-02-6.md
- .design/daemon-resource-governance/evidence/AC-RG-03-1.md
- .design/daemon-resource-governance/evidence/AC-RG-03-2.md
- .design/daemon-resource-governance/evidence/AC-RG-03-3.md
- .design/daemon-resource-governance/evidence/AC-RG-04-1.md
- .design/daemon-resource-governance/evidence/AC-RG-04-2.md
- .design/daemon-resource-governance/evidence/AC-RG-05-1.md
- .design/daemon-resource-governance/evidence/AC-RG-05-2.md
- .design/daemon-resource-governance/evidence/AC-RG-05-3.md
- .design/daemon-resource-governance/evidence/AC-RG-05-4.md
- .design/daemon-resource-governance/evidence/AC-RG-05-5.md
- .design/daemon-resource-governance/evidence/startup-load-inventory.md
- .design/daemon-resource-governance/evidence/o3-approximate-bytes-calibration.md

## 功能点

| 功能点 | 状态 | 来源文档 | 备注/证据 |
|---|---|---|---|
| REQ-RG-01 资源档位首次落盘：16GB 档机器首次启动 daemon.toml 自动写入 [resources] 段（cache_max_bytes=536870912、build_parse_threads=2） | 已实现 | .design/daemon-resource-governance/evidence/AC-RG-01-1.md | 判定 PASS；三层测试（纯侦测 + 真实 daemon.toml 读写 + 跨区段独立）；run_revision d028e60b |
| REQ-RG-01 显式覆盖优先：daemon.toml 已有显式 cache_max_bytes="1G" 时侦测映射不改写该键，生效值=1G | 已实现 | .design/daemon-resource-governance/evidence/AC-RG-01-2.md | 判定 PASS；三层测试全过 |
| REQ-RG-01 daemon.toml 容错：文件损坏/单键非法时该键回退默认、启动不失败、日志 WARN | 已实现 | .design/daemon-resource-governance/evidence/AC-RG-01-3.md | 判定 PASS；容错行为已验证；覆盖缺口（不阻断）：WARN 日志半句无自动化断言 |
| REQ-RG-01 侦测 API 失败 fail-soft：回退 16GB 档 + WARN，进程不 panic | 已实现 | .design/daemon-resource-governance/evidence/AC-RG-01-4.md | 判定 PASS；覆盖缺口（不阻断）：WARN 半句未断言 |
| REQ-RG-01 write-once 语义：[resources] 已存在时二次启动不重写、不改用户值 | 已实现 | .design/daemon-resource-governance/evidence/AC-RG-01-5.md | 判定 PASS；三层测试全过 |
| REQ-RG-02 空闲驱逐：workspace 空闲超过 idle_evict_secs 后被驱逐，cache 长度下降且驱逐含日志 | 已实现 | .design/daemon-resource-governance/evidence/AC-RG-02-1.md | 判定 PASS；含纯 cache、bin 生产 tick（run_resource_tick_normal）、模块级三层用例；承接 T3/T5 |
| REQ-RG-02 驱逐后自愈：驱逐后同 workspace 查询冷加载重建 snapshot，不再报 snapshot_not_ready | 已实现 | .design/daemon-resource-governance/evidence/AC-RG-02-2.md | 判定 PASS；lib+bin 两条用例，经过真实 dispatch；承接 T4/T5 |
| REQ-RG-02 LRU 访问序驱逐：持续访问的旧条目不被优先驱逐（非 FIFO） | 已实现 | .design/daemon-resource-governance/evidence/AC-RG-02-3.md | 判定 PASS；延迟首次访问并验证驱逐顺序；承接 T3/T5 |
| REQ-RG-02 字节预算驱逐：cache 驻留字节受 cache_max_bytes 约束，超预算时 tick 驱逐最旧直到低于预算 | 已实现 | .design/daemon-resource-governance/evidence/AC-RG-02-4.md | 判定 PASS；真实 approx_bytes（O3 校准口径），注释登记已修正 tolerance mismatch；mode=-4（Pressure）时 budget-driven eviction 关闭；承接 T5 |
| REQ-RG-02 in-flight 安全：查询持有 Guard 期间驱逐不破坏查询，查询正常返回 | 已实现 | .design/daemon-resource-governance/evidence/AC-RG-02-5.md | 判定 PASS；直接验收点验证 + 3 项暴露 mock 漏洞（Guard 越界、parse 线程号、借用违反）；承接 T3/T4 |
| REQ-RG-02 并发单飞：并发冷加载同一 workspace 不重复 build | 已实现 | .design/daemon-resource-governance/evidence/AC-RG-02-6.md | 判定 PASS；spawn 双线程 + spawn/recv 严格计数；复现修复前死锁回归锁；承接 T3/T4 |
| REQ-RG-03 启动恢复回归锁：0 pending staging entries 的 workspace 启动恢复不构建 snapshot（空 ws / 只完成 staging / 只完成 parse_retry 三种形态） | 已实现 | .design/daemon-resource-governance/evidence/AC-RG-03-1.md | 判定 PASS；T6 的 HEAD 锁；run_revision d028e60b 与 startup-load-inventory.md 基线一致 |
| REQ-RG-03 启动日志：逐 workspace 报告 built/reused/skipped 计数（resource 复用后报 reused） | 已实现 | .design/daemon-resource-governance/evidence/AC-RG-03-2.md | 判定 PASS；覆盖 startup-load-inventory.md §⑤ 登记的 C6 启动日志 gap；T6 step#1 补齐 |
| REQ-RG-03 启动加载路径盘点证据文档（人工审阅类） | 已实现 | .design/daemon-resource-governance/evidence/AC-RG-03-3.md | 人工审阅 PASS；两个行号漂移（read_retryable L241-247、replay_pending L404-409）与 §⑤ 日志 gap 均已由 T6 补齐 |
| 启动路径无全量加载点（懒加载）：启动只读注册表元数据 + 逐 ws 恢复 durable 日志，0-pending 直接返回成功不构建 snapshot | 已实现 | .design/daemon-resource-governance/evidence/startup-load-inventory.md | 文档结论性陈述；被 AC-RG-03-1 回归锁与 AC-RG-03-3 审阅确认 |
| parse_retry 重放有序状态机：只有完整链路成功（snapshot_published==true）才 mark_applied，失败回滚保留 durable retry | 已实现 | .design/daemon-resource-governance/evidence/startup-load-inventory.md | R16-P1-1 完整状态机实读证据（workspace.rs L4177-4387） |
| 空闲驱逐（evict_idle）接入主循环 resource tick | 已实现 | .design/daemon-resource-governance/evidence/startup-load-inventory.md | 文档 2026-11-28 时点标记「尚未接入，属后续任务」；同批 AC-RG-02-1/02-4（2026-11-30 采集，承接 T5）验证生产 run_resource_tick_normal 驱逐 PASS，gap 已补齐 |
| 启动日志逐 ws built/reused/skipped 分类统计（文档时点登记为 gap） | 已实现 | .design/daemon-resource-governance/evidence/startup-load-inventory.md | 文档时点 gap 由本任务 T6 step#1 补齐，AC-RG-03-2 PASS 验证 |
| REQ-RG-04 build 线程低优先级：cw-build-graph 与解析 worker 线程入口低于 normal（Windows BELOW_NORMAL / Unix nice>0） | 已实现 | .design/daemon-resource-governance/evidence/AC-RG-04-1.md | 判定 PASS；覆盖缺口（不阻断）：Unix 半句在本平台属「未测」非「测了没过」（AC-RG-05-5 同列候选） |
| REQ-RG-04 优先级设置失败不阻断 build：fail-soft 返回 false 继续 build | 已实现 | .design/daemon-resource-governance/evidence/AC-RG-04-2.md | 判定 PASS；覆盖缺口（不阻断）：溢出/权限分支与真实线程入口验证建议后续覆盖 |
| REQ-RG-05 内存软限拒新 build：RSS 连续超软限后新 build 被拒（错误码 build_memory_pressure），进行中 build 不受影响 | 已实现 | .design/daemon-resource-governance/evidence/AC-RG-05-1.md | 判定 PASS；覆盖缺口（不阻断）GAP-RG05-1：无并发对撞用例，行为锁在纯函数路径 |
| REQ-RG-05 软限联动驱逐与降档：触发 pressure 时驱逐空闲 cache + 下一轮 build worker 数下降（parse_threads/2，下限 1） | 已实现 | .design/daemon-resource-governance/evidence/AC-RG-05-2.md | 判定 PASS；lib+bin 双层用例，经过生产 run_resource_tick_normal |
| REQ-RG-05 迟滞状态机：单次超限不触发（需连续 2 次采样进入）；退出 pressure 需低于阈值-10% | 已实现 | .design/daemon-resource-governance/evidence/AC-RG-05-3.md | 判定 PASS；直接锁定迟滞核心断言，四组场景与内核实现同构 |
| REQ-RG-05 观测面：health/status RPC 暴露 rss_bytes、pressure 状态、驱逐计数、生效 worker 数（resources 四字段） | 已实现 | .design/daemon-resource-governance/evidence/AC-RG-05-4.md | 判定 PASS；覆盖缺口（不阻断）：仅断言字段存在+类型，取值联动由 AC-RG-05-2/05-3 从另一侧覆盖 |
| REQ-RG-05 RSS 跨平台采样：Windows GetProcessMemoryInfo / Linux /proc，失败返回 None 不 panic | 已实现 | .design/daemon-resource-governance/evidence/AC-RG-05-5.md | 判定 PASS；覆盖缺口（不阻断）：Linux /proc 分支在本平台属「未测」，需 Linux 环境或 CI 矩阵补齐 |
| GraphStore::approximate_bytes 内存估算口径（by_id/CSR 边/字符串池/文件路径表四项求和，capacity 口径，空 store=0）及三条验证测试 | 已实现 | .design/daemon-resource-governance/evidence/o3-approximate-bytes-calibration.md | O3 open 未决项由 executor 校准并登记假设（capacity 而非 len、不含 struct 自身/对齐 padding 等）；上界推导 <10× 成立；AC-RG-02-4 已采用真实 approx_bytes 验证，口径落地 |

## 状态分布小结

- 已实现：26 项（21 条 AC 各对应 1 个功能点 + startup-load-inventory.md 拆出 4 项 + O3 口径校准 1 项）
- 未开发：0 项
- 部分实现：0 项
- 废弃：0 项
- 待核验：0 项

## 值得注意的发现

1. 本批次全部为 daemon-resource-governance feature 的验收证据（21 条 AC 判定全 PASS + 2 份支撑文档），无任何未开发/部分实现/废弃功能点；与 C2-daemon-resroot.md 批次结论互洽（该 feature 全链 2026-11-30 收口）。
2. startup-load-inventory.md（2026-11-28）写作时点登记了 2 个 pending/gap：evict_idle 未接入 resource tick、启动无逐 ws 日志；同批次后 2 天的 AC-RG-02-1/02-4（T5）与 AC-RG-03-2（T6）证据显示两项均已补齐，判定为已实现。
3. 多条 PASS 附带「不阻断判定的覆盖缺口」：AC-RG-01-3/01-4（WARN 日志半句未断言）、AC-RG-04-1（Unix 分支未测）、AC-RG-05-1（并发对撞用例缺失）、AC-RG-05-4（仅契约层断言）、AC-RG-05-5（Linux /proc 未测）。这些缺口与 C2-daemon-resroot.md 中登记的链后候选（Linux 平台验证等）一致，可作为后续排期输入。
4. AC-RG-02-5/02-6 证据显示测试曾暴露并修复 mock 实现漏洞（Guard 越界、parse 线程号、借用违反、双锁死锁），证据链质量较高。
