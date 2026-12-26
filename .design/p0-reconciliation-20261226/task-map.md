# 任务对账与接续

按当前仓库 daemon 返回范围，task_list 请求上限 8000，返回 1958 条，唯一 ID 1958 个。以实际状态分桶，未依赖 status_filter。18 条非 closed/reverted 逐单复读投影，8 条已 superseded。按工具、文件名、故障名、标题、描述和六单步骤复查。未发现其他活跃单承担 A/B 的修复范围。HO 只交接，DA 白名单不含外部失败所在文件。所有新卡在写入前须重查同工作区、目标文件和动作，已有相同交付则复用；超时先按精确 ID 回读，不盲重发。

|精确任务|标题|生命周期|工作流|判定|动作|
|---|---|---|---|---|---|
|T-1797300767880-a0067788|[CG-D3-HO] 交接 DA/R4 未完成治理与外部失败修复|open|queued|READY|CLAIM|
|T-1797249165011-e559c380|[CG-D3-SN-RD] 部署并验证 workspace_scan_runs 修复|open|queued|READY|CLAIM|
|T-1797237477509-aff9d8ac|[REQ-15] P3-B cw_context / cw-task-loop opt-in read-only tool output projection and document deduplication|review|review_pending|READY|REVIEW|
|T-1797188374438-fcdaa4ec|[CG-D3-DA] admin 任务写路由双库缺陷修复|in_progress|execution_in_progress|READY|CLAIM|
|T-1797186538480-854078f0|[CG-D3-R4v4] enforce 生产部署与观察期重新起算（v4 合同替代 sub-4）|in_progress|execution_in_progress|READY|CLAIM|
|T-1796654835333-bc0f8c10-sub-1|[CG-D3-R1] 旧库写路径守卫覆盖补齐|superseded|superseded|COMPLETE|NONE|
|T-1796654835333-bc0f8c10-sub-3|[CG-D3-R3] 观察期暂停全量刷新（hook 与规则 1 豁免）|superseded|superseded|COMPLETE|NONE|
|T-1796654835333-bc0f8c10-sub-4|[CG-D3-R4] enforce 生产部署与观察期重新起算|superseded|superseded|COMPLETE|NONE|
|T-1796865992543-9a871154|复核 5 项遗留审查问题（账本崩溃/docstring/F401豁免/snapshot空壳/证据脚本依赖）|open|governance_blocked|BLOCKED|NONE|
|T-1796809247954-b97d410c|功能盘点：10 目录 md 文档功能点状态梳理|open|governance_blocked|BLOCKED|NONE|
|T-1796709870507-9c0d7b08|[ADR-S3] CG-B0：file_instance_map 映射表（G1）|superseded|superseded|COMPLETE|NONE|
|T-1796654835333-bc0f8c10|[ADR-S3] CG-D3：停写旧库观察期与 #6 移库（阶段 3 后置收口）|in_progress|execution_in_progress|READY|CLAIM|
|T-1796181694505-0d118fe8|baseline_backup verify_integrity FTS5 只读校验误判修复（S0 检查点 F-1 整改）|superseded|superseded|COMPLETE|NONE|
|T-1796181677851-2c6887ec|迁移冻结门禁接线 CI（S0 检查点 F-2 整改）|superseded|superseded|COMPLETE|NONE|
|T-1796108999469-6b442af4|[EPIC] architecture-adr-convergence 架构 ADR 收敛（阶段 0–5）|in_progress|governance_blocked|BLOCKED|NONE|
|T-1795491554078-3616ae10|[BACKLOG] rust_ext/src/daemon/fs_handlers.rs:handle_build_graph_async 修复 cw refresh 全仓构建同步阻塞致 daemon 拥塞超时|superseded|superseded|COMPLETE|NONE|
|T-1795466501274-269961ec|probe-role-contracts|review|governance_blocked|BLOCKED|NONE|
|T-1795451985855-842b3b64|receipts 审计：build_graph 成功/失败/转后台均落可验证审计回执|superseded|superseded|COMPLETE|NONE|

## 六张原单的处置

### T-1797300767880-a0067788 · [CG-D3-HO] 交接 DA/R4 未完成治理与外部失败修复

READY/CLAIM · open/queued · 0/1（本单） · S-1797300767903-a165c96c · role_work

保持原单。现有交接文档在 nuoyazhizhou-cg-d3-handoff-correction 的 720bed7f，分支尖端 8539e4a5，master 缺此文件。由绑定 Executor 在独立树核对 .design/architecture-adr-convergence/evidence/cgd3-handoff-for-other-agent.md，补最新任务、版本、阻塞和责任表，保留旧记录。核原步骤与正式交接后独立验收。HO 不代替 DA 修复，不以发布作为交接文档完成条件。

### T-1797188374438-fcdaa4ec · [CG-D3-DA] admin 任务写路由双库缺陷修复

READY/CLAIM · in_progress/execution_in_progress · 4/7（本单） · T-1797269530172-878c5a90 · role_work

保持原单。S-72c965584eaf664c570b66de、T-1797268780644-042f8f7c 为失败历史，当前整改 T-1797269530172-878c5a90。候选 2e7326c4 在独立分支，未见其成为 master 祖先。待外部红项清零、确认 R4v4 写路由和真实身份前提后才在本单继续。验收为 R1–R3 无回归、全库 Rust 通过及 R4v4 合规 assignment.create 回执。逐项核有效 step_resolved，严禁拿末步 done 抵销旧失败。

### T-1797249165011-e559c380 · [CG-D3-SN-RD] 部署并验证 workspace_scan_runs 修复

READY/CLAIM · open/queued · 0/4（本单） · S-1797249165017-e5bb4b14 · Error executing tool task_get_role_prompt: E_TASK_PROMPT_TEMPLATE_HASH_REQUIRED: current Role Contract prompt_hash is not a legal SHA-256 wire form

保留并先治理修复。task_get_role_prompt 实报 E_TASK_PROMPT_TEMPLATE_HASH_REQUIRED。拒绝用本地模板或 fallback。先核 task.contract.revise 是否支持修复实际 Role Contract 绑定，若仅能改 Task Contract 或无该修订入口，则记录能力缺口并由独立裁决路径决定替代，不能提前复制部署单。需复读三类 bundle、合法租约及历史发布回执，再判断是否仍有部署差额。当前未授权部署。

### T-1797186538480-854078f0 · [CG-D3-R4v4] enforce 生产部署与观察期重新起算（v4 合同替代 sub-4）

READY/CLAIM · in_progress/execution_in_progress · 0/5（本单） · T-1797187219155-00a9ae64 · role_work

保留 v4 原单，旧 sub-4 已 superseded。失败 S-1797186538488-85bd6a7c，整改 T-1797187219155-00a9ae64。只读投影存在绑定和排队记录，不代表写通。先由 DA 验证分库写路由，禁止补造 binding 或对 step attest。成功后按原单解决失败，等待另行授权和维护窗口，再核 enforce、旧库不变、拒写事件、观察期起算。不得用历史日期折抵。

### T-1796809247954-b97d410c · 功能盘点：10 目录 md 文档功能点状态梳理

BLOCKED/NONE · open/governance_blocked · 0/0（本单） · 无当前步骤 · blocked_recovery

留作原始历史盘点。原单无步骤，合同已存在，未见可领动作。核 00–11 产物、范围、证据、快照、review 与无步骤收口条件。具备合法路径时由独立角色处理，缺失则登记既有单的治理恢复缺口。禁止将 FI 全规格或本轮改动塞回旧盘点，也不复制整张任务。

### T-1796865992543-9a871154 · 复核 5 项遗留审查问题（账本崩溃/docstring/F401豁免/snapshot空壳/证据脚本依赖）

BLOCKED/NONE · open/governance_blocked · 0/0（本单） · 无当前步骤 · blocked_recovery

保留父单，父单自身无步骤。子单 T-1796865992543-9a871154-sub-1 已 closed 4/4，归档 9c971bf2。父单按原五项复核交付核证据与所有子单状态，再走独立无步骤收口。新增 task_handoff 造成的回归归 A，F401 相关测试归 B，不重开复核子单。

## 相关已关闭工作

- T-1796869482702-383d8b24 处理上一代工具数量，T-1796882547146-05c056ac 处理旧 skip 账本。当前新差异需要独立证据。
- T-1797389604188-70a50884 提供 task_handoff，T-1798224714061-9bf9b044 处理架构文档 MCP 数，T-1798224762221-d28a77dc 清理 F401。三单保持终态。
- T-1797246351007-b5ae3990（SN）及 T-1797254138632-e8497150（FI）已经关闭。ca760c2b 与 e6ee16dd 只在相关分支找到。先核当前分支是否已有等价提交。
- CG-D3 原 sub-1/3/4 全部 superseded。T-1797135067962-9b4bcf54、T-1797133538343-76ea1cfc 分别替代前两项并已关闭。R4v4 独立登记，禁止再建第二份。
