# Stage1 提取：A-agents-claude-qoder-specs-trae

处理文件数：26

## 已处理文件

- .agents/tasks/investigate-close-actor-13de2d74.md
- .agents/tasks/planner-contract-author-visibility.md
- .agents/tasks/task-contract-read-path-findings.md
- .agents/tasks/identity-session-mismatch-findings.md
- .claude/artifacts/designs/s9-41-collab-family-e2e-spec.md
- .claude/artifacts/designs/cli-mcp-surface-audit.md
- .claude/artifacts/plans/s9-41-collab-family-e2e-tasks.md
- .claude/artifacts/plans/full-cli-mcp-coverage-test.md
- .qoder/plans/T-1788425319705-review-remediation-20260903.md
- .qoder/plans/P0-L_bootstrap_lease_worker-first_整改_b2867e21.md
- .qoder/plans/MCP自动注册框架重构_303348da.md
- .specs/backlog-46-report-rc-semantics/spec.md
- .specs/backlog-46-report-rc-semantics/tasks.md
- .trae/documents/open-tasks-export-20261129.md
- .trae/documents/daemon-build-graph-jsonl-pipeline-handoff.md
- .trae/documents/daemon-build-graph-jsonl-pipeline.md
- .trae/documents/cert-auto-renewal-and-rotate-ca.md
- .trae/documents/fix-9-cli-5-mcp-defects.md
- .trae/specs/remote-legacy-socket-residue/spec.md
- .trae/specs/remote-legacy-socket-residue/tasks.md
- .trae/specs/s4-06-d4-write-governance/checklist.md
- .trae/specs/s4-06-d4-write-governance/spec.md
- .trae/specs/s4-06-d4-write-governance/tasks.md
- .trae/specs/c7-daemon-prereq-guard/checklist.md
- .trae/specs/c7-daemon-prereq-guard/tasks.md
- .trae/specs/c7-daemon-prereq-guard/spec.md

## 功能点

| 功能点 | 状态 | 来源文档 | 备注/证据 |
|---|---|---|---|
| apply/close 事件补记 agent_session_id 与 agent identity（审计溯源增强） | 未开发 | .agents/tasks/investigate-close-actor-13de2d74.md | 报告明确「修复建议（不实施）」；apply/close 事件未记录 session/身份，任务卡 open 却存在 apply/close 事件（治理异常待查） |
| contract-show 返回 revision 作者（created_by/created_time 只读字段） | 未开发 | .agents/tasks/planner-contract-author-visibility.md | 提案待用户拍板，本轮未创建任务 |
| governance projection contract 对象补 author 字段 | 未开发 | .agents/tasks/planner-contract-author-visibility.md | 候选方案，未实施 |
| 独立性门禁修复（BLOCKED adjacent_defect 的清除机制） | 未开发 | .agents/tasks/planner-contract-author-visibility.md | 建议另立独立治理任务，本轮未创建 |
| 只读 RPC `task.contract_body.get` + CLI 子命令 `cw task contract-show` | 已实现 | .agents/tasks/task-contract-read-path-findings.md | 文档为建议（无状态标记）；后续 planner 报告证实 cli/main.py:6519 已存在并成功调用 |
| claim 路径校验 identity session 与注册一致 | 未开发 | .agents/tasks/identity-session-mismatch-findings.md | 「Design fixes to schedule (not implemented here)」 |
| CW_AGENT_SESSION_ID 与 --session-id 不一致时 CLI 告警 | 未开发 | .agents/tasks/identity-session-mismatch-findings.md | 同上，待排期 |
| assignment holder 记录 identity.agent_id / agent_instance_id | 未开发 | .agents/tasks/identity-session-mismatch-findings.md | 同上，待排期 |
| assignment-status 与 next-action 语义和解 | 未开发 | .agents/tasks/identity-session-mismatch-findings.md | 同上，待排期 |
| S9-41 协作族多 workspace E2E 验证基础设施（run_e2e_matrix.py 矩阵驱动器） | 部分实现 | .claude/artifacts/designs/s9-41-collab-family-e2e-spec.md | 文档状态 M1 完成、M2-M6 未做；「协作族全部通过」为 M2-M6 后的裁决目标（待核验）；scripts/run_e2e_matrix.py 当前仓库未检索到 |
| S9-41 协作族多 workspace E2E 验证（任务计划面） | 部分实现 | .claude/artifacts/plans/s9-41-collab-family-e2e-tasks.md | M1 done（勾选），M2-M6 未勾选 |
| CLI 282 / MCP 243 全量真机审计 | 已实现 | .claude/artifacts/designs/cli-mcp-surface-audit.md | 审计已执行并产出报告：9 CLI 接线断 + 5 MCP 缺陷 + 1 重分类 + 附赠脏数据发现 |
| 全量 CLI/MCP 真实数据覆盖测试基础设施（audit runner） | 已实现 | .claude/artifacts/plans/full-cli-mcp-coverage-test.md | 计划无状态标记；cli-mcp-surface-audit 报告证实 runner 已建成并完成 282/243 全量执行 |
| D1 load_workspace_caches SQL 注入修复（移除 dual-write collection 参数） | 废弃 | .qoder/plans/T-1788425319705-review-remediation-20260903.md | R2 撤销「同步读」需求；且当前代码 load_workspace_caches 已不存在（dual-write 面随 daemon 化退场） |
| D2 dual-write reader 改用 query() 保持 schema 同步 | 废弃 | .qoder/plans/T-1788425319705-review-remediation-20260903.md | 同上，dual-write reader 已不存在 |
| D3 构建后自动 e2e 矩阵自检 | 待核验 | .qoder/plans/T-1788425319705-review-remediation-20260903.md | 计划无完成标记；scripts/e2e_matrix_check.py 当前未检索到 |
| D4 types_cw.py 补 daemon_config 重导出 | 待核验 | .qoder/plans/T-1788425319705-review-remediation-20260903.md | types_cw.py 当前仓库不存在（可能已移除/改名），无法确认 |
| D5 SDK 公共面不重导出 server_mcp（显式拒绝） | 已实现 | .qoder/plans/T-1788425319705-review-remediation-20260903.md | 设计决策：R1 建议拒绝 + 用户批准，已写入 plan（属约定落地） |
| FD-1 worker-first bootstrap lease 启动契约（路径键先于 ID） | 待核验 | .qoder/plans/P0-L_bootstrap_lease_worker-first_整改_b2867e21.md | 计划已批准进入执行，无完成标记；代码存在「P0-L R1 worker-first claim 门禁」等部分相关实现，无法逐 FD 对应 |
| FD-2 bootstrap session 与 pki 落盘时序约定 | 待核验 | .qoder/plans/P0-L_bootstrap_lease_worker-first_整改_b2867e21.md | 同上 |
| FD-3 P0-L 状态机拆 pki/bootstrap 两域 | 待核验 | .qoder/plans/P0-L_bootstrap_lease_worker-first_整改_b2867e21.md | 同上 |
| FD-4 bootstrap 失败证据与重试决策支持 | 待核验 | .qoder/plans/P0-L_bootstrap_lease_worker-first_整改_b2867e21.md | 同上 |
| MCP 工具自动注册框架（模块化 tools_*.py + register_all，消除 244 个手工包装） | 已实现 | .qoder/plans/MCP自动注册框架重构_303348da.md | 代码核验：mcp_server.py `from .tools import register_all`；server/tools/ 下 15 个 tools_*.py 模块存在 |
| task.report 退出码语义对齐（rc=0 仅持久化成功；校验失败 rc=2；ignored_paths 不影响 rc） | 已实现 | .specs/backlog-46-report-rc-semantics/spec.md；.specs/backlog-46-report-rc-semantics/tasks.md | tasks.md S1-S3 全部 [x]，含 2026-11-16 验收记录（S1 补测 rc=0） |
| registry 同根多注册解析层消歧（authority capture 优先，fail-closed） | 未开发 | .trae/documents/open-tasks-export-20261129.md | 任务卡 open/queued，进度 0/5 |
| _WIN32_BREAKAWAY_FALLBACK_ERRORS 收窄为 {801} | 未开发 | .trae/documents/open-tasks-export-20261129.md | 任务卡 open/queued，进度 0/2（与 close-actor 调查为同一任务 T-1795947803585-13de2d74） |
| WMI 中介 cmd 包装多层引号边界测试加固 | 未开发 | .trae/documents/open-tasks-export-20261129.md | 任务卡 open/queued，进度 0/3 |
| build_graph 两阶段 jsonl 流水线（REQ-01~04：并行解析 + 批量导入） | 已实现 | .trae/documents/daemon-build-graph-jsonl-pipeline-handoff.md；.trae/documents/daemon-build-graph-jsonl-pipeline.md | REQ-01~04 均标 ✅ 完成（代码+编译通过） |
| 流水线配置面 BuildPipelineConfig（daemon.toml 四项） | 未开发 | .trae/documents/daemon-build-graph-jsonl-pipeline-handoff.md | 文档明确 ❌ 未做（目标符号尚不存在） |
| 流水线单测与全量回归（REQ-06） | 部分实现 | .trae/documents/daemon-build-graph-jsonl-pipeline-handoff.md | 🔄 进行中：build_journal 5 测试过；commit_batch/import_shards 测试与全量回归未做 |
| A1 服务端证书启动时自动重签 + 运行期告警 | 已实现 | .trae/documents/cert-auto-renewal-and-rotate-ca.md | 代码核验：pki_api.rs `SERVER_CERT_RENEW_THRESHOLD_DAYS`/`server_cert_needs_renewal`（注释引 §9.34 A1） |
| A2 服务端证书运行期热替换 | 未开发 | .trae/documents/cert-auto-renewal-and-rotate-ca.md | 文档明确「本批不做，另行评审后另行开工」 |
| B Python 客户端证书自动 renew（cert-status + _maybe_auto_renew） | 已实现 | .trae/documents/cert-auto-renewal-and-rotate-ca.md | 代码核验：daemon_client.py `_maybe_auto_renew`、`CLIENT_CERT_RENEW_THRESHOLD_DAYS`（§9.34 B） |
| C rotate-ca 双 CA 窗口（prepare/commit/status） | 已实现 | .trae/documents/cert-auto-renewal-and-rotate-ca.md | 代码核验：http_server.rs `previous_ca_fingerprint_sha256`、pki_api.rs `load_previous_ca`/ca-previous/ 流程 |
| 8 个 CLI 接线缺陷修复（含 evolution 改接 evolution_frequency） | 已实现 | .trae/documents/fix-9-cli-5-mcp-defects.md | 代码核验：cli/main.py:901 已映射 `function_change_frequency → evolution_frequency` |
| 7 个缺失 RPC handler 新增（C1-C7） | 已实现 | .trae/documents/fix-9-cli-5-mcp-defects.md | 代码核验：dispatch.rs 已注册 find_symbols_at_lines/rebuild_fts_index/get_project_dashboard/task.get_changed_files/gc_archive/detect_clones/list_rollback_configs |
| 5 个 MCP 缺陷修复（B1-B6：guardrule_id、gc_policy workspace UPSERT 等） | 已实现 | .trae/documents/fix-9-cli-5-mcp-defects.md | 代码核验：admin_handlers.rs gc_policy UPSERT `ON CONFLICT(workspace_id)`；同批 A1/C1-C7 均已落地 |
| guardrail NULL rule_id 审计脏数据清理（权威库 1 行） | 待核验 | .trae/documents/fix-9-cli-5-mcp-defects.md | 一次性数据清理动作，文档无完成标记 |
| cli:daemon:bridge 重分类为 EXPECTED_ERROR（不改代码） | 已实现 | .trae/documents/fix-9-cli-5-mcp-defects.md | 审计重分类决策：E_BRIDGE_TOKEN_MISSING + rc=1 为设计行为 |
| config.py v1 socket/pipe endpoint 与 bridge 解析符号清理 | 已实现 | .trae/specs/remote-legacy-socket-residue/spec.md；.trae/specs/remote-legacy-socket-residue/tasks.md | tasks.md S1/S4/S5 全部 [x]，含 grep 残留闸门验收 |
| systemd unit 生成器与刷新脚本改 HTTPS（--http-bind） | 已实现 | .trae/specs/remote-legacy-socket-residue/tasks.md | S2/S3 全部 [x]，pytest 通过 |
| 跨 OS 写治理实机测试用例（TestS3RemoteCrossOsWriteGovernance，env-gated） | 已实现 | .trae/specs/s4-06-d4-write-governance/tasks.md；.trae/specs/s4-06-d4-write-governance/checklist.md | T2 [x]；无 remote env 门禁 50 passed / 2 skipped |
| A 方向实机取证（Windows 客户端 → WSL daemon） | 部分实现 | .trae/specs/s4-06-d4-write-governance/tasks.md；.trae/specs/s4-06-d4-write-governance/checklist.md | 已执行但 FAIL（E_WRITE_STALE_BASE），暴露产品缺陷 S4-06-D4-1；新文件对照探针通过 |
| B 方向实机取证（WSL 客户端 → Windows daemon） | 未开发 | .trae/specs/s4-06-d4-write-governance/tasks.md | NOT_EXECUTED（T4 未勾选；A 方向已确认 daemon 侧缺陷，按 spec §7 停止） |
| 写治理 E_WRITE_STALE_BASE 产品缺陷（S4-06-D4-1）修复 | 待核验 | .trae/specs/s4-06-d4-write-governance/spec.md | 缺陷已登记（evidence JSON defects_found），修复状态文档未载 |
| D4 证据 JSON 落盘 + ADR §17.4/§17.5 与 backlog §38.4 文档收口 | 已实现 | .trae/specs/s4-06-d4-write-governance/tasks.md | T5/T6 [x]，如实记录 BLOCKED、未写 PASS |
| S4-06-D4 独立 Reviewer verdict 与 adjudication | 未开发 | .trae/specs/s4-06-d4-write-governance/checklist.md；.trae/specs/s4-06-d4-write-governance/tasks.md | checklist/T8 末两项未勾选（需新 session） |
| tests/_prereq_guard.py 统一前置守卫 + 单测 | 已实现 | .trae/specs/c7-daemon-prereq-guard/checklist.md；.trae/specs/c7-daemon-prereq-guard/tasks.md | checklist 全勾，18 passed，反例仍红 |
| 16 个测试文件接入守卫（daemon spawn 族 9 + native 构建族 6 + conftest） | 已实现 | .trae/specs/c7-daemon-prereq-guard/checklist.md | before/after 对比无 passed→skipped，恒红迁移为 skip |
| backlog §7.5 更新 + §12 新增（守卫 API/接入矩阵/计数/反例） | 已实现 | .trae/specs/c7-daemon-prereq-guard/checklist.md | checklist 全勾 |
| C7 治理闭环（reviewer verdict pass → adjudicator apply/close → commit caed78b） | 已实现 | .trae/specs/c7-daemon-prereq-guard/checklist.md | V-9c1bbf02414832eb8e016182，commit caed78b（18 files） |
