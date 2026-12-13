# Stage1 提取：C3-daemon-hang-mcp

处理文件数：16

## 已处理文件

- .design/daemon-workspace-test-hang/requirements-brief.md
- .design/daemon-workspace-test-hang/mindmap.md
- .design/daemon-workspace-test-hang/flowchart.md
- .design/daemon-workspace-test-hang/symbol-anchor.md
- .design/daemon-workspace-test-hang/contracts.md
- .design/daemon-workspace-test-hang/design-gate.md
- .design/daemon-workspace-test-hang/ac-map.md
- .design/daemon-workspace-test-hang/task-map.md
- .design/daemon-workspace-test-hang/scope-revision-e7.md
- .design/daemon-workspace-test-hang/u05-closure.md
- .design/mcp-identity-wiring/requirements-brief.md
- .design/mcp-identity-wiring/symbol-anchor.md
- .design/mcp-identity-wiring/flowchart.md
- .design/mcp-identity-wiring/contracts.md
- .design/mcp-identity-wiring/ac-map.md
- .design/mcp-identity-wiring/task-map.md

## 功能点

| 功能点 | 状态 | 来源文档 | 备注/证据 |
| --- | --- | --- | --- |
| daemon::workspace 并行测试 hang 修复（根因 H5＝夹具构造期对 task DB 全量 SHA-256；方案 D+＝workspace.rs 构造函数 `#[cfg(test)]` 兜底） | 部分实现 | .design/daemon-workspace-test-hang/requirements-brief.md；symbol-anchor.md；contracts.md；design-gate.md；scope-revision-e7.md；ac-map.md；task-map.md | 根因已定案（probe 法 99.87%、差分法 99.97%），D+ 经主理人裁决定案（v2.5/v2.7）；代码核验 rust_ext/src/daemon/workspace.rs:2147 `#[cfg(test)]` 分支与 :4956 契约测试 `task_db_fingerprint_is_nonempty_hex_when_env_set` 已存在（ac-map v2.7 勘误亦确认）；但模块级/全量验收（AC-2-1、AC-3-3）与卡 T-1795956932379-8a5cda68 关单在文档中无完成记录（建单时 open，step#1 曾因 target_file 校验阻塞） |
| 三锚点计时插桩观测设施（`CALLWARDEN_WSHANG_PROBE` 环境变量开关，默认关闭） | 已实现 | .design/daemon-workspace-test-hang/symbol-anchor.md；contracts.md（C1）；scope-revision-e7.md（§7.1） | 插桩 +229 行独立提交 8efea3c；文档结论「可复现观测设施得以保留（默认关闭、已验证无输出）」 |
| 量化归因与缩放/反事实实验（主因 H5 占比核算） | 已实现 | .design/daemon-workspace-test-hang/contracts.md（C2）；ac-map.md（AC-0-2） | 文档结论性陈述：主因 H5 ≥99% 达成（99.97%） |
| 护栏回归与模块级/全量验收（AC-G1..G4、AC-2-1「over 60 seconds == 0」、AC-3-3） | 待核验 | .design/daemon-workspace-test-hang/ac-map.md；contracts.md（C4-C6） | 文档只定义 AC 与必过要求，无执行/通过记录 |
| 生产 daemon 启动 O(DB size) 指纹哈希改造（O-06 独立卡，甲/乙/丙/丁四方案待裁决） | 部分实现 | .design/daemon-workspace-test-hang/design-gate.md；scope-revision-e7.md；ac-map.md（v2.7 勘误） | 主理人裁决「立卡但不在本卡」；ac-map v2.7 勘误（2026-11-30 15:19）显示 executor-hang 在 O-06 step#5 执行中，最终结果未记录 |
| dispatch.rs 键化缓存（M1 方案，构建期一次性指纹） | 废弃 | .design/daemon-workspace-test-hang/scope-revision-e7.md；design-gate.md | dispatch.rs 在本卡不可达（target_file 完全相等校验），M1 作废、仅作 O-06 参考；由 D+ 替代 |
| 指纹契约文档改造（verify_authority 契约声称已落地但全仓 0 处实现） | 未开发 | .design/daemon-workspace-test-hang/scope-revision-e7.md（§5） | 文档明确 verify_authority 从未实现、消费方任务树未兑现；需改造指纹契约文档，无改造完成记录 |
| target_file 完全相等校验的治理能力（建议 contract-revise 支持修改 step.target_file 或新增 task step-retarget 子命令） | 未开发 | .design/daemon-workspace-test-hang/scope-revision-e7.md（§8bis.5） | 文档列为「建议、待 O-06 处理」，无实现记录 |
| （设计工件，无独立功能点） | - | .design/daemon-workspace-test-hang/mindmap.md；flowchart.md | R1 思维导图与定位流程图：表征→假设→观测→修复→验收流程，结论与 R0/R3 一致 |
| （执行/验证记录，无独立功能点） | - | .design/daemon-workspace-test-hang/u05-closure.md | U-05 结清确认（T6-02 计数引用核实）并沉淀 E10「引用外部证据前按路径实查」规则 |
| MCP lease 家族 identity 装配修复（lease_acquire，消除 executor 经 MCP 租约必失败 E_IDENTITY_INCOMPLETE／110 分钟空转） | 已实现 | .design/mcp-identity-wiring/requirements-brief.md；contracts.md（C1-C4）；ac-map.md（AC-01-x）；task-map.md（§8.3） | T1 卡 T-1795907559955-209aa40c 两步提交 0eabd72、4b92acf 已入 master（文档记录） |
| MCP collab 家族 identity 装配修复（append_evidence/submit_verdict/task_remediation_create/task_step_resolve，T2） | 已实现 | .design/mcp-identity-wiring/requirements-brief.md；contracts.md（C5-C7）；task-map.md（§8.6.3）；flowchart.md | 文档成文时（2026-11-29）T2 未落地、未决项 O3 open；代码核验 server/tools/tools_collab.py 四工具均已装配嵌套 identity（submit_verdict:272、append_evidence:346、task_remediation_create:403、task_step_resolve:458） |
| agent_instance_id 前向兼容参数（新增可选，空值不传键、与 CLI `--agent-instance-id` 同语义） | 已实现 | .design/mcp-identity-wiring/contracts.md（C3）；flowchart.md；requirements-brief.md | 随 T1 提交 0eabd72；tools_collab.py 与 lease 工具均含 identity_agent_instance_id 形参 |
| lease_renew/lease_release holder 校验转生效（原静默弱化） | 已实现 | .design/mcp-identity-wiring/requirements-brief.md（同型面清单）；flowchart.md（§2） | T1 范围（4b92acf 已入 master）；flowchart 标注「T1 已修：lease.renew/release，X2 可命中」 |
| daemon 扁平回退方案（方案 B）／仅改 daemon 默认值（方案 C） | 废弃 | .design/mcp-identity-wiring/requirements-brief.md（§5） | 文档明确否决：B 破坏 daemon 契约一致性，C 造成 CLI/MCP 双源漂移 |
| work_next_job 静默 skip SUSPENDED worker 缺陷修复（T3，adjacent） | 已实现 | .design/mcp-identity-wiring/task-map.md（§8.6.4）；requirements-brief.md（§7） | T3 卡 T-1795908800942-1130452c 提交 1883ebc，实测 56 passed、联合 189 passed（文档记录） |
| 孪生测试文件成对申报约定（C-1，跨 feature 通用防线） | 已实现 | .design/mcp-identity-wiring/task-map.md（§9） | 由 D-3 教训（STAGED/UNSTAGED 统计遗漏未跟踪孪生测试文件）沉淀，文档记录为跨 feature 通用防线 |
| （设计工件，无独立功能点） | - | .design/mcp-identity-wiring/symbol-anchor.md；flowchart.md | R2 锚定报告（E1-E15 定位缺陷在 CLI 组装、daemon parse_action_identity 校验）与 R1 流程图（修复后 lease_acquire 全异常分支 X1-X8） |

## 备注

- 判定依据优先级：文档内部状态标记 > 文档结论性陈述；docs/design/implementation-status.md 更新于 2026-09-29，早于两张特性卡（2026-11-29），未覆盖本批次，仅作背景参考。
- 两处关键状态做了只读代码核验（未修改任何文件）：workspace.rs 的 D+ 修复与指纹契约测试已存在；tools_collab.py 四个 collab 工具的嵌套 identity 装配已存在（T2 在文档中无完成记录，按代码核验判为已实现）。
- 功能点合计 15 项：已实现 8、部分实现 2、未开发 2、废弃 2、待核验 1；另有 3 行无独立功能点的工件/记录类文档。
