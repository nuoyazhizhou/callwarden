# 04-daemon 与运行时

> 来源批次：C1-daemon-core、C2-daemon-resroot、C2-daemon-resevidence、C3-daemon-hang-mcp、E2/E8（runtime 行）、F1-trae-cn-main（daemon/运行时行）、F2-trae-cn-memory（enterprise daemon 行）、G2-wb-mem-09（daemon 行）、A-agents-claude-qoder-specs-trae（daemon 相关 spec）。
> 范围：daemon 生命周期（liveness/last-gasp/autostart）、资源治理、测试 hang 修复、MCP identity 装配、部署传输与运维、PKI 证书。

## 状态统计

| 状态 | 数量 |
|---|---|
| 已实现 | 50 |
| 部分实现 | 5 |
| 未开发 | 18 |
| 废弃 | 3 |
| 待核验 | 2 |

## 4.1 daemon 核心生命周期（liveness / last-gasp / autostart）

| 功能点 | 状态 | 来源文档 | 备注/证据 |
|---|---|---|---|
| daemon liveness 全链路闭环集成验证（E2E 8 步：自启→RPC→health→持久化→残留探针→last-gasp→host 互斥→跨语言） | 已实现 | .design/daemon-autostart-followups/followups-brief.md（F-1） | ✅ done（2026-11-30）：cw run 0a5f83ca（a6109a1d）全部 AC 通过，结论 GO；本地补 run_08（38 连启 0 泄漏） |
| daemon health 面板（cw daemon status 输出 8 节：面板/endpoint/authority/健康/操作/租赁/验证/运维提示） | 已实现 | .design/daemon-autostart-followups/followups-brief.md（F-2、L-03）；.design/daemon-liveness/deployment-20261129.md | ✅ done；部署记录确认 6374 live 实例可用 |
| daemon last-gasp 拉起（自感知操作面：lead 枚举、task.append.* 局部回写；lease 过期失联 RAII 自动释放） | 未开发 | .design/daemon-autostart-followups/followups-brief.md（F-3） | 开卡时为 draft 构思：尚未评估、未排期、非承诺 |
| 并行 agent 并发纪律（PRD 评审 + /cw.fence gate + lease 硬超时） | 未开发 | .design/daemon-autostart-followups/followups-brief.md（F-4） | open 草案：PRD 未评审、未排期 |
| 降级事件持久化 degrade-events.jsonl（C1/_record_degrade_event） | 已实现 | .design/daemon-lastgasp/contracts.md；task-map.md；experiment-results.md；.design/daemon-liveness/contracts.md 等 | followups 开卡时 open，后由 daemon-lastgasp 完成 DONE；实验 exp_d1 10/10 通过（winerror=5/801 落盘、写失败不阻断 spawn） |
| daemon last-gasp 退出日志（stderr 重定向 + Rust panic hook） | 已实现 | .design/daemon-lastgasp/contracts.md；task-map.md；experiment-results.md | task-map step#1 DONE；E2 kill 实验 2/2 通过（last-gasp 文件生成、字段齐备） |
| reconcile_stale 死亡口径字段（died_detected_at / lifetime_seconds，C4） | 已实现 | .design/daemon-lastgasp/contracts.md；ac-map.md；experiment-results.md | task-map step#1 DONE；实验 exp_d2 4/4 通过 |
| 中介代启 _spawn_via_broker_win32（WMI Win32_Process.Create，schtasks 备选，fail-closed）+ _popen_detached_win32 winerror=5 分支改造（C2/C3） | 已实现 | .design/daemon-lastgasp/contracts.md；task-map.md；ac-map.md；experiment-results.md；.design/daemon-liveness/同名文件 | E1 实验证实 H1 连坐机制（3/3）；E2 中介启动 4 轮宿主退出后 daemon 存活 ≥300s 且 health ok |
| refresh 脚本 Start-DaemonDetached 同款修复 + $LogPath 接线（C5） | 已实现 | .design/daemon-lastgasp/contracts.md；task-map.md；experiment-results.md | 实验 exp_p1 3/3 通过（LogPath 被引用、winerror=5 不静默、PS7 兼容） |
| E1/E2 隔离实验脚本（payloads/e1_job_mechanism.py、e2_daemon_lifecycle.py） | 已实现 | .design/daemon-liveness/symbol-anchor.md（E14）；ac-map.md；experiment-results.md | 已构建并跑通（三重隔离 USERPROFILE/DB/endpoint）；实验结果全绿 |
| 共享 runtime daemon 化部署（6374 live，P1-P8 全部完成，D1/D2/D3 缺陷修复） | 已实现 | .design/daemon-liveness/deployment-20261129.md | live 实例、rpc.ping ok、task_list 43/43、self-check 21/21；验收清单 9 项全过 |
| 共享 daemon 跨会话存活 ≥24h 观察（AC-03-3 / E3 被动观察） | 未开发 | .design/daemon-lastgasp/experiment-results.md；.design/daemon-liveness/ac-map.md | 按约定 skip（根因已由 E1/E2 关闭、观察价值低）；仅以 E2 + 部署观察为间接证据 |
| legacy must-respawn 目录清理（build-graph-jsonl 前置） | 已实现 | .design/daemon-autostart-followups/followups-brief.md（L-05） | 开卡时标注（已完成） |

## 4.2 daemon 资源治理（REQ-RG-01~05，2026-11-30 收口）

| 功能点 | 状态 | 来源文档 | 备注/证据 |
|---|---|---|---|
| REQ-RG-01 环境侦测自适应配置（detect_host_profile → apply_profile 档位映射 → daemon.toml [resources] write-once 原子写回、显式覆盖优先、损坏容错回退） | 已实现 | .design/daemon-resource-governance/requirements-brief.md；contracts.md；ac-map.md；task-map.md；phase6-traceability-matrix.md §2 | T1/T2 两单 closed/completed、verdict pass；AC-RG-01-1~5 全 PASS |
| REQ-RG-02 workspace 级局部性缓存（SnapshotCache 真 LRU 修正、last_access 跟踪、空闲 30min 驱逐、cache_max_bytes 字节预算驱逐、in-flight Guard 驱逐安全） | 已实现 | .design/daemon-resource-governance/requirements-brief.md；contracts.md（C2）；task-map.md；phase6-traceability-matrix.md §2/§4.1 | T3 + T3-R 整改单（evict_idle 锁序 AB-BA 死锁与 TOCTOU）均 closed；AC-RG-02-1/3/4/5 PASS |
| 查询路径冷加载自愈 get_store_or_load（cache miss → 单飞 → build_and_publish_blocking 重建，失败保留 snapshot_not_ready 语义） | 已实现 | .design/daemon-resource-governance/requirements-brief.md；contracts.md（C4）；task-map.md；phase6-traceability-matrix.md §2 | T4 closed；AC-RG-02-2（驱逐后自愈）/02-6（并发单飞）PASS；snapshot_state.rs 20+ 调用点切换 |
| REQ-RG-03 启动加载路径盘点（证据文档 + 0-pending 不构建 snapshot 回归锁 + 启动逐 workspace built/reused/skipped 日志） | 已实现 | .design/daemon-resource-governance/requirements-brief.md；contracts.md（C6）；task-map.md；phase6-traceability-matrix.md §2 | T6 closed；AC-RG-03-1/2 自动化 PASS，AC-RG-03-3 人工审阅 PASS；结论：启动无全量加载点（懒加载） |
| REQ-RG-04 build 线程低优先级（cw-build-graph 与解析 worker 线程入口 BELOW_NORMAL / nice，fail-soft 返 false+WARN） | 已实现 | .design/daemon-resource-governance/requirements-brief.md；contracts.md（C1.7、C5）；task-map.md；phase6-traceability-matrix.md §2 | T7 closed；AC-RG-04-1/2 PASS；红线核验：进程级 SetPriorityClass 0 实际调用；Linux nice 分支未实机验证 |
| REQ-RG-05 内存软限（current_rss_bytes 跨平台采样 + MemoryGovernor 迟滞状态机 + build_memory_pressure gate 拒新 build + 驱逐联动 + worker 降档 + health/status RPC 暴露 resources 四字段） | 已实现 | .design/daemon-resource-governance/requirements-brief.md；contracts.md（C1.6、C1.8、C5、C6）；task-map.md；phase6-traceability-matrix.md §2/§4.2 | T8 + T8-R 整改单均 closed、loop=2 PASS；AC-RG-05-1~5 PASS；不用 Job Object 红线 0 调用 |
| build worker 数四层优先级裁决：P1 [build] 显式 > P2 [resources] 显式 > P3 档位 > P4 默认 4，叠加 MemoryGovernor 运行时 override | 已实现 | .design/daemon-resource-governance/task-map.md（adjacent gap 承接登记）；phase6-traceability-matrix.md §2 | resolve_parse_threads + compute_n_workers 接线落地（fs_handlers.rs）；override 仅内存、退出 Pressure 清除 |
| evictions_total 全量口径（Normal 驱逐与 Pressure 驱逐累加同一 AtomicU64） | 已实现 | .design/daemon-resource-governance/task-map.md（T8 整改回路）；phase6-traceability-matrix.md §4.2/§9 | T8-R step#3①（1d279d9）落地；跨进程聚合为链后候选 |
| T3 整改回路：SnapshotCache::evict_idle 锁序 AB-BA 死锁修复 + TOCTOU 重验 + 并发冒烟测试 | 已实现 | .design/daemon-resource-governance/task-map.md（T3 整改回路）；phase6-traceability-matrix.md §4.1/§9 | T-1795860336241-ffddc8e8（4 steps），loop=2 PASS（V-87bc5ac7），两单同关 |
| T8 整改回路：build_memory_pressure gate 集成测试断言 + dispatch("health") 四字段断言 + 降档/恢复数值断言 | 已实现 | .design/daemon-resource-governance/task-map.md（T8 整改回路）；phase6-traceability-matrix.md §4.2/§9 | T-1795933493343-36f731cc（5 steps），loop=2 PASS（V-99368022）；💭8 同步路径无 gate 裁决不修仅登记 |
| 21 条 AC 验收证据（AC-RG-01-1 ~ AC-RG-05-5 全 PASS，含 3 项不阻断覆盖缺口登记） | 已实现 | .design/daemon-resource-governance/evidence/AC-RG-*.md | 21 条 AC 判定全 PASS；测试曾暴露并修复 mock 实现漏洞（Guard 越界、parse 线程号、借用违反、双锁死锁） |
| 启动路径无全量加载点（懒加载）+ parse_retry 重放有序状态机（完整链路成功才 mark_applied） | 已实现 | .design/daemon-resource-governance/evidence/startup-load-inventory.md | R16-P1-1 状态机实读证据（workspace.rs L4177-4387）；文档时点 2 个 gap 由 T5/T6 补齐 |
| GraphStore::approximate_bytes 内存估算口径（四项求和、capacity 口径、空 store=0） | 已实现 | .design/daemon-resource-governance/evidence/o3-approximate-bytes-calibration.md | O3 open 未决项校准落地；上界推导 <10× 成立 |
| SnapshotManager.history 旧 generation 自动 GC | 未开发 | .design/daemon-resource-governance/requirements-brief.md（§5 O6）；contracts.md（§2.4 O6） | v1 明确排除，留待 Phase 2；现状仅 gc.snapshots RPC 手动清理 |
| SIGHUP 首启误报修正 | 未开发 | .design/daemon-resource-governance/phase6-traceability-matrix.md §5/§8-1 | T2 评审 🟡#1 finding，登记挂起 |
| approximate_bytes ±20% 真实大库精度实测 | 未开发 | .design/daemon-resource-governance/phase6-traceability-matrix.md §5/§8-2 | T5 评审 suggestion；当前校准基于中小库（O3） |
| Linux 平台编译与运行验证（/proc 分支、setpriority Linux 分支） | 未开发 | .design/daemon-resource-governance/phase6-traceability-matrix.md §8-3 | Windows 已实测；Linux 侧属「未测」非「测了没过」 |
| handle_build_graph_sync 同步路径补 gate | 未开发 | .design/daemon-resource-governance/phase6-traceability-matrix.md §5/§8-4 | 评审裁决不修，仅登记；无生产调用方 |
| RSS 真实驱动 EnterPressure 端到端集成测试 | 未开发 | .design/daemon-resource-governance/phase6-traceability-matrix.md §8-5 | 进程内存不可控，以直接 tick governor 替代 |
| evictions_total 跨进程聚合 | 未开发 | .design/daemon-resource-governance/phase6-traceability-matrix.md §8-6 | 现为进程内 AtomicU64，重启归零 |

## 4.3 daemon 测试 hang 修复与 MCP identity 装配（daemon-workspace-test-hang / mcp-identity-wiring）

| 功能点 | 状态 | 来源文档 | 备注/证据 |
|---|---|---|---|
| daemon::workspace 并行测试 hang 修复（根因 H5＝夹具构造期对 task DB 全量 SHA-256；方案 D+＝workspace.rs 构造函数 `#[cfg(test)]` 兜底） | 部分实现 | .design/daemon-workspace-test-hang/requirements-brief.md；symbol-anchor.md；contracts.md；design-gate.md；scope-revision-e7.md；ac-map.md；task-map.md | 根因已定案（probe 法 99.87%、差分法 99.97%）；代码核验 workspace.rs:2147 `#[cfg(test)]` 分支与 :4956 契约测试已存在；但模块级/全量验收（AC-2-1、AC-3-3）与卡 T-1795956932379-8a5cda68 关单在文档中无完成记录 |
| 三锚点计时插桩观测设施（`CALLWARDEN_WSHANG_PROBE` 环境变量开关，默认关闭） | 已实现 | .design/daemon-workspace-test-hang/symbol-anchor.md；contracts.md（C1）；scope-revision-e7.md（§7.1） | 插桩 +229 行独立提交 8efea3c；默认关闭、已验证无输出 |
| 量化归因与缩放/反事实实验（主因 H5 占比核算） | 已实现 | .design/daemon-workspace-test-hang/contracts.md（C2）；ac-map.md（AC-0-2） | 主因 H5 ≥99% 达成（99.97%） |
| 护栏回归与模块级/全量验收（AC-G1..G4、AC-2-1「over 60 seconds == 0」、AC-3-3） | 待核验 | .design/daemon-workspace-test-hang/ac-map.md；contracts.md（C4-C6） | 文档只定义 AC 与必过要求，无执行/通过记录 |
| 生产 daemon 启动 O(DB size) 指纹哈希改造（O-06 独立卡，甲/乙/丙/丁四方案待裁决） | 部分实现 | .design/daemon-workspace-test-hang/design-gate.md；scope-revision-e7.md；ac-map.md（v2.7 勘误） | ac-map v2.7 勘误（2026-11-30 15:19）显示 executor-hang 在 O-06 step#5 执行中，最终结果未记录 |
| dispatch.rs 键化缓存（M1 方案，构建期一次性指纹） | 废弃 | .design/daemon-workspace-test-hang/scope-revision-e7.md；design-gate.md | dispatch.rs 在本卡不可达（target_file 完全相等校验），M1 作废、仅作 O-06 参考；由 D+ 替代 |
| 指纹契约文档改造（verify_authority 契约声称已落地但全仓 0 处实现） | 未开发 | .design/daemon-workspace-test-hang/scope-revision-e7.md（§5） | 文档明确 verify_authority 从未实现、消费方任务树未兑现 |
| target_file 完全相等校验的治理能力（contract-revise 支持修改 step.target_file 或新增 task step-retarget 子命令） | 未开发 | .design/daemon-workspace-test-hang/scope-revision-e7.md（§8bis.5） | 文档列为「建议、待 O-06 处理」，无实现记录 |
| MCP lease 家族 identity 装配修复（lease_acquire，消除 executor 经 MCP 租约必失败 E_IDENTITY_INCOMPLETE／110 分钟空转） | 已实现 | .design/mcp-identity-wiring/requirements-brief.md；contracts.md（C1-C4）；ac-map.md；task-map.md（§8.3） | T1 卡 T-1795907559955-209aa40c 两步提交 0eabd72、4b92acf 已入 master |
| MCP collab 家族 identity 装配修复（append_evidence/submit_verdict/task_remediation_create/task_step_resolve，T2） | 已实现 | .design/mcp-identity-wiring/requirements-brief.md；contracts.md（C5-C7）；task-map.md（§8.6.3） | 文档成文时 T2 未落地；只读代码核验 tools_collab.py 四工具均已装配嵌套 identity（submit_verdict:272 等），按代码判为已实现 |
| agent_instance_id 前向兼容参数（新增可选，空值不传键，与 CLI `--agent-instance-id` 同语义） | 已实现 | .design/mcp-identity-wiring/contracts.md（C3）；flowchart.md；requirements-brief.md | 随 T1 提交 0eabd72；lease 工具均含 identity_agent_instance_id 形参 |
| lease_renew/lease_release holder 校验转生效（原静默弱化） | 已实现 | .design/mcp-identity-wiring/requirements-brief.md；flowchart.md（§2） | T1 范围（4b92acf 已入 master）；X2 可命中 |
| work_next_job 静默 skip SUSPENDED worker 缺陷修复（T3，adjacent） | 已实现 | .design/mcp-identity-wiring/task-map.md（§8.6.4）；requirements-brief.md（§7） | T3 卡 T-1795908800942-1130452c 提交 1883ebc，实测 56 passed、联合 189 passed |
| 孪生测试文件成对申报约定（C-1，跨 feature 通用防线） | 已实现 | .design/mcp-identity-wiring/task-map.md（§9） | 由 D-3 教训（STAGED/UNSTAGED 统计遗漏未跟踪孪生测试文件）沉淀 |
| daemon 扁平回退方案（方案 B）／仅改 daemon 默认值（方案 C） | 废弃 | .design/mcp-identity-wiring/requirements-brief.md（§5） | 文档明确否决：B 破坏 daemon 契约一致性，C 造成 CLI/MCP 双源漂移 |

## 4.4 daemon 部署、传输、PKI 与构建流水线

| 功能点 | 状态 | 来源文档 | 备注/证据 |
|---|---|---|---|
| 企业 daemon 最小可部署纵切片（共享 snapshot 查询、UDS+SO_PEERCRED+ACL、cw daemon serve、Linux 双 UID） | 已实现 | F2-trae-cn-memory（enterprise daemon 行）；docs/design/implementation-status.md D0 表 | D0 表 ✅ |
| daemon HTTP transport 未启用根因修复（Start-Process 传入 --http-bind） | 已实现 | F2-trae-cn-memory（09-24 行） | 已修复并记录 |
| 部署脚本乱码修复（refresh_shared_runtime.ps1 L283 UTF-8） | 已实现 | F2-trae-cn-memory | 已修复 |
| daemon 持久化 | 已实现 | F2-trae-cn-memory | commit 25becfc |
| P0 cw-daemon 单实例守卫（single_instance.rs 跨进程锁 + UDS socket 抢座 + manifest 覆盖保护 + wave0/wave1 E2E） | 已实现 | F2-trae-cn-memory | T-1790136923625-2803e218 closed/COMPLETE |
| Windows LockFileEx 排他锁阻止读取真实 bug 修复 | 已实现 | F2-trae-cn-memory | locked_file_read_platform_contract 回归钉住 |
| 慢方法超时分级（HTTP_SLOW_METHOD_TIMEOUT=300.0 + 分级前缀 + http_method_timeout/_rpc_timeout_for） | 已实现 | F2-trae-cn-memory | 提交 f1ca923，25/25 PASS |
| gzip 压缩传输（canonical_bytes_gz_b64 + decompress_gz_bounded 防 bomb + MAX_BODY_BYTES 8MiB→64MiB） | 已实现 | F2-trae-cn-memory | 已落地 |
| Q10 raw-gz-body multipart + 异步受理 | 已实现 | F2-trae-cn-memory | 已落地 |
| Q7 call_with_fd 能力守卫、Q8 probe_vcs_info、Q9 job runner VCS 上报 + cw_agent.rs 死代码清理 | 已实现 | F2-trae-cn-memory | 已落地 |
| G1 影子 server 下线 | 已实现 | F2-trae-cn-memory | commit 4a780f3 |
| HTTP request_id 去重（传输层重试去重） | 已实现 | F1-trae-cn-main | 已落地 |
| A1 服务端证书启动时自动重签+运行期告警（pki_api.rs SERVER_CERT_RENEW_THRESHOLD_DAYS） | 已实现 | F2-trae-cn-memory | 已落地 |
| A2 服务端证书运行期热替换 | 未开发 | F2-trae-cn-memory | 无实现记录 |
| B Python 客户端证书自动 renew（_maybe_auto_renew） | 已实现 | F2-trae-cn-memory | 已落地 |
| C rotate-ca 双 CA 窗口（prepare/commit/status） | 已实现 | F2-trae-cn-memory | 已落地 |
| 长任务心跳与 watchdog（P2） | 未开发 | F2-trae-cn-memory | 无实现记录 |
| daemon stop 优雅退出审计（P3） | 未开发 | F2-trae-cn-memory | 与 03 模块 cw daemon stop CLI 行交叉引用 |
| daemon 启动链路去重（P1）、handle_ping timestamp 单调（P1）、health uptime 字段 flaky（P1） | 未开发 | F2-trae-cn-memory | 三项均登记未修 |
| B1 runtime 与工具清单冻结（237 工具矩阵基线） | 已实现 | F2-trae-cn-memory | 已落地 |
| BuildGraph JSONL 批量加载流水线（cas_append_facts，B2-5→B3-8 拆批） | 废弃 | .design/daemon-build-graph-jsonl-pipeline/task-map.md | 2026-12-04 RETIRED：被 da-chunk2 manifest.cas_pins 增量反向 pin 方案取代（避免重复 CAS fold） |
| manifest.cas_pins 增量反向 pin（BuildGraph JSONL 替代方案） | 部分实现 | .design/daemon-build-graph-jsonl-pipeline/task-map.md | da-chunk2 PARTIAL，完整验收清单待执行 |
| build_graph 两阶段 jsonl 流水线（REQ-01~04） | 已实现 | F2/G2-mem-09（2026-11-16 handoff） | 早期实现；与上条 RETIRED 为不同阶段口径 |
| 流水线配置面 BuildPipelineConfig（daemon.toml 四项） | 未开发 | G2-wb-mem-09 | 无实现记录 |
| 流水线单测与全量回归（REQ-06） | 部分实现 | G2-wb-mem-09 | build_journal 5 测试过；commit_batch/import_shards 未做 |
| config.py v1 socket/pipe endpoint 与 bridge 解析符号清理 + systemd unit 改 HTTPS | 已实现 | F2-trae-cn-memory（remote-legacy-socket-residue） | S1-S5 全 [x] |
| S4-06-D4 写治理跨 OS 实机验证 | 部分实现 | F2-trae-cn-memory | A 方向 FAIL（E_WRITE_STALE_BASE 暴露产品缺陷 S4-06-D4-1）、B 方向 NOT_EXECUTED |
| E_WRITE_STALE_BASE 产品缺陷修复 | 待核验 | F2-trae-cn-memory | 缺陷已暴露，修复状态无记录 |
| D4 证据 JSON 落盘 + ADR §17.4/§17.5 文档收口 | 已实现 | F2-trae-cn-memory | 已落地 |
| S4-06-D4 独立 Reviewer verdict 与 adjudication | 未开发 | F2-trae-cn-memory | 无记录 |

## 4.5 daemon 侧主要发现

1. **资源治理全链收口**：REQ-RG-01~05 于 2026-11-30 完成（8 主链单 + 2 整改单全 closed、21 条 AC 全 PASS），证据链质量高；未开发项全部是登记在案的链后候选（Linux 平台验证、大库精度实测、RSS E2E 等）。
2. **liveness/last-gasp 已闭环**：E2E 8 步验收 GO、中介代启（WMI）解决 winerror=5 连坐问题、degrade-events.jsonl 与死亡口径字段落地；6374 live 实例部署完成。
3. **测试 hang 修复部分实现**：根因（H5 夹具全量 SHA-256）已定案、D+ 代码已存在，但 AC-2-1/AC-3-3 验收与关单无完成记录；O-06 指纹哈希改造仍在执行中。
4. **部署传输与 PKI 成熟**：单实例守卫、慢方法超时分级、gzip 防 bomb、证书自动重签/rotate-ca 均已落地；未开发集中在运行期热替换、watchdog、stop 审计等边缘能力。
5. **身份装配修复完成**：MCP lease/collab 两族 identity 装配 + holder 校验转生效，消除了 executor 经 MCP 租约 110 分钟空转的问题。