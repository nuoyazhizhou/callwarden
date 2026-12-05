# Reviewer Verdict R2 — T-1796091515334-939d4a7c（fix_defect S-ba8cb6705b0b3136590bc52a）

- dispatch_id：DSP-REV-T1796091515334-R2-20261201
- 评审轮次：R2（复评，following verdict `V-1784680fc241f4e03b3137db`，4 findings）
- 评审代码版本：R1 基线 `03f068a42d456c358288c5b7a152c0e9540f26af` + 整改提交 `6a08d60761593568830d5b8c00021da1b1c19715`
  （R2 diff 面 = `git diff c40d709..03f068a` + `git show 6a08d607`，见 `reviewer-diff-r2.patch`；
  区间内 e513e5b / 1e9c11d 属 supersede 卡 T-1796090376982，**不计入本卡评审范围**）
- 任务合同：TC-T-1796091515334-939d4a7c rev1 `sha256:7c2c0beb427551261a16566ee5f7bef207c25ed1e6ca704f855fb10e2aae8797`
- Reviewer 角色合同：RC-T-1796091515334-939d4a7c-reviewer-1 rev1 `sha256:3e8debc9adca99d95e5e7cb25b53ff50e41fdf18a89a3f943dd353bcfef34f0b`
- 评审输入快照：`f0e23c9411a05e65`（`governance-projection.review_input_snapshot.snapshot_id`，R1 值 1b8518e892e04b96 已随 step#4 report 更新，不再沿用）
- 评审身份：callwarden-alm-reviewer-t1796091515334-r2 / inst-reviewer-t1796091515334-r2-c5e8a7 / sess-reviewer-t1796091515334-r2-d2b9f4 / hunyuan-hy / reviewer（全新身份，不复用 R1 reviewer 与 executor；instance/session 均不同，独立性成立）
- 评审 lease：L-5bdc53b31e68d4cf（fencing_counter=3）

## 结论

**PASS**（R1 四条 findings 全部核销关闭；本轮无 🔴，仅 2 条 💭 info 建议，blocking=false）

R2 整改提交为纯测试补充 + 证据文档订正：`git show --stat 6a08d607` = 3 文件（task_collab_tests_lease.rs +359、task_loop/lifecycle_lease_test.rs +268、end-to-end-evidence.md +64/-3），**无生产代码改动**，与 R1 findings 的 minimal_fix 要求一致。台账提交 `5a047b5749f983902f2e450c5e551e19b02ec87f` 单独登记 6a08d60，scope/log_sha256 与实际一致。

## R1 Findings 逐条核销（复评纪律：不丢上一轮）

| # | R1 finding | 级别 | R2 核销结论 | 证据 |
| --- | --- | --- | --- | --- |
| 1 | 五入口行为级取证不完整 + 冻结范围测试文件遗漏（AC-1） | 🔴 block | **已关闭**。新增 12 条行为级测试全部读本体核验：`task_collab_tests_lease.rs` 5 条歧义测试（legacy acquire/release/extend、task.apply holder、task.close holder）+ `task_loop/lifecycle_lease_test.rs` 6 条（write_acquire/write_renew/write_release/recover/apply+close validate/handoff check_lease 重检）+ 1 条单行负向（见 #2）。R1 列出的 11 处取行点逐一对应：legacy acquire/release/extend（task_collab_lease.rs）、task.report/handoff（report_handoff.rs::check_lease，经 `submit_handoff` 真实入口触达）、task.apply/close reviewer holder（lifecycle_apply 两处，经 `handle_task_apply/handle_task_close` 入口整体断言）、task_loop validate:356（经 apply/close 入口）/recover:536/write_acquire:1101/write_renew:1332/write_release:1508（行号抽查与实现内 `ERR_LEASE_AMBIGUOUS_ACTIVE` 检测点吻合）。断言均为行为级且非恒真：每条断言精确错误码 `ERR_LEASE_AMBIGUOUS_ACTIVE` + 逐行比对 `token_hash`（sha256_hex 实值）/`fencing_counter`/`status=='active'` + 恰好两行（acquire 另断言无第三行）+ 零审计事件（renew/expire/handoff 事件计数=0）+ task data 不变（tasks.status 不变）。无断言过弱或恒真发现。日志与独立重跑均含全部 12 条测试且 ok | `reviewer-diff-r2.patch`；两份 r2 日志 sha256 复算一致 |
| 2 | 新触碰取行点缺反向不放松针对性断言（AC-2） | 🟡 warn | **已关闭**。`legacy_single_row_negative_semantics_unchanged` 单条测试四个子场景逐一断言：单行 active + token 不匹配 → `E_LEASE_TOKEN_MISMATCH`（行不被释放、counter=3、hash 不变）；单行过期 + 正确 token → `E_LEASE_EXPIRED`（行保持 active、counter=4）；单行 + 旧 counter → `E_LEASE_FENCING_STALE`（counter=7、status=active）；单行未过期 active → `E_LEASE_ACTIVE_EXISTS`（不新增第二行）。业务码映射与异常矩阵三行一致，未放宽 | 同上 |
| 3 | workspace_id=None 检测点不变量应写明 | 💭 info | **已关闭**。§6.3 显式记录：四处检测点以 workspace_id=None 做歧义检测是安全的——各自后续取行查询同样只按 task_id 定位（传参一致），task_id 形如 `T-<时间戳>-<哈希>` 全局唯一，不构成跨任务/跨 workspace 误判；并写明后续维护约束（不得只给检测点加 workspace 过滤） | end-to-end-evidence.md §6.3 |
| 4 | 证据文档行数口径不一致 | 💭 info | **已关闭**。§1 改为「合计 370 insertions / 5 deletions（口径：代码 292 行 + 证据文档 78 行）」，与 `git diff --stat c40d709..03f068a` 一致 | end-to-end-evidence.md §1 |

R1 🔴 未被悄悄抹掉：§3.1 原有失实覆盖标注**按原样保留**并就地追加「R2 订正（following verdict V-1784680fc241f4e03b3137db finding 🔴#1）」说明，历史不改写（核验：git show 6a08d607 中 §3.1 仅追加 blockquote 订正块，未删改历史行）；如实覆盖表重列于 §6.2。忠实性核验通过。

## 覆盖矩阵（R2 整改 × 调用方 × 测试覆盖）

| 改动点（检测点/入口） | 调用方 | 覆盖 | 缺口 |
| --- | --- | --- | --- |
| legacy lease.acquire（task_collab_lease.rs） | legacy RPC 面 | `ambiguous_active_lease_rejected_by_legacy_acquire`：错误码+两行不变+无第三行 | 无 |
| legacy lease.release | legacy RPC 面 | `..._legacy_release`：旧/新 token 双向拒绝+两行未释放 | 无 |
| legacy lease.extend | legacy RPC 面 | `..._legacy_extend`：错误码+续租未发生 | 无 |
| task.report / task.handoff 授权重检（report_handoff.rs::check_lease） | task.handoff 写入面 | `..._task_handoff_lease_recheck`：经 `submit_handoff` 真实入口，错误码+两行不变+handoff 事件=0 | 无 |
| task.apply reviewer holder（lifecycle_apply.rs） | collab RPC 面 | `..._task_apply_reviewer_holder`：reviewer(1)+independent_reviewer(2) 双活，错误码+tasks.status 不变 | 无 |
| task.close reviewer holder | collab RPC 面 | `..._task_close_reviewer_holder`：同构 | 无 |
| task_loop validate（:356） | apply/close 受保护写 | `..._task_loop_apply_and_close_validate`：apply 与 close 双入口断言 | 无 |
| task_loop recover（:536） | 孤儿回收 | `..._task_loop_recover`：错误码+expire 事件=0 | 💭-2：零写入断言经 `drop(tx)` 回滚，事务内写不可见（见 findings） |
| task_loop write_acquire（:1101） | task_loop 领域面 | `..._task_loop_write_acquire`：错误码+无第三行 | 无 |
| task_loop write_renew（:1332） | 同上 | `..._task_loop_write_renew`：错误码+renew 事件=0 | 无 |
| task_loop write_release（:1508） | 同上 | `..._task_loop_write_release`：错误码+两行未被置 released | 无 |
| 单行负向语义（异常矩阵三行+ACTIVE_EXISTS） | 全部取行入口 | `legacy_single_row_negative_semantics_unchanged` 四子场景 | task_loop 侧单行负向由既有回归锁定（§6.1 已列，本轮回归全绿佐证） |

## 独立重跑与哈希复算（柯明察亲自执行）

| 项 | 结果 |
| --- | --- |
| `cargo test --lib daemon::task_collab::tests::lease`（canonical rust_ext，含他人 WIP 工作树） | **58 passed / 0 failed**，与声称日志一致；12 条新测试全部含其中 |
| `cargo test --lib daemon::task_loop` | **273 passed / 0 failed**，与声称日志一致 |
| end-to-end-evidence.md sha256 | `b56fad86db2f776a43bd199e18c266f419900f103606625f87fc51da76753e87` 与声称一致 |
| cargo-test-lease-module-r2.log sha256 | `d8ee8dc23e9acd6ca4851fd108dd222acf6becfe23044a5f2dd0ef78cc8b13b9` 一致 |
| cargo-test-task-loop-module-r2.log sha256 | `9ad14d78230f8880e302702d6815d069267b53d8d4ed26b7892b3942ed5aaa36` 一致 |
| reviewer-verdict-r1.md sha256 | `328f52e02e6b70f2bd098b4b9b2e68149e32e8ef11b22a3f44f934931edeec7e` 一致（R1 记录未被篡改） |
| step#4 report | daemon `task show`：step #4 fix_defect `[done]`，Progress 5/5；governance-projection review_input_snapshot 已更新为 `f0e23c9411a05e65` |

## Findings（本轮全量）

- 💭 `[owner_route=executor][in_scope][R2-doc]` step#4 report 回执 request_id 未落证据文档 —— 派工引用的 `req-12d55a721eb2` 在 end-to-end-evidence.md §6 全文、台账、evidence 目录中均检索不到；step#4 report 的真实性由 daemon 投影（step #4 done / snapshot 更新）独立证实，不构成阻塞。建议：后续整改在 §6.4 补记 report_request_id，使证据文档对 report 事件自包含。blocking=false
- 💭 `[owner_route=executor][in_scope][R2-test]` recover 双活测试的零写入断言依赖事务回滚 —— `ambiguous_active_rejected_by_task_loop_recover` 因被测函数签名取 `&Transaction`，测试以 `drop(tx)` 回滚后断言行不变；若被测函数在返回错误前于事务内写入，回滚会掩盖该写入（renew/release/handoff 等测试无此盲区）。主断言（错误码 fail-closed）不受影响，且生产路径错误时调用方回滚事务，故不阻塞。建议：可另断言回滚前 tx 内 expire 事件计数=0（需在 drop 前查询）。blocking=false

## 未覆盖路径

1. **daemon 端到端（真实 RPC server 面）双活注入**：12 条测试均在 `temp_db()` 隔离库直调 store/领域函数，未通过 daemon HTTP/Unix RPC 全链路复现双活场景（AC-5 约束不污染生产库，历史遗留口径，R1/R2 一致，非本次整改引入）。
2. **`task_collab_lifecycle_apply.rs` 两处 holder 检测点的独立行为取证**：双活下确定性拒绝在路径上第一个检测点（ops validate）触发，两处 holder 为纵深防御，行为级断言以入口整体返回为准（§6.2 注已如实声明）。
3. **并行卡 supersede 提交（e513e5b/1e9c11d）与工作树 WIP（task_collab_contract.rs、cli/main.py 等）**：不属本卡 scope，未审；独立重跑在含 WIP 的 canonical 工作树执行，若 WIP 上游行为变化影响本卡测试，需在 WIP 落卡后另行回归。
4. **真实时钟/过期行与双活组合**：双活场景均为手工 seed 的 active 行，未覆盖「一行过期+一行 active」时歧义检测与 recovery 的交互（实现按 active 计数判定，风险低，未验证）。

## 治理回执

- verdict：request_id `req-review-t1796091515334-r2-8f21c4d7a35e42f0`，phase blind_first_pass，overall pass，step S-ba8cb6705b0b3136590bc52a，snapshot f0e23c9411a05e65，findings 2 条（均 info）
- handoff：reviewer_pass → adjudicator（adjudicate_current_step），request_id `req-handoff-t1796091515334-r2-a63b91e05c7d4b28`
- lease：L-5bdc53b31e68d4cf，acquire fencing=3，verdict/handoff 后 release，确认无 active 残留
- 终态声明：本轮**未 apply、未 close、未 supersede**；PASS 后任务应停在「待裁决」（adjudicator 尚未动作）
