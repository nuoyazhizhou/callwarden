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

## 首批签发回执

用户负责推进。按 A1 → A5 → A6 分发给各自独立的 Executor。三单均无任务前置，顺序是调度建议。每张卡只发对应的提示词。执行者必须从 C:/git_work/callwarden 的 canonical 工作区按精确 ID 重新读取最新 bundle、步骤、本人身份及授权，核对后再领取。若状态发生变化，以新投影为准。

|顺序|任务 ID|步骤 ID|Executor 队列|验收|
|---|---|---|---|---|
|A1|T-1798254669711-0d8f93c7|S-1798254714985-be67da98|A-58a07f40c1857bfec410c182|AC-A1|
|A5|T-1798254669712-9c7367bc|S-1798254737171-e8bebb68|A-5cf67aa249fa80220e99833d|AC-A5|
|A6|T-1798254669713-d5f873e3|S-1798254744318-92c6a32c|A-fb092174f22075d004776e1b|AC-A6|

建单回读为 open / queued，READY / CLAIM，current_role=executor，next_role=executor，next_action=claim_current_step，review.state=not_in_review，blocking_reasons=[]。目前未替任何角色领取、提交报告、交接、验收或发布。模板 cw.aprime.executor.startup.v5，任务合同均为 revision 1。回执见 [issued.json](issued.json)。

- 设计冻结 17360ca695a2e31eb172bbb742b489c060c75981，读取 .design/p0-reconciliation-20261226/first-wave.json 与合同、验收表、测试计划。该目录位于设计提交，执行代码基线早于设计提交。
- 执行基线 05f1a7f6956a95a31866df0f981db19bd54798d1，每卡独立干净工作树。A1 只读构建取证，A5 仅手写测试段，A6 仅文档表与相关说明。不合并、不推送、不刷新共享图谱、不部署。
- 建单快照的 snapshot_id 为 null。任务绑定存在。实际报告须使用 daemon 当时授权的有效快照，不得将 Git SHA 或该快照空值自行填成可用凭证。
- 角色提示只供本次交付，valid_for_claim=false，mutation_recheck_required=true。每次有新事件或切换角色，都以同一 ID 重新获取。执行者交独立 Reviewer，同版复验后交独立 Adjudicator。退回按原卡处理。后续批次未建单。

## 即时获取原文

### A1

```powershell
cw task prompt T-1798254669711-0d8f93c7 --format llm
```

### A5

```powershell
cw task prompt T-1798254669712-9c7367bc --format llm
```

### A6

```powershell
cw task prompt T-1798254669713-d5f873e3 --format llm
```

## CT-01 查重

规范工作区 1 / 4baea3ff12c2ea5c。task_list 1961 条，按实际状态筛得 18 条，再回读步骤及工作流，8 条 superseded，余 10 条无同目标交付。见 wave2-preflight.json。HO T-1797300767880-a0067788 由用户推进，仅交接 Markdown。DA 受写路由白名单限制，R4v4 为生产观察。既有 OBS003 只验 MCP 与旧文档，A7 新增 CLI 逐行验证。A1 构建 release，B5 新跑集成版 lib，二者同路径不同交付。六张均为独立根任务，依赖见各卡 description 和 envelope，顺序由调度控制。

## CT-01 第二批正式签发

设计 2cf5e424bc4e73c46ea1599ec0535801397369e2，代码基线 020d8a49ca5f713ec5c204a9f9d7569d9194bd6c。仅在规范仓取治理身份与合同，再按卡进入独立工作树。六单均为 open / queued、READY / CLAIM，下一角色 Executor，未代领。读取时 snapshot_id 为 null，报告时须向 daemon 获取有效快照。见 wave2-issued.json。

|建议顺序|节点|任务|步骤|启动入口|
|---|---|---|---|---|
|1|B5|T-1798280087729-f6feb98e|S-1798280219290-ed6b31ac|`$cw-task-loop T-1798280087729-f6feb98e`|
|2|A2|T-1798280087754-6ccaffb7|S-1798280237524-2c40f660|`$cw-task-loop T-1798280087754-6ccaffb7`|
|3|B1|T-1798280087755-42563be8|S-1798280238201-549cf244|`$cw-task-loop T-1798280087755-42563be8`|
|4|B2|T-1798280087756-f3a408af|S-1798280238897-7e143de4|`$cw-task-loop T-1798280087756-f3a408af`|
|5|A7|T-1798280087759-9ebb7489|S-1798280240379-d6738288|`$cw-task-loop T-1798280087759-9ebb7489`|
|6|B3|T-1798280087757-895dbc3e|S-1798280239600-a7f9b6fc|`$cw-task-loop T-1798280087757-895dbc3e`|

优先 B5、A2。B1、B2、A7 可分树并行，B3 计时验收避开高负载。以上是调度建议，前置均已关闭。A2/B1/B2/B3 描述回读为带 sha256 前缀的同一 A1 摘要，逐字核对剔除该前缀后相符。六张标题与步骤（包括验收项）逐字匹配。每次领取前重读最新 bundle。

## CT-02 对账

1967 条记录，17 张非 closed/reverted 经步骤复查，8 张已 superseded，9 张无重复交付。DA 路由原单提及 client_class，白名单不负责 dispatch.rs 测试。HO 复现 R4 assignment.create 拒绝，R4 已有 queued Executor，避免重复创建。SN 原单 prompt 编译报 E_TASK_PROMPT_TEMPLATE_HASH_REQUIRED，原 ID 先恢复角色合同。DA 待组合回归和写路由条件。详情见 wave3-preflight.json。

第二批候选提交 A2 6ac75ece、B1 b0f78425、B3 2c891ed9、A7 36775447。A3 使用 A2 实现提交，排除后续 ledger 提交。Rust 同 B5 代码基线。

## CT-02 第三批执行顺序

设计冻结 12a4e51cd6cac248fa58e61f04908c909d3a69ff。签发回读六单均为 READY / CLAIM，Executor queued。每次在规范工作区按 ID 取最新 bundle，复核本人授权与有效快照后再领取。

|节点|任务 ID|步骤|入口|
|---|---|---|---|
|B5a|T-1798334273140-ce92b12e|S-1798334370817-0fefa4a8|`$cw-task-loop T-1798334273140-ce92b12e`|
|A3|T-1798334273160-d2dfba4f|S-1798334375754-363ce2dc|`$cw-task-loop T-1798334273160-d2dfba4f`|
|B5b|T-1798334273161-c2ec0ba7|S-1798334377395-98082a80|`$cw-task-loop T-1798334273161-c2ec0ba7`|
|B5c|T-1798334273166-a07ae03f|S-1798334378077-c0b4f83c|`$cw-task-loop T-1798334273166-a07ae03f`|
|B5d|T-1798334273167-a7d27783|S-1798334378702-e5f621e8|`$cw-task-loop T-1798334273167-a7d27783`|
|D1|T-1798334273168-c29cfc76|S-1798334379374-0dfaa858|`$cw-task-loop T-1798334273168-c29cfc76`|

优先并行 B5a 与 A3。B5b、B5c、B5d 独立，建议 Rust 大型构建错峰。D1 是规则 47 要求的独立技术债规划，只读运行。每张卡的审查和裁决由新的独立会话按原 ID 接续。

## CT-03 前置与去重

共 1973 张，19 张逐单核对，8 张 superseded，11 张无重复范围。详见 wave4-preflight.json。A3 2e5df947 的父提交为 A2 6ac75ece，跳过后续 ledger。B5a aaaa673e、B5c 0456c723、B5d 88011fb4 关闭。B5d 第二轮证据整改后通过。B5b 独立仓 C:/Users/wanpi/cw-build/b5b-c2ec0ba7-20261226-r1/callwarden 的 2966ca22 相对 020d8a49 仅 dispatch.rs 一行新增。预检时有 PASS 历史和待裁决队列，但当前角色 bundle 为 READY/REVIEW，须按原单复核后续路由。D1 原单可只读领取。

## CT-03 签发

设计 8cac9b622711ea8ff9da8fe0b10eca743b1b6a4f。A4 已创建 T-1798379995655-741a98ca，步骤 S-1798380063619-bf317ac4，Executor queued，READY/CLAIM。与 D1 原单 T-1798334273168-c29cfc76 可并行。B5b T-1798334273161-c2ec0ba7 按原单最新角色提示接续。回读见 wave4-issued.json。

## CT-04 签发

设计 7d572c4a6eafc216a476bb4193ec2afe01fa6c98，回读见 parallel-issued.json。独立窗口和工作树，执行前重新读取当前角色。

|卡片|任务|步骤|派工|签发时路由|
|---|---|---|---|---|
|A9|T-1798381093958-59975bc3|S-1798381151330-ffccc3d8|A-de975e8b7dfcf50149963573|READY/CLAIM|
|B4|T-1798381093990-377ace9d|S-1798381152058-2b3177f8|A-e4f75e9aef513a98b297f947|READY/CLAIM|

## CT-05 签发

REQ-02 → B5e → T-1798383702661-bf92bff1 → AC-B5e → evidence/B5e/<run>/manifest.json。冻结 2e8de83f2c67ea0139df74975d7dd7d285522dfb。步骤 S-1798383758279-fa1370e8，派工 A-c150994b86b548ef152493fa，Executor queued，READY/CLAIM。回读见 rust-integration-issued.json。四个上游均关闭，集成和全量回归待执行。

## CT-06 上游状态快照

B5b T-1798334273161-c2ec0ba7、B5f T-1798404583439-33b3a070 均为 closed/completed，三角色完成。B5e T-1798383702661-bf92bff1 旧四提交首败保留，禁止追加第五项或覆盖历史结果。B5g T-1798415526764-81e7bcdb 承接五提交范围，候选 727c312af82801a418fbb93f4ca5e8a6e52d0886，执行报告 3151/3151，首轮异常与重跑须一起核验。规划时已有审查 PASS，尚待独立终审。待正式通过后再由有权角色核 B5e 替代收口。此处仅记录依赖，未执行替代或下游放行。

## CT-06 签发

REQ-01 → A8 → T-1798435858671-9501a617 → AC-A8 → evidence/A8/<run>/manifest.json。冻结 65bb1ef784c4ca1002e671c4ba6125843a062ad7。步骤 S-1798435973814-5a7cb938，派工 A-35fc84df29f742d4f1ccc3eb，Executor queued，READY/CLAIM。回读见 a8-issued.json。与 B5g 独立，尚未验收。

## CT-07 · 2026-12-28 · 合入后回归与独立命名审计开发

A2 6ac75ece → A3 2e5df947 → A4 ef5d8c7d → A8 0044f84f 与台账 041a806f 已合入本地 master，合并点 69bddb3d002798b190b9f3e86394457f696e8a39，树 467914eba46fd20bda70f1507a102e4b44e9f463。原 master 84ad095b。仅五路径变更，台账 402 + 399 − 398 = 403。保留旧条目及其记录时刻的状态，实际整合结果在此追加。输入及摘要见 post-merge-inputs.json。

A8R 和 B4a 同时从该合并点独立开树。后续规划提交仅作治理资料，不能把浮动 HEAD 当作回归版。A8R 失败先定位原版问题；B4a 独立评估，合入前需复核冲突，不能把新测试计入旧版结果。

## CT-07 签发

冻结 b8263b7576ad103be4477ec6fbcfed92ddcb8ba5。两个独立窗口可并行，均以 69bddb3d002798b190b9f3e86394457f696e8a39 为唯一代码基线。回读见 post-merge-issued.json。

|卡片|任务|步骤|派工|签发时路由|
|---|---|---|---|---|
|A8R|T-1798456371906-5ea116e1|S-1798456462936-d9588e6c|A-22d415e459e6c9b6be231fb7|READY/CLAIM|
|B4a|T-1798456371938-19aa1bad|S-1798456464126-20410354|A-1d93bb0ec5c5a2c787c3026c|READY/CLAIM|

## CT-08 · 2026-12-28 · 步骤绑定回归和复测集预检

B4a T-1798456371938-19aa1bad 已 closed/completed，PASS V-3e16ab7bd8b389c1c14148fa。候选 4f1f8616 仅改命名测试，尚未合入。候选与 Tester 命名分别 19/19、分类 17/17；复核命名 19/19。保留审查注意事项：26 个登记摘要中 24 个当前一致，holder.log 属动态日志，30_build_manifest.txt 构建时回写；先编辑后 claim 的顺序偏差已记录。后续必须先 claim，不得覆盖冻结证据。旧历史报告仍不可认证。两条新卡输入互不依赖，分别使用 next-wave.json 固定版本。

## CT-08 签发

冻结 ab02c48a9cba51fcc8fc572724c4b66abb6839ac，两单独立派工，回读见 next-wave-issued.json。Rust 基线 aaaa673e，Python 预检基线 4f1f8616。

|卡片|任务|步骤|派工|签发时路由|
|---|---|---|---|---|
|B5a-T|T-1798472673246-eda140a2|S-1798472804653-b3960d80|A-d33e4c9cd2cf6d1fa2dc3c22|READY/CLAIM|
|B6-P|T-1798472673248-e0d39df1|S-1798472805578-eab0bba8|A-0c1d9c517ed79991fc1f30b0|READY/CLAIM|
