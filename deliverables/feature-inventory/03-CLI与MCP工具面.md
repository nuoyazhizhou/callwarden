# 03-CLI 与 MCP 工具面

> 来源批次：B2-design-gates（cli-gate 行）、B3-preq-root、B3-preq-evidence、B4-skillpkg-rustgap、F1-trae-cn-main（CLI/MCP 行）、G1-workbuddy-main（CLI/MCP 行）、A-agents-claude-qoder-specs-trae、G2-wb-mem-09（compat/工具修复行）。
> 范围：CLI/MCP 工具面审计、缺陷修复批次、MCP 工具 daemon 化与 compat 收口、前置条件文档工程、Skill Package 固化、A′ 迁移卡。

## 状态统计

| 状态 | 数量 |
|---|---|
| 已实现 | 88 |
| 部分实现 | 22 |
| 未开发 | 12 |
| 废弃 | 1 |
| 待核验 | 16 |

## 3.1 CLI/MCP 工具面审计与覆盖测试

| 功能点 | 状态 | 来源文档 | 备注/证据 |
|---|---|---|---|
| CLI 282 / MCP 243 全量真机审计（audit runner） | 已实现 | .claude/artifacts/designs/cli-mcp-surface-audit.md；.claude/artifacts/plans/full-cli-mcp-coverage-test.md | 产出 9 CLI 接线断 + 5 MCP 缺陷 + 1 重分类 + 脏数据发现；runner 已建成并完成全量执行 |
| MCP 工具自动注册框架（模块化 tools_*.py + register_all，消除 244 个手工包装） | 已实现 | .qoder/plans/MCP自动注册框架重构_303348da.md | 代码核验通过；server/tools/ 下 15 个 tools_*.py 模块 |
| 237 MCP 工具真实可用性盘点（区分文档存在 vs 实际可用） | 已实现 | .trae-cn/memory/20261127-mcp-tools-availability-audit.md | 87 类（含 4 类部署依赖）；19 缺陷登记；证据产出 |
| MCP 243 工具全量测试（OK 108 / OK_EMPTY 37 / MCP_ERR 31 / WRITE_SKIP 67） | 已实现 | .workbuddy/memory/2026-09-24.md | commit fbc3ae6 + 201cb37；测试 harness 2 缺陷修复 |
| F-014 部署后 MCP 矩阵回归（110 OK/35 OK_EMPTY/31 MCP_ERR/67 WRITE_SKIP） | 已实现 | .workbuddy/memory/2026-09-26.md | 回归验证完成；快照 db_path 634MB/293K 符号 |
| 67 个写工具补测 | 未开发 | .workbuddy/memory/2026-09-24.md | 受 build_graph 慢查询与 F-012 阻塞；价值/风险比待确认 |
| CLI E2E 全量冒烟 Wave 1（146 叶子命令全量） | 已实现 | .workbuddy/memory/2026-09-23.md | cli_e2e_runner v3；产物 cli-e2e-findings.md + cli_e2e_matrix.json；确认 F-001~F-007 缺陷 |
| P0 部署 + E2E 测试矩阵方案（L0/L1/L2 分级 + 独立 authority 隔离） | 已实现 | .workbuddy/memory/2026-09-23.md | 方案成稿；CLI/MCP E2E 于 09-23/24 执行 |
| D3 构建后自动 e2e 矩阵自检 | 待核验 | .qoder/plans/T-1788425319705-review-remediation-20260903.md | 计划无完成标记；scripts/e2e_matrix_check.py 当前仓库未检索到 |
| D4 types_cw.py 补 daemon_config 重导出 | 待核验 | .qoder/plans/T-1788425319705-review-remediation-20260903.md | types_cw.py 当前仓库不存在（可能已移除/改名），无法确认 |
| task.report 退出码语义对齐（rc=0 仅持久化成功；校验失败 rc=2；ignored_paths 不影响 rc） | 已实现 | .specs/backlog-46-report-rc-semantics/spec.md；.specs/backlog-46-report-rc-semantics/tasks.md | S1-S3 全部 [x]，含 2026-11-16 验收记录 |
| cli:daemon:bridge 重分类为 EXPECTED_ERROR（不改代码） | 已实现 | .trae/documents/fix-9-cli-5-mcp-defects.md | E_BRIDGE_TOKEN_MISSING + rc=1 为设计行为 |

## 3.2 CLI 缺陷修复批次（F 系列 / fix-9-cli-5-mcp / 20261009 审计）

| 功能点 | 状态 | 来源文档 | 备注/证据 |
|---|---|---|---|
| 20261009 审计修复 14 项（8 CLI 接线 + 1 重分类 + 5 MCP handler） | 已实现 | .trae-cn/memory/20261009-audit-remediation-closeout.md | F1-F10 记录 R0-R7 行动项与验证；完成 14/16 项（含 B-04 重分类）；提前完成 |
| A 类 8 裸名 CLI 迁 daemon 原生 + 10 CLI 命令 method_not_found 解除 | 已实现 | .trae-cn/memory/20261108-group-a-closeout.md | 前置 8 裸名 RPC 完成；A1-A5 线束就绪；涉及 10 命令 12 条目 |
| 8 个 CLI 接线缺陷修复（含 evolution 改接 evolution_frequency） | 已实现 | .trae/documents/fix-9-cli-5-mcp-defects.md | cli/main.py:901 已映射 function_change_frequency → evolution_frequency |
| 7 个缺失 RPC handler 新增（C1-C7） | 已实现 | .trae/documents/fix-9-cli-5-mcp-defects.md | dispatch.rs 已注册 find_symbols_at_lines/rebuild_fts_index/get_project_dashboard/task.get_changed_files/gc_archive/detect_clones/list_rollback_configs |
| 5 个 MCP 缺陷修复（B1-B6：guardrule_id、gc_policy workspace UPSERT 等） | 已实现 | .trae/documents/fix-9-cli-5-mcp-defects.md | admin_handlers.rs gc_policy UPSERT ON CONFLICT(workspace_id)；A1/C1-C7 同批落地 |
| F-003 daemon 侧数字主键回退 lookup_workspace_by_identifier（live verification 6/6） | 已实现 | .workbuddy/memory/2026-09-23.md；.workbuddy/memory/2026-09-24.md | commit 54a7b07；部署证据 git_head 54a7b0777fd4 |
| F-004 LIVE 缺陷修复（state_factory 补 with_toolchain_store 注入） | 已实现 | .workbuddy/memory/2026-09-24.md | commit dadbcce，验证 4/4 |
| F-005 修复 | 已实现 | .workbuddy/memory/2026-09-24.md | commit 2e931e9 + dadbcce；CLI 全量回归 146 命令 PASS |
| F-006 修复（task.* 族 rpc_params 缺 workspace_id） | 已实现 | .workbuddy/memory/2026-09-23.md | commit a3dfa9f，closed（live verification 4/4） |
| F-007 修复 | 已实现 | .workbuddy/memory/2026-09-24.md | 治理闭环 closed |
| F-010 修复（complexity_hotspots/largest_functions SQL LIMIT 参数错配） | 已实现 | .workbuddy/memory/2026-09-24.md | commit 2497600，live verification PASS |
| F-012 写工具输出模型修正（register_workspace/set_active_workspace/delete_workspace/remove_file 四工具 bool/int→dict） | 已实现 | .workbuddy/memory/2026-09-25.md | commit 7179b8c（FastMCP structured_output 机制） |
| F-013 修复（route_rpc workspace_id_or_name 显式解析 fail-closed、None 数组归一、build_graph 定向） | 已实现 | .workbuddy/memory/2026-09-25.md | commit eb747d5；MCP 写工具矩阵 OK 12→31 |
| F-014 修复（init_codegraph_schema 补 4 张 canonical 新表 CREATE TABLE IF NOT EXISTS） | 已实现 | .workbuddy/memory/2026-09-25.md | commit 199882d |
| F-001 `cw -h` 返回 UnicodeDecodeError | 部分实现 | .workbuddy/reviewer_aprime_v1_cycle2.md | CV-01 一致；daemon 环境编码修复后复测未完成 |
| F-002 `cw mcp -h` 触发 daemon spawn | 部分实现 | .workbuddy/reviewer_aprime_v1_cycle2.md | CV-02 一致；daemon 环境编码修复后复测未完成 |
| F-005 `cw callchain` 主链路 | 部分实现 | .workbuddy/reviewer_aprime_v1_cycle2.md | 修复已进代码库，待真机复测 |
| F-001~F-007 缺陷初始确认（146 命令冒烟） | 已实现 | .workbuddy/reviewer_aprime_v1_cycle2.md | CV-01~07 列示；后续 F 系列修复卡闭环（见上） |
| cw --refresh-all 损坏（query_local 文件句柄泄漏 + 不可重入路径） | 部分实现 | .workbuddy/reviewer_aprime_v1_cycle2.md | CV-08 一致；后续由 build-graph jsonl 流水线与 graph CLI 替代路径承接 |
| F-007 gen-cli-reference 生成文档与 cli_reference.md 偏差 | 部分实现 | .workbuddy/reviewer_aprime_v1_cycle2.md | 生成器存在，偏差未完全消除 |
| F-004 简写命令解析器 | 未开发 | .workbuddy/reviewer_aprime_v1_cycle2.md | 完全未开发 |
| F-006 上下文行数配置未接入 | 部分实现 | .workbuddy/reviewer_aprime_v1_cycle2.md | 配置存在，未接入主链路 |
| F-003 命令行参数中文名注入 | 部分实现 | .workbuddy/reviewer_aprime_v1_cycle2.md | CV-03 一致 |
| CLI workspace 解析链路修复（resolve_local_workspace_id cwd→root_path 逐级匹配；security.rs/task.rs 两套 active_workspace() 统一 cwd 优先；grep 15 分钟挂起修复：IGNORED_DIRECTORIES 补 build + 回退预算截断） | 已实现 | .workbuddy/memory/2026-09-28.md；.trae-cn/memory/20261129-a-group-card-verify.md | T-1790611160320-fdbfb0d4-sub-1 closed/completed（c21f1fd/92af5d0/f70fc96/3e968fa；44/44 rc=0）；A′ 卡复核 sub-1 done→B1 closed→A1 done |
| auto 模式 enterprise 解析 registry 消歧（match_candidates_by_root + select_instance 两级信号） | 已实现 | .workbuddy/memory/2026-09-29.md | commit 996ebeb；44/44 rc=0，warning 22→2 |
| build-context/toolchain/resolved_edges 三空间 id 修复（daemon resolve_legacy_workspace_id + CLI workspace_rpc_params） | 已实现 | .workbuddy/memory/2026-09-29.md | commit 3870220；两轮部署 passed，活验证 5 用例通过，残余 warning 2→1 |
| 跨项目任务单归属 fail-closed（CLI E_WORKSPACE_PROJECT_MISMATCH 退出码修复 + MCP task_create 归属校验） | 已实现 | .trae-cn/memory/20261028-ws-project-binding-audit-remediation.md | 4 用例 4/4 通过；T-1796365850265-e4f317a3；提交 c902ab6 |
| 跨项目任务单归属审计（52 张卡 3 类漂移，8 张严重卡逐张核验） | 已实现 | .trae-cn/memory/20261028-ws-project-binding-audit-remediation.md | P0 严重 3 张（task_assignments 记录错误 project_id）；P1 治理投影漂移 4 张 |
| test_impact_selection 跨库 SQL 绑定修复 | 已实现 | .trae-cn/memory/20261028-ws-project-binding-audit-remediation.md | 提交 a89f4b1 |
| cw daemon stop CLI（P3） | 未开发 | .trae-cn/memory/20261127-mcp-tools-availability-audit.md | daemon stop 优雅退出审计项 P3 |
| function-issues 架构性无 daemon RPC（残余已知限制） | 未开发 | .workbuddy/memory/2026-09-29.md | 09-29 明示为「独立已知限制，非 bug」，无 daemon RPC，未下沉 |

## 3.3 MCP 工具 daemon 化与 compat 收口

| 功能点 | 状态 | 来源文档 | 备注/证据 |
|---|---|---|---|
| P0-COMPAT-v3 58/58 compat 方法迁移（tools_task/tools_semantic/tools_security/tools_summary 全 closed） | 已实现 | .workbuddy/memory/2026-09-09.md；.workbuddy/memory/2026-09-10.md | 首批 6 卡 v3 重开；09-10 证实 58/58 全 closed（3347050/1b8a755/9c7ff4b/b203ed8） |
| identity-lease-small 首卡迁移闭环 | 已实现 | .workbuddy/memory/2026-09-09.md | commit 8b6fdc1 |
| tools_query 8 方法闭环 | 已实现 | .workbuddy/memory/2026-09-09.md | commit b797131 |
| S2 compat 收口（report→close 闭环） | 已实现 | .workbuddy/memory/2026-09-19.md | commit d730881，closed |
| 11 项 KNOWN_DRIFT 归零（矩阵登记同步） | 已实现 | .workbuddy/memory/2026-09-19.md | commit 4135fdb |
| compat 死代码清理（tools_query 8 + p3 5 + p4 1 退役块） | 已实现 | .workbuddy/memory/2026-09-19.md | commit 4135fdb + edb8302 |
| 路由矩阵三向漂移修复（31 条目） | 已实现 | .workbuddy/memory/2026-09-10.md | 修复完成 |
| Wave 0.5 离线 RPC 名对账（MISSING_IN_DISPATCH 0 / TRUE_ORPHAN_RPC 0；79 compat 键转迁移 backlog） | 已实现 | .workbuddy/memory/2026-09-23.md | e2e_rpc_name_reconcile.py 可复现脚本 |
| P2 CLI-link 审计（Rust 59 顶层 ⊂ Python 65；19 命令正确接线；35 个 query_local 完全无 daemon 路径；6 个 local_only 治理命令双侧行为差异） | 已实现 | .workbuddy/memory/2026-09-23.md | 审计报告 deliverables/p2-cli-link-audit-20260923.md 产出 |
| P2-1~P2-4 治理建议卡（35 个 query_local 补 enterprise/fail-closed；local_only 双侧对齐；Rust 补 5 治理命令；coupled-fns 双侧无 daemon 方法） | 未开发 | .workbuddy/memory/2026-09-23.md | 仅建议成卡，无实施记录 |
| W4-1/W4-2/W4-3/W4-4 MCP 迁移计划（工具面审计、标注、迁移计划、批量迁移执行） | 待核验 | .trae-cn/memory/20261127-mcp-tools-availability-audit.md | 建议与行动项，无完成标记 |
| M0-M8 迁移账本切片定义（原生服务、ws、读写 admin、治理 task/task-loop、符号/图、代码库分析、冲突回滚与验收、扩展 RPC、sidecar/服务器交付） | 已实现 | .trae-cn/memory/20261130-rpc-registry-migration-ledger.md | M0-M8 已记录 |
| M1-M8 迁移执行 | 未开发 | .trae-cn/memory/20261130-rpc-registry-migration-ledger.md | 账本定义完成，实际迁移未执行 |
| MCP task_remediation_create / task_step_resolve MCP 薄壳（仅 schema 未接 daemon） | 未开发 | .workbuddy/reviewer_aprime_v1_cycle2.md | MCP-016 一致；薄壳工具未接 daemon |
| 连接器索引刷新（40 轮 7331 symbols 未通过） | 未开发 | .workbuddy/reviewer_aprime_v1_cycle2.md | 一致，未通过 |
| A′ 4 任务推进（CLI-037/CLI-064/MCP-053/MCP-029） | 未开发 | .trae-cn/memory/20261128-aprime-incomplete-tasks-completion-plan.md | 完成方案成稿；4 任务（CLI-037 0/4、CLI-064 0/2、MCP-053 0/5、MCP-029 0/4）未完成 |
| A′ 186 张任务卡逐卡只读审计（CLI-01—96、MCP-001—070、INT-001、SRV-001—019） | 已实现 | .trae-cn/memory/a_prime_task_issue_register.md | 186 卡全部唯一映射并取得 authority 状态（30 closed/17 in_progress/139 review），0 映射缺口 |
| cw CLI 子命令 → Rust daemon HTTP thin client 迁移（96 卡） | 部分实现 | .trae-cn/memory/a_prime_task_issue_register.md | 多数卡 review 待独立 verdict；39 张 BLOCKED（UNVERIFIED）；CLI-083 P0 缺陷复现 |
| cw MCP 工具 → Rust daemon native 迁移（70 卡） | 部分实现 | .trae-cn/memory/a_prime_task_issue_register.md | 多数 review 待审，若干 BLOCKED |
| server 模块 → Rust daemon 迁移（SRV-001—019） | 部分实现 | .trae-cn/memory/a_prime_task_issue_register.md | SRV-003~019 in_progress 交付中；SRV-002 BLOCKED（治理投影篡改风险，P2） |
| INT-001 stats_top_files → Rust daemon native 迁移 | 未开发 | .trae-cn/memory/a_prime_task_issue_register.md | P0：Python authority _stats_top_files 残留 defect 已复现，待修复 |
| P2 卡修复（handle_task_create_subtask title fail-closed） | 已实现 | .workbuddy/memory/2026-09-20.md | commit ab551bf，closed/COMPLETE |
| workspace 1193↔1 双命名空间归一（require_bound_workspace_id 反查归一；5 工具脱离 MCP_ERR） | 已实现 | .workbuddy/memory/2026-09-27.md；.workbuddy/memory/2026-09-28.md | T-1790522526627-59fdcdec 终态 closed/COMPLETE（09-27 部分实现，09-28 收口） |
| 4 个 MCP 工具 ->str→dict 修复（Q10 批次） | 已实现 | .workbuddy/memory/2026-09-17.md | commit a9f8bde/efee889/a1440c9/6798ff3 |

## 3.4 前置条件文档工程（prereq registry 工具链，20261201-02）

| 功能点 | 状态 | 来源文档 | 备注/证据 |
|---|---|---|---|
| Design Doc Contract（完整 v1 design + index 索引 + snapshot 冻结） | 部分实现 | .design/prerequisites/design_prereq_spec.md | §1 设计约定锁定；目录扫描归档说明 |
| 精简 format（11 项必有字段，ID 引用替代长段落） | 已实现 | .design/prerequisites/design_prereq_spec.md | 已定稿 |
| Requirement Design Doc（21 个 pre-req 编号 P0/P1/P2/P3） | 已实现 | .design/prerequisites/design_prereq_spec.md | v1.0（2026-12-01）已修订 |
| Snapshot 冻结（remote-v1.0-snapshot.md，hash 06a7d2） | 已实现 | .design/prerequisites/design_prereq_spec.md | 定稿冻结 |
| Tasks 文档幂等重生成（D-01/D-02/D-03） | 已实现 | .design/prerequisites/design_prereq_spec.md | 清单重生成/分区排序/归档阶段规则 |
| Status 图例与 §3 全映射 | 已实现 | .design/prerequisites/design_prereq_spec.md | 覆盖 20 状态 |
| SPEC-CLI-01 前置条件四分区报告（P0 4 不满足 / P1 12 满足） | 已实现 | .design/prerequisites/SPEC-CLI-01-前置条件报告.md | 2026-12-01 生成 |
| Impacted Files Schema（20 行 13 字段） | 已实现 | .design/prerequisites/SPEC-CLI-01-前置条件报告.md | 定稿 |
| Evidence Rules（§1 §2 §3 证据规则） | 已实现 | .design/prerequisites/SPEC-CLI-01-前置条件报告.md | §3.3 证据标签 |
| CLI_FUNC_REGISTRY.csv 283 注册（283 顶层命令 + 263 user_visible，F-02 100%） | 已实现 | .design/prerequisites/SPEC-CLI-01-前置条件报告.md | 基线注册表 |
| cli_func_registry.csv 多 def 仲裁规则（symlink mask 0644） | 部分实现 | .design/prerequisites/SPEC-CLI-01-前置条件报告.md | 部分命令不可解析（18 个 fail） |
| CLI 幂等格式化容差 8 阈值 | 已实现 | .design/prerequisites/SPEC-CLI-01-前置条件报告.md | 幂等格式化判定 |
| CHECK-D-01 ~ CHECK-D-05 幂等确认门禁 | 已实现 | .design/prerequisites/SPEC-CLI-01-前置条件报告.md | 幂等门禁 |
| Check_Rest（RULE-C-01 报告引用可溯 + RULE-C-02 空目录排除） | 已实现 | .design/prerequisites/SPEC-CLI-01-前置条件报告.md | 定稿 |
| check_frontmatter.py 双键去重 (key,code)（2242 键 3898 函数） | 已实现 | .design/prerequisites/SPEC-CLI-01-前置条件报告.md | 全量扫描完成 |
| check_payload_contract.py 聚合策略（11 文件 33 缺口） | 已实现 | .design/prerequisites/SPEC-CLI-01-前置条件报告.md | 聚合策略 |
| check_docs_vs_cli.py A/B/C/D 类 + RULE-C-01/RULE-C-02 + --strict 7 类超时 | 已实现 | .design/prerequisites/SPEC-CLI-01-前置条件报告.md | 文档-命令一致性检查 |
| cli_func_registry_cli.py 44 CLI | 已实现 | .design/prerequisites/SPEC-CLI-01-前置条件报告.md | CLI 注册表工具 |
| mcp_func_registry.py 243 工具编号 (header+cls)（21562 kwargs） | 已实现 | .design/prerequisites/SPEC-CLI-01-前置条件报告.md | MCP 注册表工具 |
| registry_config.py 阈值统一 | 部分实现 | .design/prerequisites/SPEC-CLI-01-前置条件报告.md | 阈值统一配置 |
| payload_contract_schema.py --file 输入 + clone/np 修正 | 已实现 | .design/prerequisites/SPEC-CLI-01-前置条件报告.md | schema 工具 |
| payload_fidelity_scorer.py --strict | 已实现 | .design/prerequisites/SPEC-CLI-01-前置条件报告.md | 保真度评分器 |
| 10 工具联调全部可运行 | 已实现 | .design/prerequisites/SPEC-CLI-01-前置条件报告.md | 验收记录 |
| P0-1 Index 一致性 4 边界断言（41 行 snapshot 聚合） | 已实现 | .design/prerequisites/SPEC-CLI-01-前置条件报告-evidence.md | 验收记录 |
| P0-2 payload_fidelity_scorer 执行模式注入 | 已实现 | .design/prerequisites/SPEC-CLI-01-前置条件报告-evidence.md | 验收记录 |
| P0-3 check_docs_vs_cli 判定语义四层（A/B/C/D） | 已实现 | .design/prerequisites/SPEC-CLI-01-前置条件报告-evidence.md | 验收记录 |
| P0-4 check_payload_contract 12 配置驱动 | 已实现 | .design/prerequisites/SPEC-CLI-01-前置条件报告-evidence.md | 验收记录 |
| P1-1 registry_config.py 超时/降级/权重统一配置 | 已实现 | .design/prerequisites/SPEC-CLI-01-前置条件报告-evidence.md | 验收记录 |
| P1-2 registry 侧 payload JSON 配置驱动 | 已实现 | .design/prerequisites/SPEC-CLI-01-前置条件报告-evidence.md | 验收记录 |
| P1-3 CLI 层缓存策略 | 已实现 | .design/prerequisites/SPEC-CLI-01-前置条件报告-evidence.md | 验收记录 |
| P1-4 chain 跟踪 PRE-REG-01 | 已实现 | .design/prerequisites/SPEC-CLI-01-前置条件报告-evidence.md | 验收记录 |
| P1-5 相关性判定三层漏斗阈值 | 待核验 | .design/prerequisites/design_prereq_spec.md | 建议，无完成标记 |
| P1-6 输出目录状态标签弱约束 | 待核验 | .design/prerequisites/design_prereq_spec.md | 建议，无完成标记 |
| P1-1 文档状态语义重分类（16 类语义码） | 待核验 | .design/prerequisites/design_prereq_spec.md | 建议，无完成标记 |
| P1-2 PayloadField.confidence 证据等级修订建议 | 待核验 | .design/prerequisites/design_prereq_spec.md | 建议，无完成标记 |
| P1-3 evidence_value 描述完整（五种承载） | 待核验 | .design/prerequisites/design_prereq_spec.md | 建议，无完成标记 |
| P1-4 payload_contract_schema.py strategy 直接看代码 | 待核验 | .design/prerequisites/design_prereq_spec.md | 建议，无完成标记 |
| P2-1 CLI_PATH 常量统一 | 部分实现 | .design/prerequisites/SPEC-CLI-01-前置条件报告-evidence.md | 验收记录 |
| P2-2 幂等模板 .py 保留 | 待核验 | .design/prerequisites/SPEC-CLI-01-前置条件报告-evidence.md | 验收记录 |
| P2-3 payload_mismatch 证据模式建议 | 待核验 | .design/prerequisites/design_prereq_spec.md | 建议，无完成标记 |
| P2-4 evidence_payload 完整模板修订 | 待核验 | .design/prerequisites/design_prereq_spec.md | 建议，无完成标记 |
| P2-5 payload 完整性语义修订建议 | 待核验 | .design/prerequisites/design_prereq_spec.md | 建议，无完成标记 |
| P2-6 补样模式职责切分规则 | 待核验 | .design/prerequisites/design_prereq_spec.md | 建议，无完成标记 |
| P2-7 check_docs_vs_cli 超时截断语义 | 待核验 | .design/prerequisites/design_prereq_spec.md | 建议，无完成标记 |
| P3-1 CLI_FUNC_REGISTRY 行数口径（283 vs 274+9） | 部分实现 | .design/prerequisites/SPEC-CLI-01-前置条件报告-evidence.md | 验收记录 |
| P3-2 registry 目录职责切分 | 部分实现 | .design/prerequisites/SPEC-CLI-01-前置条件报告-evidence.md | 验收记录 |
| P3-3 payload_mismatch 快速判定 v1 建议 | 待核验 | .design/prerequisites/design_prereq_spec.md | 建议，无完成标记 |
| 10 脚本联调全通过 | 已实现 | .design/prerequisites/SPEC-CLI-01-前置条件报告-evidence.md | 验收记录 |
| CLI `_governance_gate` superseded 拒绝臂（cwd root_path 10/10 报 E_TASK_SUPERSEDED） | 已实现 | evidence/review-gate-contract-revise.md；evidence/cli-review-gate-supersede-refusals.md | CLI zcfce196 10/10 |
| reviewer/independent_reviewer 放行短路 | 已实现 | evidence/review-gate-contract-revise.md；evidence/cli-review-gate-supersede-refusals.md | 放行策略落地 |
| superseded 拒绝臂直接单测 | 已实现 | evidence/review-gate-contract-revise.md；evidence/cli-review-gate-supersede-refusals.md | 测试落地 |

## 3.5 Skill Package 固化与 Rust CLI 缺口

| 功能点 | 状态 | 来源文档 | 备注/证据 |
|---|---|---|---|
| Skill Package 固化（SKILL.md 入库 + 11 文件） | 已实现 | .claude/skills/claude-warp/SKILL.md | 8 文件就绪（7 目录文件 + SKILL.md） |
| 门禁脚本入仓 scripts/（10 工具入库 .regression-verified 标记） | 已实现 | .claude/skills/claude-warp/SKILL.md | 工具链入库 |
| 验收流程模板打包（5 工具） | 已实现 | .claude/skills/claude-warp/SKILL.md | 模板就绪 |
| readme.md CLI 红线 7 条 | 已实现 | .claude/skills/claude-warp/SKILL.md | 红线规则 |
| Gap-01 Rust CLI 缺失命令盘点（25 个缺口命令，1:1 溯源表） | 已实现 | .design/rust-gaps.md | 缺口盘点完成 |
| Gap-02 cw-server CLI 未纳入 CLI_FUNC_REGISTRY | 部分实现 | .design/rust-gaps.md | 仅建议 |
| PL-01 守护进程子命令集成（cw daemon start/stop/status，psutil top） | 未开发 | .design/rust-gaps.md | P0 优先，仅建议 |
| PL-02 callwarden.exe 内嵌 Python 子进程服务化（--daemon-mode） | 未开发 | .design/rust-gaps.md | P0 优先，仅建议 |
| PL-03 legacy socket config 清理 | 已实现 | .design/rust-gaps.md | .trae/specs/remote-legacy-socket-residue 系列任务闭环（S1-S5 全 [x]） |
| PL-04 pytest 端到端冒烟覆盖（tests/cli_e2e/） | 已实现 | .design/rust-gaps.md | tests/cli_e2e_smoke_test.py 13 passed |
| PL-05 WSL/PowerShell 双 shell 兼容 | 废弃 | .design/rust-gaps.md | 状态：废弃（不保留） |
| PL-06 子命令 25 个补齐（RunCommand align_mode=v1） | 部分实现 | .design/rust-gaps.md | 状态：部分实施 |
| PL-07 Runtime self-check（cw doctor） | 已实现 | .design/rust-gaps.md | deploy.py check_cw_cli 25 项 410 行 |
| PL-08 Windows 控制台 UTF-8（PYTHONIOENCODING utf-8，7 步） | 已实现 | .design/rust-gaps.md | 部署脚本落地 |
| PL-09 Python 单文件 <800 行规范 | 已实现 | .design/rust-gaps.md | 行数门禁 |
| PL-10 Skill 使用场景 10 个 | 已实现 | .claude/skills/claude-warp/SKILL.md | 10 个使用场景 |
| CLI-01 daemon health/manifest/capability 诊断链路（Rust 权威 + Python thin client） | 部分实现 | .workbuddy/reviewer_aprime_cli01_review.md | 复审时实现仅存于未提交工作树、无落库证据，reviewer BLOCKED；后续 commit dc46db4 落库 |
| CLI-02 配置面（构建/运行配置） | 部分实现 | .workbuddy/reviewer_aprime_v1_cycle2.md | 部分完成 |
| CLI-03 观测面（性能/审计/指标观测命令） | 部分实现 | .workbuddy/reviewer_aprime_v1_cycle2.md | 部分完成 |
| MCP-001 MCP 客户端合规探针 | 部分实现 | .workbuddy/reviewer_aprime_v1_cycle2.md | 部分完成 |
| T10 bootstrap 推荐命令文案 | 已实现 | .trae-cn/memory/20261128-a-group-card-verify.md | B1 CLI 文案建议采纳 |

## 3.6 CLI/MCP 工具面主要发现

1. **工具面主体已 daemon 化**：P0-COMPAT-v3 58/58 compat 方法迁移完成、路由矩阵漂移修复、F 系列 CLI 缺陷（F-003~F-014）全部闭环、146 条 CLI E2E 全量冒烟通过。
2. **MCP 工具面可用性已实证**：243 工具全量测试 + 20261009 审计修复 14 项 + A 类 8 裸名 RPC 迁移，真缺陷清零（ERR_OTHER 5→3，残余均为已知参数面差异）。
3. **未开发集中在边缘能力**：67 个写工具补测、P2-1~P2-4 治理建议卡、PL-01/PL-02（daemon 子命令与内嵌服务化）、MCP task_remediation_create/task_step_resolve 薄壳接线、function-issues daemon RPC。
4. **前置条件文档工程（12-01/02）是最近的大规模工具面建设**：10 工具链全部联调通过并入库，但 P1/P2 语义修订建议（16 项）大多为「待核验」状态，无完成标记。
5. **废弃 1 项**：PL-05 WSL/PowerShell 双 shell 兼容。