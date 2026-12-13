# Stage1 提取：C1-daemon-core

处理文件数：16

## 已处理文件

- .design/daemon-autostart-followups/followups-brief.md
- .design/daemon-build-graph-jsonl-pipeline/task-map.md
- .design/daemon-lastgasp/experiment-results.md
- .design/daemon-lastgasp/task-map.md
- .design/daemon-lastgasp/contracts.md
- .design/daemon-lastgasp/symbol-anchor.md
- .design/daemon-lastgasp/ac-map.md
- .design/daemon-lastgasp/requirements-brief.md
- .design/daemon-liveness/deployment-20261129.md
- .design/daemon-liveness/experiment-results.md
- .design/daemon-liveness/task-map.md
- .design/daemon-liveness/requirements-brief.md
- .design/daemon-liveness/flowchart.md
- .design/daemon-liveness/contracts.md
- .design/daemon-liveness/symbol-anchor.md
- .design/daemon-liveness/ac-map.md

## 功能点

| 功能点 | 状态 | 来源文档 | 备注/证据 |
|---|---|---|---|
| daemon liveness 全链路闭环集成验证（E2E 8 步验收：自启→RPC→health→持久化→残留探针→last-gasp→host 互斥→跨语言） | 已实现 | .design/daemon-autostart-followups/followups-brief.md（F-1） | 标记 ✅ done（2026-11-30）：cw run 0a5f83ca（a6109a1d）全部 AC 通过，结论 GO；本地补 run_08（38 连启 0 泄漏） |
| daemon health 面板（cw daemon status 面板） | 已实现 | .design/daemon-autostart-followups/followups-brief.md（F-2、L-03）；.design/daemon-liveness/deployment-20261129.md | 标记 ✅ done（测试驱动）：status 输出 8 节（面板/endpoint/authority/健康/操作/租赁/验证/运维提示）；部署记录确认 6374 live 实例可用 |
| daemon last-gasp 拉起（自感知操作面：lead 枚举、task.append.* 局部回写；lease 过期失联 RAII 自动释放） | 未开发 | .design/daemon-autostart-followups/followups-brief.md（F-3） | 开卡时为 draft 构思：尚未评估、未排期、非承诺 |
| 并行 agent 并发纪律（PRD 评审 + /cw.fence gate + lease 硬超时） | 未开发 | .design/daemon-autostart-followups/followups-brief.md（F-4） | open 草案：PRD 未评审、未排期 |
| 降级事件持久化 degrade-events.jsonl（C1/_record_degrade_event） | 已实现 | .design/daemon-autostart-followups/followups-brief.md（L-01）；.design/daemon-lastgasp/contracts.md、task-map.md、symbol-anchor.md、ac-map.md、experiment-results.md；.design/daemon-liveness/contracts.md、symbol-anchor.md、ac-map.md | followups 开卡时 open，后由 daemon-lastgasp 完成并 DONE；实验 exp_d1 10/10 通过（winerror=5/801 落盘、写失败不阻断 spawn） |
| daemon last-gasp 退出日志（stderr 重定向 + Rust panic hook） | 已实现 | .design/daemon-autostart-followups/followups-brief.md（L-02）；.design/daemon-lastgasp/contracts.md、task-map.md、ac-map.md、experiment-results.md；.design/daemon-liveness/contracts.md、symbol-anchor.md、ac-map.md | 同上，task-map step#1 DONE；E2 kill 实验 2/2 通过（last-gasp 文件生成、字段齐备） |
| reconcile_stale 死亡口径字段（died_detected_at / lifetime_seconds，C4） | 已实现 | .design/daemon-autostart-followups/followups-brief.md（L-04）；.design/daemon-lastgasp/contracts.md、task-map.md、ac-map.md、experiment-results.md；.design/daemon-liveness/contracts.md、symbol-anchor.md、ac-map.md | 同上，task-map step#1 DONE；实验 exp_d2 4/4 通过 |
| 中介代启 _spawn_via_broker_win32（WMI Win32_Process.Create，schtasks 备选，fail-closed）+ _popen_detached_win32 winerror=5 分支改造（C2/C3） | 已实现 | .design/daemon-lastgasp/contracts.md、task-map.md、symbol-anchor.md、ac-map.md、requirements-brief.md、experiment-results.md；.design/daemon-liveness/requirements-brief.md、flowchart.md、contracts.md、symbol-anchor.md、ac-map.md、task-map.md、experiment-results.md | E1 实验证实 H1 连坐机制（3/3）；E2 中介启动 4 轮宿主退出后 daemon 存活 ≥300s 且 health ok；task-map step#2 DONE |
| refresh 脚本 Start-DaemonDetached 同款修复 + $LogPath 接线（C5） | 已实现 | .design/daemon-lastgasp/contracts.md、task-map.md、symbol-anchor.md、ac-map.md、experiment-results.md；.design/daemon-liveness/contracts.md、symbol-anchor.md、ac-map.md | 实验 exp_p1 3/3 通过（LogPath 被引用、winerror=5 不静默、PS7 兼容） |
| E1/E2 隔离实验脚本（payloads/e1_job_mechanism.py、e2_daemon_lifecycle.py） | 已实现 | .design/daemon-liveness/symbol-anchor.md（E14）、ac-map.md、experiment-results.md；.design/daemon-lastgasp/experiment-results.md | 已构建并跑通（三重隔离 USERPROFILE/DB/endpoint）；实验结果全绿 |
| 共享 runtime daemon 化部署（6374 live，P1-P8 全部完成，D1/D2/D3 缺陷修复） | 已实现 | .design/daemon-liveness/deployment-20261129.md | 部署完成：live 实例、rpc.ping ok、task_list 43/43、self-check 21/21；验收清单 9 项全过；D1-D3 均已修复 |
| 共享 daemon 跨会话存活 ≥24h 观察（AC-03-3 / E3 被动观察） | 未开发 | .design/daemon-lastgasp/experiment-results.md；.design/daemon-liveness/ac-map.md | 按约定 skip（根因已由 E1/E2 关闭、观察价值低）；AC-03-3 无执行与续观察记录，仅以 E2 + 部署观察为间接证据 |
| legacy must-respawn 目录清理（build-graph-jsonl 前置） | 已实现 | .design/daemon-autostart-followups/followups-brief.md（L-05） | 开卡时标注（已完成） |
| BuildGraph JSONL 批量加载流水线（cas_append_facts，B2-5→B3-8 拆批） | 废弃 | .design/daemon-build-graph-jsonl-pipeline/task-map.md | 2026-12-04 RETIRED：被 da-chunk2 manifest.cas_pins 增量反向 pin 方案取代（避免重复 CAS fold） |
| manifest.cas_pins 增量反向 pin（BuildGraph JSONL 替代方案） | 部分实现 | .design/daemon-build-graph-jsonl-pipeline/task-map.md | da-chunk2 已部分落地（PARTIAL），完整验收清单待执行 |
