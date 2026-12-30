# 合同 rev 1

机器合同与步骤见 contracts.json。单卡一个目标文件，三个连续步骤。同一窗口仅管一条线，每次按 daemon 精确绑定工作区及版本，受保护动作严格分角色。G 与 TX 先后执行，D、B5e-GOV 互不读写对方旧叶。旧命令与 ID 仅作查证依据。各候选树末级 callwarden，私有 HOME、临时目录、日志、DB，独立 Tester 核验并交 Reviewer，最后由独立 Adjudicator 裁决。执行前对照 issued.json 和当前状态，若冲突暂停该卡。任一失败保留首败、同版清单与台账，不重写历史。

## E04-G · T-1798607916033-370931e5

REQ-04 | must | E04-G | blocked-by: T-1798553981274-bf7076f5, T-1798576888943-b6b0a92c
固定 E04-I 807decec4f15cbd9e0f3e4dac3ab4db0528455cd 与 FIX ea6f5992466bca5e34e48673b7a5b0ed924c6b19。E01 只在验证副本从 ff345c8da695410543d78efc4c7cded62bb66a4e 注入 scripts/task_entry_policy.py，核 SHA256 433773b6bf407e82ab9905e9de5cfe26d4ee21595797ecc12b7633aef1fb6293，禁止提交。 从 E04-I 新建树，逐项对账，保留最新 PASS、阻断失效、精确事件类型与水位、失败重派和四源独立性。将 FIX 必查门并入 verify_role_independence 和 classify_waiting_authority，保持签名、导出、成功语义及原技能。缺字段拒绝、返回缺失清单，不给动作。两版错误码冲突按 test-plan.md 的明确映射处理。
.design/parallel-closeout-20261230/contracts.md、test-plan.md，AC-E04-G。只允许在独立具名候选树修改本卡唯一目标 scripts/task_entry_run_guard.py。独占临时目录，按轮追加 evidence/E04-G/<run>/manifest.json、原始日志、哈希、台账增量和脱敏回执。失败保留现场，不倒回共享状态。禁止修改其他任务交付、历史证据和台账、主工作树、共享分支及白名单外文件。禁止推送、部署、发布、共享刷新、直连数据库、代领代裁或传递明文凭据。

1. AC-E04-G.1 列出两版行为差异、逐项来源和最终 blob。只改守卫，禁止整枝覆盖或删弱校验。
本步记录固定输入、输出摘要与异常回执，失败保留现场阻塞。
2. AC-E04-G.2 缺失身份、授权布尔、双向 token 摘要、角色、合同、水位、过期租约、非正或布尔 fencing、旧 PASS 及其他持有人均不可写。两条合法 WAITING 正控及 R24/R25 要通过。
本步记录固定输入、输出摘要与异常回执，失败保留现场阻塞。
3. AC-E04-G.3 执行 tokenslim run python -B -m pytest -q --import-mode=importlib -p no:cacheprovider tests/test_task_entry_run.py tests/test_role_prompt_skill.py，另在隔离副本验证 FIX R26–R29 全部 55 个参数，逐名比对 90+55。禁止更改历史断言，保留差异和 JUnit。正式关闭后向 T-1798607916036-ca30f202 提供唯一 HEAD、tree 和 manifest。
验收前核正负例、证据 SHA 和同版候选，未满足不得上报通过。

回滚。停止候选采用，保留原件和首败，不修改来源树；原卡按正式退回整改。

## E04-D · T-1798607916034-68971b06

REQ-04D | must | E04-D | blocked-by: T-1798445408079-f086bf90, T-1798445409510-45cabba0
顺序固定 T-1798445329676-af598c58 → T-1798445408079-f086bf90，再 T-1798445333948-adf65980 → T-1798445409510-45cabba0。在各自独立树形成逐对替代依据与脱敏证据。Executor 只读原卡和后继，禁止领取、上报或重开原卡。核绑定、合同、assignment、子树、活动租约、证据 SHA 与事件，记录旧步骤和后继关单。仅在已核独立 Reviewer、独立 Adjudicator 和受支持的保密授权通道后，由独立 Adjudicator 按审批范围执行旧叶治理。先 cw.exe task superseded OLD 查重，再以原卡独立 Reviewer 有效租约、当前 fencing、证据路径和哈希、稳定 request_id 调 cw.exe task supersede OLD NEW，同边跳过。确认指向准确且无子任务后仅限该 OLD 执行 cw.exe task cascade-close OLD。复读旧卡、承接边、后继和原步骤，留存两次回执、租约释放及历史不变证明。严禁扩大到父任务。无安全通道或遇异边、占用、异常、拒绝立即留痕阻塞，不复制原始 token，不拼身份，不借用租约，不旁路。未核全部旧叶 closed 和正确关系不得宣告治理完成。
.design/parallel-closeout-20261230/contracts.md、test-plan.md，AC-E04-D。只允许在独立具名候选树从 3e08c9125adf7a51688c3ca96399516d59858ab0 新增报告 docs/reports/e04-duplicate-disposition.md。独占临时目录，按轮追加 evidence/E04-D/<run>/manifest.json、原始日志、哈希、台账增量和脱敏回执。失败保留现场，不倒回共享状态。禁止修改其他任务交付、历史证据和台账、主工作树、共享分支及白名单外文件。禁止推送、部署、发布、共享刷新、直连数据库、代领代裁或传递明文凭据。

1. AC-E04-D.1 核同范围、旧卡各一步未实施、后继 PASS 及 closed，读取 evidence/E00-opening/registration-r2/supersede-manifest-errata.json。记录真实 E04-P 依赖与占位符偏差，不改原文。
本步记录固定输入、输出摘要与异常回执，失败保留现场阻塞。
2. AC-E04-D.2 对两对分别执行 cw.exe task superseded OLD、cw.exe task show OLD 和后继回读，保留两份证据映射。异边、证据错配、跨会话授权通道缺失时不写。禁止触碰 E04-I 或 FIX 代码。
本步记录固定输入、输出摘要与异常回执，失败保留现场阻塞。
3. AC-E04-D.3 逐对记录关系、旧叶状态、后继不变、租约释放。首对成功次对失败保留首对并阻塞，复入不得重放首对。
验收前核正负例、证据 SHA 和同版候选，未满足不得上报通过。

回滚。已核关系不可删除，异常停在当前边，逐对回读，错边走正式纠偏。保留追加证据。

## B5e-GOV · T-1798607916035-449cc971

REQ-02 | must | B5e-GOV | blocked-by: T-1798404583439-33b3a070, T-1798415526764-81e7bcdb
仅 T-1798383702661-bf92bff1 → T-1798415526764-81e7bcdb。B5f 是根因修复依据。禁止认领原 B5e、重跑旧四提交或强行解决步骤。在各自独立树形成逐对替代依据与脱敏证据。Executor 只读原卡和后继，禁止领取、上报或重开原卡。核绑定、合同、assignment、子树、活动租约、证据 SHA 与事件，记录旧步骤和后继关单。仅在已核独立 Reviewer、独立 Adjudicator 和受支持的保密授权通道后，由独立 Adjudicator 按审批范围执行旧叶治理。先 cw.exe task superseded OLD 查重，再以原卡独立 Reviewer 有效租约、当前 fencing、证据路径和哈希、稳定 request_id 调 cw.exe task supersede OLD NEW，同边跳过。确认指向准确且无子任务后仅限该 OLD 执行 cw.exe task cascade-close OLD。复读旧卡、承接边、后继和原步骤，留存两次回执、租约释放及历史不变证明。严禁扩大到父任务。无安全通道或遇异边、占用、异常、拒绝立即留痕阻塞，不复制原始 token，不拼身份，不借用租约，不旁路。未核全部旧叶 closed 和正确关系不得宣告治理完成。
.design/parallel-closeout-20261230/contracts.md、test-plan.md，AC-B5e-GOV。只允许在独立具名候选树从 3e08c9125adf7a51688c3ca96399516d59858ab0 新增报告 docs/reports/b5e-successor-disposition.md。独占临时目录，按轮追加 evidence/B5e-GOV/<run>/manifest.json、原始日志、哈希、台账增量和脱敏回执。失败保留现场，不倒回共享状态。禁止修改其他任务交付、历史证据和台账、主工作树、共享分支及白名单外文件。禁止推送、部署、发布、共享刷新、直连数据库、代领代裁或传递明文凭据。

1. AC-B5e-GOV.1 保留失败 S-1798383758279-fa1370e8 和整改步骤 T-1798403298100-722f4120，按 evidence/B5e/20261227-r1 与 B5g/20261227-r2 的清单、日志、JUnit 核 3146/3147 → 3151/3151。核子模块用例和 ignored、增五减一、事故披露。
本步记录固定输入、输出摘要与异常回执，失败保留现场阻塞。
2. AC-B5e-GOV.2 核 B5e 0014bf14 四文件与 B5g 727c312a 等同、第五文件源自 B5f e846495b，核本地 8ccb9486 及五文件。旧卡四文件边界不改。漂移、后继未关、错边或角色不独立必须阻塞。
本步记录固定输入、输出摘要与异常回执，失败保留现场阻塞。
3. AC-B5e-GOV.3 用 cw.exe task superseded T-1798383702661-bf92bff1 与两卡 show 回读承接、旧叶关闭、原失败保留及后继不变。禁止改 Rust、放行 DA 或伪报原测试通过。
验收前核正负例、证据 SHA 和同版候选，未满足不得上报通过。

回滚。已核关系不可删除，异常停在当前边，逐对回读，错边走正式纠偏。保留追加证据。

## E04-TX · T-1798607916036-ca30f202

REQ-04 | must | E04-TX | blocked-by: T-1798607916033-370931e5
只在 T-1798607916033-370931e5 正式关单、审查同版、候选可取后领取。基于其验收 HEAD 新开树。固定 E04-I 807decec4f15cbd9e0f3e4dac3ab4db0528455cd 与 FIX ea6f5992466bca5e34e48673b7a5b0ed924c6b19。E01 只在验证副本从 ff345c8da695410543d78efc4c7cded62bb66a4e 注入 scripts/task_entry_policy.py，核 SHA256 433773b6bf407e82ab9905e9de5cfe26d4ee21595797ecc12b7633aef1fb6293，禁止提交。 仅新增独立测试模块，承接 FIX 的 test_r26_independence_required_fields_fail_closed、test_r27_waiting_required_fields_fail_closed、test_r28_self_holder_and_token_hash_required、test_r29_fencing_always_checked 及完整参数和夹具，不污染旧测试或依赖 FIX 工作树。
.design/parallel-closeout-20261230/contracts.md、test-plan.md，AC-E04-TX。只允许在独立具名候选树修改本卡唯一目标 tests/test_task_entry_run_failclosed.py。独占临时目录，按轮追加 evidence/E04-TX/<run>/manifest.json、原始日志、哈希、台账增量和脱敏回执。失败保留现场，不倒回共享状态。禁止修改其他任务交付、历史证据和台账、主工作树、共享分支及白名单外文件。禁止推送、部署、发布、共享刷新、直连数据库、代领代裁或传递明文凭据。

1. AC-E04-TX.1 提供旧→新参数、断言、结果逐一映射。55 个参数不丢不增重，原 70+20 节点不变。保留正控、全部阻断及错误码兼容依据。
本步记录固定输入、输出摘要与异常回执，失败保留现场阻塞。
2. AC-E04-TX.2 按 test-plan.md 先收集再执行 tokenslim run python -B -m pytest -q --import-mode=importlib -p no:cacheprovider tests/test_task_entry_run.py tests/test_role_prompt_skill.py tests/test_task_entry_run_failclosed.py，145 个 required 全过，JUnit、实跑、收集逐名一致。
本步记录固定输入、输出摘要与异常回执，失败保留现场阻塞。
3. AC-E04-TX.3 证明空集、同数换名、重复、缺失、失败、跳过均被拦截。隔离替身不写治理。最终树相对 E04-I 仅 G 守卫及本文件。保留 commit、证据和台账增量交统一集成。
验收前核正负例、证据 SHA 和同版候选，未满足不得上报通过。

回滚。停止候选采用，保留原件和首败，不修改来源树；原卡按正式退回整改。

## 对账约束
旧叶治理必须遵守 .design/p0-b5g-integration-20261227/contracts.md 及 E00-opening 的登记勘误。仅复用其事实和受支持路由，不复用会话或凭据。新治理单初始报告保存条件、映射、证据摘要与适用性，执行人不持裁决权。独立 Reviewer 复核方案及证据。裁决人执行前再次核旧卡绑定、无业务占用、后继已关、独立授权与有效 fencing。只有批准的受保护机制可用才执行，不能把 token 填到聊天、日志、明文文件或公开命令行。成功回执在独立裁决证据目录追加，不能覆盖已评审报告。若受阻，按源卡及错误码归档 capability_gap，保留未关状态并回规划。两张治理卡若遇同一能力缺口，按相同符号和错误码合并登记一次，不并行改 daemon。
