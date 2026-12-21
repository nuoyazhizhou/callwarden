# REQ-15 · ALM-VERDICT · T-1797816825572-06a3f17c

AC-1 角色及 Team Lead 共用唯一派工规程，禁止真实租约 token、前缀、明文片段进入文件、命令行、环境变量、回显、日志、报告或跨会话传递。无共享凭据文件。只保留脱敏的 lease_id、作用域、fencing、请求及释放状态。专用 mTLS 配置与短期租约凭据分开，不改证书或授权。

AC-2 同一受控进程用本人身份获取、续租、执行、回读并在可行时 finally 释放。中断、过期、超时先查状态和已提交事件，不借身份、不恢复旧 token、不盲重放。若入口只能通过明文 argv/落盘传令牌，立即停并交内部治理维护，不自行改写路径。

AC-3 交接前固定输入、最终 SHA、相对路径与完整 SHA256。提交后任何新结论、Stage B、恢复及更正均独立新建文件和增量清单，引用前版哈希、事件和请求。禁止同路径覆盖或事后重算替代。报告、交接及 verdict 关联逐项复核，证据缺失、漂移或必跑只核摘要均不得放行。

AC-4 明确 Reviewer 正式 verdict 与 reviewer_pass 分别回读，独立 Tester 按冻结用例实跑并留机器证据，Adjudicator 先同名作用域 accepted 后读回并释放，再本人 reviewer 作用域 apply/close。缺事件或版本变动停止。退回沿用真实整改事件，保持既有角色边界、单树和集中回收。

AC-5 临时目录用无效模拟标记演练正常、中断、超时、换租、漏释放、覆盖、哈希不符、补录、漏跑必测和两阶段裁决。独立检查临时 Codex/WorkBuddy 投影与共用源一致、无敏感回显，包检查与 Python 全测。规程和模拟结果不得声称 daemon 已强制执行。禁止真实安装、修改宿主或接触真实凭据。

AC-G1 单卡单树，单写入者、每步一文件，严禁越界。旧卡只读，禁直连治理库、改历史、改锁/MCP 写路径/权威规则、合并、回收、刷新或发布。

AC-G2 四个独立实例和会话。正式交审 → verdict PASS → 对应 reviewer_pass → 独立 Tester 同版实跑 → adjudicator_accepted 回读 → apply → applied_pending_close → close。两段本人租约分别释放。缺失即停，禁止倒签或只核摘要。

AC-G3 每轮树外不可变证据、逐件 SHA256 与机生测试结果。租约令牌和前缀只留内存。无新增失败，必测逐名全过。交还原主理人串行集成、验证、回收。

AC-R 原 AC-5 必须执行模拟状态转换和故障注入，观察副作用及停止点。规程文本检查不能替代。20 条既有必测单独 JUnit，新增单独 JUnit。

AC-P 冻结 gates.json 逐条实跑且独立 Tester 在裁决前逐条附原始机证。未执行、以其他测试替代、只验摘要、回执不符或任何已冻结证据漂移均阻断。不得隐含豁免。

**ALM-VERDICT-1** 基线和候选逐名 collect，原 20 单跑。候选新增 nodeid 集与基线差集严格一致且非空，不能重复计算既有 7 个。分列新增、原 20、全量及负向失效注入的原始 JUnit。

**ALM-VERDICT-2** 模拟正常链必须存在本轮独立 verdict PASS → 同任务、步骤、身份及轮次匹配的 reviewer_pass → accepted → 独立确认回读 → 本人 reviewer 作用域 apply → applied_pending_close → close。不得把交接当 verdict。

**ALM-VERDICT-3** 分别缺 verdict、BLOCKED、错轮、错步骤、错 verdict 引用、缺交接、缺主理人回读、同身份跨棒均真实拒绝，逐项检查拒绝点后零受保护副作用。故意移除防线时对应测试须红。

**ALM-VERDICT-4** 超时分提交成功丢回执、未提交、无法确认三种。先查状态和事件，已完成复用，未确认停，禁止盲写。TTL 过期单列。中断、续租、换租、漏释放、安全通道和证据分版按原 AC 复验。

**ALM-VERDICT-5** 临时两宿主逐字节投影，配对目录中以 callwarden@b7b4c4d4 和新候选 cw-alm 并列运行包检查和 Python 全量。模拟不接真实租约，不安装，不把模拟说成线上强制。

证据根 C:/Users/wanpi/.codex/visualizations/2026/12/09/01a25a3e-2bb8-7f72-8c0d-c1d197dc56c8/req15-proof-20261220/evidence/T-1797816825572-06a3f17c/<role>/<round>/。
