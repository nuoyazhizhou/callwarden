# REQ-15 · 验收地图

实施按 test-plan.md 取证。每条 AC 以原始回执及对应机读结论为依据。

## R5 · T-1797389630341-877efb54

- AC-R5-1 对已通过原有校验、真正新插入的每个 verdict_id，在其同一事务内仅追加一条 verdict_submitted，带 task、step（含合法空值）、verdict_id、phase 和最小 reviewer 标识。状态不跳变，保留原事件排序与时间来源。不得复制 findings、正文、attestation 或完整身份材料。
- AC-R5-2 精确重放遵循原幂等契约。ID 冲突、越权、失败、并发重试均不得多写。以隔离故障注入验证任一落账失败两边同时回滚，assignment、门禁决策和原有审计不被错误推进。
- AC-R5-3 由 task_verdict_events 按授权的 workspace 与 task 查询摘要，每个 verdict 只出现一次。保留 phase、step、有限 reviewer 标识、提交时间、原判定及修订来源。新记录关联真实提交事件，历史无对应事件时明确 ledger_only，提交事件 ID 留空，不补写、不造序号，不把缺少匹配事件直接判定为历史。
- AC-R5-4 仅有本任务、同上下文和可验证 source_verdict_id 等证据才关联 handoff。缺失或歧义明确标识，禁止按最近时间、相同身份或同一步猜测。审计展示不得给旧 PASS、BLOCKED、撤销或未验证判定赋予新的门禁效力。
- AC-R5-5 task.events 原始 events 仅包含真实事件。独立摘要字段采用兼容扩展，验证旧消费者、导出与排序，无逐行额外查询或跨任务泄露。空集与读取失败分开，异常行不得静默变成成功空结果。只读调用前后核库内业务行与事件不变。
- AC-R5-6 用 OBS-001、P3-D 和 P3-C 隔离夹具分别证明缺交接、真实可关联、完整链。补测新旧混合、重复请求、同时间多 verdict、跨步骤、修订、旧 PASS 消费、敏感字段过滤和事件写入失败。提供真实隔离 RPC 输出及原始记录对照。

## R4 · T-1797389661962-e4366da8

- AC-R4-1 设计阶段先交付独立树外报告。给出三案读回依据、现行与目标字段表、来源判定表、时序图、备选与否决理由、八类异常、未决项、兼容及回滚。设计交付不计实施步骤完成，不提交 verdict、不关单。
- AC-R4-2 实施后可区分 claim-driven、lease-driven 和 unknown。保留原 holder、claimed_at 与心跳语义。经核验的 lease holder 的 agent_id、session_id 记入独立归属信息，关联可验证来源，不制造 claim、身份、租约或历史事件。
- AC-R4-3 严格校验 task、assignment、步骤或合法 task-level、角色、操作时点有效的 lease 与 fencing、身份及交接来源。claimed 后代办、接管、过期、跨轮次和 acting role 与 lease scope 不同分别处理。无依据标 unknown，冲突明确披露，绝不使用当前最新租约或 close 发起人倒推历史。
- AC-R4-4 仅给本次真实履职对应的 assignment 追加执行依据。退回批量收敛和 close S6 的操作人单独保留，禁止覆盖原执行者。历史旧事件不回填，状态、领取顺序、去重、独立性门禁、已有 R2 证据约束和事件与物理队列同事务收敛不变。
- AC-R4-5 以隔离数据交叉检查 task.assignment.status、assignment 事件、已验证的历史 lease 与 handoff。无原生 Tester 站不制造记录，缺失或损坏的历史信息要有界限，禁止记录 token、token_hash、凭据或多余身份信息。投影不得作为新授权来源。
- AC-R4-6 覆盖正常 claim、只持租约、接管、过期、跨任务错配、stepless、批量退回、异人 close、重复 handoff、事务回滚与旧数据。确认关闭后无 active assignment、无错误归属，R2 原件校验和 R5 展示未退化。设计阶段只列预期和验证计划。

## 两卡实施共同要求

- AC-G1 仅在获准实施后按每步 target_file 写入，先 report 再白名单 hunk 提交。记录超线与拆分计划，禁跨文件扩权。共享 task_collab_tests_core.rs 独占顺序 R5 → R2 → R4，主理人按关单、主线提交和文件哈希交接。
- AC-G2 冻结 required 清单及负例，用同版隔离 daemon 复演。构建、标记、进程及二进制 SHA256、原始日志和逐例结果齐全；漏收、失败、跳过、假绿均不得放行。不得在生产上做写入试验。
- AC-G3 实施时正式 executor_ready_for_review → 独立 Reviewer 同版 verdict 和 reviewer_pass → 独立 Adjudicator。裁决前另做独立 Tester 同版复验。无原生 Tester 路由不造站。逐棒回读，原件分版冻结；关单后交原主理人串行集成和回收。
