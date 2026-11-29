# preq — 治理 findings 记账台账（append-only）

- Feature: `preq` ／ 用途: 非 blocking 治理 findings 的登记与排期追踪（仅记账，不改在途契约/状态）
- 建账时间: 2026-11-28 01:32 UTC
- 依据 HEAD: `aacc4e6e8830e144d9e27255fc4a7991ac3833af`
- 来源: T5（`T-1795663552556-ba42830c`）adjudication 裁决 **CLOSED** 时如实登记的 3 条 non-blocking findings，主理人转交 planner 记账排期；findings 原文已固化于 `.design/preq/review-t5.md`（Findings 节），本台账不重复评审内容、只做排期追踪。
- 纪律声明: 本台账为**新增独立文件**，未改动 `contracts.md` / `task-map.md` / `ac-map.md` / `requirements-brief.md` / `symbol-anchor.md` 任何一字；未改任何 daemon 任务状态。T7（review 中）、T1/T2（评审中）、T3（实现中）的契约与状态零触碰。

---

## 批次落定触发条件（决策点）

**当前批次状态**（2026-11-28 01:32 UTC 只读核对）：

| 单 | 状态 |
|---|---|
| T1 / T2 / T7 | review / review_pending（评审闭环 task #7 in_progress，含 O-1 裁决） |
| T3 | in_progress（僵尸 lease 已由新会话 `sess-t3-exec-43681c00` 恢复重认领，实现进行中，task #6） |
| T4 | 已闭环（review + adjudication 完成） |
| T5 | **CLOSED**（本次 findings 来源） |
| T6 | open（等 T1–T5） |

**触发条件**：T1/T2/T7 评审闭环（含 O-1 裁决落定）且 T3 走完实现→review→闭环。在此之前**不立任何 amendment 单**——T7 文档正在评审中，此时修订 REQ-PREQ-06 文档或改卡 2 措辞都会作废在途评审。

---

## Findings 台账

| # | 等级 | 原文摘要（源：review-t5.md + 主理人转交） | 状态 | 处置去向 | 时机 |
|---|---|---|---|---|---|
| F-1 | 🟡 evidence | T5 证据为 executor 自证、无独立 tester 复跑；全量回归仅截断件（1878 ok / 0 FAILED / 无结论行）；AC-11 定向口径 16 passed / 0 failed / CARGO_RC=0 证据完整。建议后续批次由 tester 复跑定向或补跑全量 | 已登记，未处置 | 候选 **T10**（tester 取证单，role=tester）：复跑 `cargo test capability` 定向或补跑全量回归，补独立证据等级。**不并入 T6**——T6 是 executor 实现单（集成测试代码），与「独立 tester 复跑」角色不同，混并会削弱 F-1 要求的独立性 | 批次落定后、T8 注入前后均可；与 T6 执行期可并行（T6 交付后跑最省） |
| F-2 | 🟡 contract-wording | contracts.md 卡 2 GWT 要点 2「capabilities 列表含该 projection」措辞与实现（键值映射透传）不完全字面一致，属契约措辞非实现偏差。建议 T7 文档（REQ-PREQ-06 amendment）修订时对齐 | 已登记，未处置 | 候选 **T9**（文档修订单，REQ-PREQ-06 follow-up）：对齐卡 2 GWT 措辞（"列表"→"键值映射透传"），**不回改 contracts.md 在途评审引用**，只在 amendment 文档与后续 revision 的卡 2 中修正 | 批次落定后（T7 评审闭环后），T8 注入前立单最佳 |
| F-3 | 💭 nit | "prerequisites" 键名系契约未指定的自由裁量（实现与 T2 投影字段/T4 门禁命名语义对齐，reviewer 判定合法），建议 REQ-PREQ-06 amendment 显式固化，防后续实现漂移 | 已登记，未处置 | **并入 T9**（同文件同根因：都在 amendment 文档固化命名与措辞），合并关系在此声明：F-2 + F-3 → T9 单张，check_items 分列两条 | 同 F-2 |

## 合并关系与候选单（**均未建单**，防抢跑声明）

- **T9**（候选）：`docs/design/cw-role-handoff-task-loop-v2-amendment.md:prerequisite-gate fix 固化 prerequisites 键名并对齐卡2 措辞` —— 承接 F-2 + F-3（同文件同根因合并），REQ-PREQ-06 follow-up，action=fix，文档 only，零生产代码。
- **T10**（候选）：T5 证据独立复跑（F-1）—— role=tester，定向 `cargo test capability`（+可选全量），产出独立 evidence manifest；不并 T6。
- 两张候选单**均未在 daemon 创建**、未写入 task-map.md（避免 pre-commit 在途批次）。批次落定后由主理人裁定立单与否及先后（T8 注入前后均可）。

## 状态备注

- F-1/F-2/F-3 均 **non-blocking**，不阻断 T5 CLOSED 的效力；T5 裁决与关单不受影响。
- 本台账后续只追加不重写：每条 finding 处置完（建单/明确放弃）追加一行处置记录（日期、task_id 或「放弃理由」），不删原行。

---

## 追加记录 ② — T2 评审 findings（2026-11-28，主理人转交）

- 来源: T2（`T-1795663530764-a75be4a4`）评审 **PASS**（verdict `V-e849c2af69b79d309e931b30`，event 922），已转 adjudication_pending 待关单。5 条 non-blocking findings（2🟡+3💭）追加记账。
- 批次状态更新（以此为准，覆盖前节快照）：**T2 → adjudication_pending**；**O-1 双实现裁决已落定**——40a21d4 为权威交付，b950e36 落选归档（分支保留）；T1/T7 仍在 review；T3 自愈恢复中。触发条件不变：T1/T7 评审闭环 + T2 关单 + T3 闭环。

### Findings 台账（T2 批次）

| # | 等级 | 原文摘要（主理人转交） | 状态 | 处置去向 | 时机 |
|---|---|---|---|---|---|
| T2-01 | 🟡 | 40a21d4 缺「终态 closed/reverted 投影 prerequisites==[]」定向测试（实现硬编码 `json!([])` 但无测试锁定） | 已登记，未处置 | 候选 **T11**：从落选支 b950e36 摘「closed 终态 []」测试场景入 master `next_action_test.rs`，直接关闭本条 | 批次落定后由主理人裁定 |
| T2-02 | 🟡 | 40a21d4 缺「多条 unmet 依赖投影」测试（len>1 无断言） | 已登记，未处置 | 候选 **T11**（同上，第二场景「多依赖多条」一并摘入） | 同 T2-01 |
| T2-03 | 💭 | b950e36 出口附加模式本身合理，落选是契约字面+治理连续性原因，非设计错误 | 已登记，**无需处置**（分支保留归档即关闭，无后续动作） | 归档：分支 `run/t2-parallel-b950e36` 保留不删，供 T11 摘测试用 | 已关闭 |
| T2-04 | 💭 adjacent | next_action.rs ≈1888 行超 1500 门禁，既有债务非本次引入 | 已登记，**不处置**（不属 preq scope，避免 scope creep；记为已知代码健康债务） | 无候选单；留待独立的代码健康/重构任务（若主理人另立） | 不排期 |
| T2-05 | 💭 adjacent | 卡3「binding 缺失 → blocked+[]」措辞与基线实际（Err `E_WORKSPACE_AUTHORITY_UNAVAILABLE`）不符，两支均无法字面满足——建议契约修订时澄清 | 已登记，未处置 | **并入候选 T9**（与 F-2/F-3 同类：契约措辞澄清，同属文档/契约修订） | 同 T9（批次落定、T7 闭环后） |

### 合并关系总表（本轮更新，覆盖前节视图；候选单**均未建单**）

| 候选 | 承接 findings | 性质 | 说明 |
|---|---|---|---|
| **T9** | F-2 + F-3 + **T2-05** | 文档/契约措辞修订（REQ-PREQ-06 amendment + 卡2/卡3 措辞澄清），action=fix，零生产代码 | 同根因合并（契约措辞类），check_items 分列三条 |
| **T10** | F-1 | role=tester 独立复跑 T5 证据 | 不变；不并 T6 |
| **T11**（新增） | T2-01 + T2-02 | 测试补强（test-only）：从落选支 b950e36 摘 2 个测试场景（closed 终态 []、多依赖多条）入 master `next_action_test.rs` | 直接关闭 T2-01/T2-02；test-only，零生产逻辑改动 |

- 三张候选单**均未在 daemon 创建**、未写入 task-map.md。批次落定后由主理人统一裁定立单与否及 T8 注入前后时机。
- 纪律重申：本轮仅追加记账，未碰任何在途契约与状态（T3 自愈恢复中、T1/T7 评审中、T2 关单中）。

---

## 追加记录 ③ — T1/T7 评审 findings（2026-11-28，主理人转交）

- 来源: T1（`T-1795663519023-eb82b9a8`）评审 **PASS**（verdict `V-fdd317ab411ea0db7c934b7b`，event 923）；T7（`T-1795663574847-eaea3d24`）评审 **PASS**（verdict `V-9167998417b1b66366014a2a`，event 924）。两单均转 adjudication_pending 待关单。7 条 findings（2🟡+5💭）追加记账。
- 批次状态更新（本轮只读核验 daemon 投影）：**T2 已 closed**（lifecycle=closed / workflow=completed / decision=COMPLETE，触发条件不再含 T2）；**T1/T7 → adjudication_pending**（关单指派已发）；T3 实现中。**触发条件收敛为：T1/T7 关单 + T3 闭环。**

### Findings 台账（T1/T7 批次）

| # | 等级 | 原文摘要（主理人转交） | 状态 | 处置去向 | 时机 |
|---|---|---|---|---|---|
| T1-01 | 🟡 | 契约卡1「数据源 dependency_edges WHERE is_hard=1」与实现（task_dependencies，is_informational==0 为 hard）文字偏差——实现正确（dependency_edges 仅物化 artifact/interface 硬边且 is_hard 恒 1，requires_existing/未知类型/信息性边不可表示），偏差已 docstring 文档化 | 已登记，未处置 | **并入候选 T9**：在 .design/preq/ 追加一页契约附录（记录数据源决策与依据，不改写历史行），T9 check_items 加一条 | 同 T9（批次落定后） |
| T1-02 | 💭 | requires_artifact 双故障优先级取舍（lifecycle 未完成优先报 provider_not_completed；行缺失优先报 artifact_unresolved），契约未规定、实现取舍合理 | 已登记，**不处置** | 记录供批次 2 排序设计参考（T8 设计输入） | 批次 2 设计时引用 |
| T1-03 | 💭 | read_declarations 不按 contract_revision 过滤，旧 revision 声明行持续参与判定——与契约基线（dependency_edges INSERT OR IGNORE 无清理）语义等价，不构成回归 | 已登记，**不处置** | 无动作 | — |
| T1-04 | 💭 | docstring 引用 brief §4.4 准确（正向确认） | 已登记，**无需处置** | 无动作 | — |
| T7-01 | 🟡 | 147742e 孤儿提交——**已解决**（主理人归位）：原链经新分支 preq/t7-orphan-archive（→06a4d5b）逐字可达；内容经 preq/t7-doc-placement（基于 40a21d4，6828b2b 文档 + bcf4cfa 证据 manifest）并入 preq 线，blob 哈希与原提交逐一相同 | **已处置（关闭）** | 处置结果记录在案。本轮只读核验：两分支及 06a4d5b/6828b2b/bcf4cfa 三提交均存在，t7-doc-placement 链为 40a21d4→6828b2b→bcf4cfa，orphan-archive 链为 c5c459e→06a4d5b ✅。**连带效果：resume-plan O-2 的「T7 孤儿提交」部分已解除**（preq 实现线现含 §8 文档），O-2 余下部分（基线合并策略）仍待主理人裁定 | 已关闭 |
| T7-02 | 💭 | §8.6 异常编号与 brief §4.3 八场景矩阵重排错位风险 | 已登记，**不建单** | 下次文档维护时加「brief §4.3 #N」原编号注（可顺手并入 T9 文档修订，若届时 T9 未关） | 随 T9 或下次文档维护 |
| T7-03 | 💭 | is_hard=0 词汇 vs is_informational 列名——沿自契约卡1原文、语义无歧义 | 已登记，未处置 | **并入候选 T9**（批次 2 文档统一词汇时一并处理） | 同 T9 |

### 合并关系总表（本轮更新，覆盖前节视图；候选单**均未建单**）

| 候选 | 承接 findings | 性质 | 说明 |
|---|---|---|---|
| **T9** | F-2 + F-3 + T2-05 + **T1-01** + **T7-03**（另可顺手带 T7-02 编号注） | 文档/契约措辞与基线附录修订（REQ-PREQ-06 amendment + 卡1/卡2/卡3 措辞澄清 + 数据源决策附录），action=fix，零生产代码 | 同根因合并（契约措辞/基线类），check_items 分列五条（+可选一条） |
| **T10** | F-1 | role=tester 独立复跑 T5 证据 | 不变；不并 T6 |
| **T11** | T2-01 + T2-02 | test-only：从 b950e36 摘 2 个测试场景入 master `next_action_test.rs` | 不变 |

- 已关闭/无动作项：T7-01（已归位）、T2-03（归档）、T1-02（批次2参考）、T1-03（语义等价）、T1-04（正向确认）、T2-04（scope 外债务）。
- 四张候选单（T9/T10/T11 + 前述）**均未在 daemon 创建**、未写入 task-map.md。批次落定（T1/T7 关单 + T3 闭环）后由主理人统一裁定。
- 纪律重申：本轮仅追加记账，在途契约与状态零触碰。

---

## 追加记录 ④ — T3 评审 findings（2026-11-28，主理人转交）

- 来源: T3（`T-1795663535104-aa05bd64`）评审 **PASS**（verdict `V-6b2bd809e164a2c32bd49049`，event 929），已转 adjudication_pending 待关单。5 条 findings（1🟡+4💭）追加记账。
- 批次状态更新（本轮只读核验 daemon 投影）：**T1、T7 均已 closed**（lifecycle=closed / workflow=completed / decision=COMPLETE，与触发条件收敛一致）；T2/T4/T5 此前已 closed；**T3 → adjudication_pending**（关单指派已发）；**T6 已由 executor 领取**（lease fencing=1，raw token 按新纪律存档），集成工作树 `preq-t6-integration` 建立中。**剩余触发条件：T3 关单 + T6 全链（实现→评审→关单）。**

### Findings 台账（T3 批次）

| # | 等级 | 原文摘要（主理人转交） | 状态 | 处置去向 | 时机 |
|---|---|---|---|---|---|
| T3-01 | 🟡 | 无 binding/策略错误/引擎 Err 三个 fail-closed 固定 JSON 路径无定向测试（当前为编译期固定字面量，代码核对正确） | 已登记，未处置 | **并入候选 T11**（test-only，与 T2-01/T2-02 同类）：补 1 个无 binding 场景测试，check_items 加一条 | 批次落定后由主理人裁定 |
| T3-02 | 💭 | 测试文件白名单披露依赖——step target_file 白名单未含配套测试文件（changes-json 只报主文件），本单经三渠道披露、reviewer 裁定足够 | 已登记，**流程备忘**（不建单） | **治理流程改进**：后续任务卡的 target_file 白名单应直接纳入配套测试文件（daemon 白名单准入设计使然，非 executor 过错）。后续开卡时执行 | 下次开卡起 |
| T3-03 | 💭 | worktree impl-t3-status-43681c00 残留 untracked `.t3_tests_keylines.txt`（证据副本已在主树且 sha256 匹配）——无害 | 已登记，**不建单** | 集成时顺手清理即可 | T6 集成期 |
| T3-04 | 💭 | 全量 --lib 未跑（仅定向 3 + task_collab 190 回归）——reviewer 裁定足够（改动面封闭纯增量加键 + 190 回归覆盖该模块全部公共路径 + 与 T2/T4/T5 同等等级） | 已登记，证据等级如实记录 | **若立候选 T10**（tester 独立复跑），把 T3 全量 --lib 补跑并入 T10 check_items | 同 T10 |
| T3-05 | 💭 | status_tree↔next_action 无逐字节断言（共享代码路径保证，风险低） | 已登记，**不处置** | 无动作 | — |

### 合并关系总表（本轮更新，覆盖前节视图；候选单**均未建单**）

| 候选 | 承接 findings | 性质 | 说明 |
|---|---|---|---|
| **T9** | F-2 + F-3 + T2-05 + T1-01 + T7-03（可选带 T7-02） | 文档/契约措辞与基线附录修订，action=fix，零生产代码 | 不变（5 条 + 可选 1 条） |
| **T10** | F-1 + **T3-04** | role=tester 独立复跑：T5 `cargo test capability` 定向 + **T3 全量 --lib 补跑** | check_items 扩为两项 |
| **T11** | T2-01 + T2-02 + **T3-01** | test-only：从 b950e36 摘 2 个场景入 master `next_action_test.rs` + **补 1 个无 binding 场景测试** | check_items 扩为三项 |

- **流程备忘（非候选单）**：T3-02——后续开卡 target_file 白名单纳入配套测试文件。
- 已关闭/无动作项累计：T7-01（归位）、T2-03（归档）、T1-02（批次2参考）、T1-03、T1-04、T2-04（scope 外）、T3-03（集成期清理）、T3-05（共享路径保证）。
- 候选单**均未在 daemon 创建**、未写入 task-map.md。批次落定（T3 关单 + T6 全链）后由主理人统一裁定。
- 纪律重申：本轮仅追加记账，在途契约与状态零触碰。

---

## 追加记录 ⑤ — T6 评审 findings + 批次落定预告（2026-11-28，主理人转交）

- 来源: T6（`T-1795663571791-34b69f20`）评审 **PASS**（verdict `V-8fb9755d221a02328c571e6f`，event 933），已转 adjudication_pending 待关单。5 条 findings（1🟡+4💭）追加记账。
- 批次状态: **T6 → adjudication_pending**（关单指派已发）。关单回执到后 **7 单全部闭环**，放行判据（全 7 单到 review + 全程无 E_* + ≥1 单 apply/close 全链路）**正式满足**，进入批次落定裁定。

### Findings 台账（T6 批次）

| # | 等级 | 原文摘要（主理人转交） | 状态 | 处置去向 | 时机 |
|---|---|---|---|---|---|
| T6-01 | 🟡 | 首轮红日志未落盘（红→绿过程证据缺口，绿日志+hash+断言质量核验缓解，验收不受影响） | 已登记，**流程备忘**（与 T3-02 同类，不建单） | 流程备忘：后续测试类任务卡要求**红绿两轮日志都落盘** | 下次开测试卡起 |
| T6-02 | 💭 | 全量回归 1 个 http_server 测试 flaky（OS 资源瞬时耗尽，单独重跑通过，reviewer 裁定足够不阻断） | 已登记，未处置 | **并入候选 T10** check_items（第三项：tester 复跑 T6 全量确认稳定性）。T10 扩为**三项** | 同 T10 |
| T6-03 | 💭 | 端到端口径留档（claim_step binding 层口径正确，handle_task_claim assignment 层不经过 gate 非有效口径） | 已登记，**不处置** | 留档备查 | — |
| T6-04 | 💭 | mod 注册白名单披露 | 已登记，**与 T3-02 合并为同一条流程备忘** | 并入流程备忘 | 同 T3-02 |
| T6-05 | 💭 | worktree preq-t6-integration 残留 untracked `.t6_tests_keylines.txt`——无害 | 已登记，**不建单** | 集成收尾时清理 | T6 关单/集成收尾 |

### 合并关系总表（本轮更新，覆盖前节视图；候选单**均未建单**）

| 候选 | 承接 findings | 性质 | 说明 |
|---|---|---|---|
| **T9** | F-2 + F-3 + T2-05 + T1-01 + T7-03（可选带 T7-02） | 文档/契约措辞与基线附录修订，action=fix，零生产代码 | 不变（5 条 + 可选 1 条） |
| **T10** | F-1 + T3-04 + **T6-02** | role=tester 独立复跑：T5 capability 定向 + T3 全量 --lib + **T6 全量（flaky 稳定性确认）** | 扩为**三项** |
| **T11** | T2-01 + T2-02 + T3-01 | test-only：b950e36 摘 2 场景 + 无 binding 场景测试 | 不变（三项） |

- **流程备忘（非候选单，累计三条）**：T3-02（target_file 白名单纳入配套测试文件）+ T6-01（红绿两轮日志落盘）+ T6-04（mod 注册白名单披露，并入 T3-02 条目）。
- 无动作项累计：T7-01（归位）、T2-03（归档）、T1-02（批次2参考）、T1-03、T1-04、T2-04（scope 外）、T3-03、T3-05、T6-03（留档）、T6-05（收尾清理）。
- 候选单**均未在 daemon 创建**、未写入 task-map.md。等 T6 关单 + 主理人批次落定裁定后统一处置。
- 纪律重申：本轮仅追加记账，在途契约与状态零触碰。

---

## 追加记录 ⑥ — 批次落定处置记录（2026-11-28，主理人裁定后执行）

- **批次落定确认**: T6 关单回执已确认，批次 1 七单全部 daemon 核验 closed，放行判据（全 7 单 review + 无 E_* + ≥1 单 apply/close 全链路）**正式满足**。
- **新基线**: `run/preq-t6-integration @ 78d7ddc`（含 T1–T7 完整交付）。

### 建单回执（主理人裁定 → G6 建单）

| 单 | task_id | 内容 | 派工建议 |
|---|---|---|---|
| **T11** | `T-1795837031464-eef45a20` | test-only 投影测试补强 3 项（closed 终态 [] / 多依赖 / 无 binding fail-closed），REQ-PREQ-01 | executor，**先于 T8**（同一条 preq 线串行） |
| **T8** | `T-1795837037942-710955b4` | work_next 派工过滤（卡6，REQ-PREQ-05 should；推荐/排序 deferred 不纳入验收），blocked-by T11 | executor，T11 之后串行 |
| **T10** | `T-1795837042787-91db8edc` | tester 独立复跑 3 项（T5 capability 定向 / T3 全量 / T6 全量含 flaky test_rpc_multipart_refresh_returns_202_async），REQ-GAP | tester（纪有据），与 executor 线**并行** |

### T9 处置（不建单）

- 由 planner 直接产出契约附录工件：**`C:/git_work/callwarden/.design/preq/contracts-appendix.md`**（新增独立文件，append-only，不改写 contracts.md/ac-map.md/requirements-brief.md 历史行）。
- 承接 F-2/F-3（附录 A）、T2-05（附录 B）、T1-01（附录 C）、T7-03（附录 D）＋附带 T7-02 备注。

### 全量处置对账（25 条 findings 终态）

| finding | 终态 |
|---|---|
| F-1 | 已建单 T10 |
| F-2 / F-3 | T9 附录 A（工件） |
| T2-01 / T2-02 | 已建单 T11 |
| T2-03 | 已关闭（b950e36 归档） |
| T2-04 | 不处置（scope 外代码健康债务） |
| T2-05 | T9 附录 B（工件） |
| T1-01 | T9 附录 C（工件） |
| T1-02 / T1-03 / T1-04 | 不处置（批次2参考 / 语义等价 / 正向确认） |
| T7-01 | 已关闭（147742e 归位核验） |
| T7-02 | 附录附带备注 |
| T7-03 | T9 附录 D（工件） |
| T3-01 | 已建单 T11 |
| T3-02 | 流程备忘（后续开卡：target_file 白名单纳入配套测试文件） |
| T3-03 | T6 集成期清理 |
| T3-04 | 已建单 T10 |
| T3-05 | 不处置（共享代码路径保证） |
| T6-01 | 流程备忘（红绿两轮日志落盘） |
| T6-02 | 已建单 T10 |
| T6-03 | 留档不处置 |
| T6-04 | 流程备忘（并入 T3-02 条目） |
| T6-05 | 集成收尾清理 |

### 暂缓项（主理人裁定）

- preq 线 → 本地 master 合并（Option A）与共享 daemon 部署刷新：**等用户确认时机后再动**；主工作树由另一功能线持有且有未提交改动，禁止触碰。

---

## 追加记录 ⑦ — T10 复跑新发现 T10-01（2026-11-28，主理人转交建单）

- 来源: T10（`T-1795837042787-91db8edc`）tester 独立复跑最终报告 + manifest `docs/evidence/prerequisite_rerun_manifest.md`（sha256 145c411b…843303）。T10 三项复跑在 T6 全量环节暴露**新稳定性缺陷**，主理人裁定批次 3 注入建单。
- **T10-01（🔴 稳定性缺陷）**: 全量 `cargo test --lib` 可复现间歇病态——5 次尝试 3 次异常（STATUS_STACK_OVERFLOW 0xc00000fd / RSS 14.1GB / RSS 39 秒 35MB→18.6GB 看门狗终止）；模块隔离 `cargo test snapshot_state --lib` 同样爆炸（21.1GB，16 个 test_query_*/gc/health 挂起）；病灶锁定 **snapshot_state 注册路径**（tempdir + workspace.register + validate_owned_path_any），非跨测试干扰；与 T6-02 flaky（os error 10055/1450 资源耗尽族）疑似同根因升级版。证据日志：docs/evidence/prerequisite-rerun-t6-full-lib-attempt{1,2,3}*.log + -snapshot-state-isolated.log + 看门狗日志。
- **处置**: 已建单 **T10-01 = `T-1795847624350-48202e98`**（action=fix，3 steps：① tester 单线程定位首挂测试（与 executor T8 并行）→ ② executor 审查修复 validate_owned_path_any/tempdir 生命周期竞态 → ③ 全量回归稳定性验证 ≥3 次不复现）。REQ-GAP（无对应需求条目）；基线基于主仓 master 独立分支（避开另一功能线 resources.rs 在途改动，主工作树禁碰）；与 preq 交付线 78d7ddc 无关，不影响 T8 卡序（T8 仍等 T11 回执）。
- 状态: 已登记，已建单（批次 3）。findings 总数 26 条。

---

## 追加记录 ⑧ — T10 评审 findings（2026-11-28，主理人转交）

- 来源: T10（`T-1795837042787-91db8edc`）评审 **PASS**（reviewer-t1-t7，五项重点独立核验），2 条 💭 findings 入账。
- **治理收尾记录**: tester 五报未带 step_id 致任务未进 review——已按 reviewer 配方补 report（step `S-1795837042794-923c0f8c` + evidence 三元组与事件 18394 一致），流程缺口已闭合，T10 进入正常评审闭环。

### Findings 台账（T10 评审批次）

| # | 等级 | 原文摘要（主理人转交） | 状态 | 处置去向 | 时机 |
|---|---|---|---|---|---|
| T10-02 | 💭 | attempt2 RSS 14.1GB 数字仅 manifest 文字记载、日志无采样，不可由日志独立重建（attempt1/attempt3/隔离诊断三路已落盘，病态结论不单独依赖该数字） | 已登记，记录性不阻断 | 处置：**T10-01 定位 manifest 标注来源为 tester 外部监控**（T10-01 = `T-1795847624350-48202e98` 执行时落实） | T10-01 步骤① 执行时 |
| T10-03 | 💭 | manifest 行 17/55「projection 测试」命名欠精确（实为 `task_collab::tests::prerequisites` 模块，计数正确 194=190+4） | 已登记，记录性不阻断 | 处置：**T10 manifest 追加勘误注记**（append-only） | T10 manifest 维护时 |

- 两条均 💭 不阻断，T10 PASS 结论不受影响；处置动作分别落在 T10-01 执行期与 T10 manifest 维护期，非本台账范围（本台账仅记账）。
- findings 总数 26 → **28 条**（T10-01 稳定性缺陷 + T10-02/T10-03 评审记录性 findings）。

---

## 追加记录 ⑨ — T10 关单回执 + 三项治理观察（2026-11-28，主理人转交）

### T10 关单回执

- adjudicator（全新身份 `adjudicator-t10-dc8227bf`，fencing=3）以 verdict `V-e578422ed60d1e4087dde9be`（pass）执行 task.apply → task.close（事件 18420/18421），投影 status=closed / workflow=completed / next_role=complete。
- **批次 1 七单 + T10 全部闭环**；F-1 / T3-04 / T6-02 三项原 finding 以独立复跑证据关闭（对应 T10 单项核销）。

### 治理观察（均不阻断，登记待裁）

| # | 等级 | 内容（主理人转交） | 状态 | 处置去向 | 时机 |
|---|---|---|---|---|---|
| G-1 | 💭 governance adjacent | 证据管理流程瑕疵：manifest v1（145c411b，事件流引用值）在 verdict 提交前以 append-only 勘误追加 §9 两段（对 reviewer 两条 nit 的闭环响应），现文件 sha256=02557c4b 与事件流不一致——adjudicator 查明后采信 PASS（v1 完整保留、日志哈希不受影响、实质依据未受损） | 已登记，**已并入流程备忘** | **已升格为第四条流程备忘**（与 T3-02/T6-01/T6-04 并列），表述见追加记录 ⑩：证据文件任何变更（含 append-only 勘误）须重新 task.report 声明新哈希，或以新文件版本追加并在 report 中指明版本号；禁止静默改写已 report 引用的证据文件 | 已执行（2026-11-28 主理人裁定） |
| G-2 | 💭 daemon 基础设施缺陷候选 | daemon WAL 陈旧读：verdict 首提三度被拒（E_VERDICT_TASK_NOT_IN_REVIEW），根因 tester 收尾报落 WAL 未 checkpoint、verdict 写事务读主文件旧状态，而 autocommit 读路径可见 WAL 新帧——同 daemon 两读路径结果相悖；reviewer 以 PRAGMA wal_checkpoint(PASSIVE) 处置 | 已登记，**批次 4 候选** | **批次 4 候选，preq 收尾后与部署刷新统一裁定**（与 G-3 合并登记为 daemon 基础设施候选单，暂不立单；属 daemon 基础设施线，非 preq scope，见追加记录 ⑩） | 批次 4 候选，preq 收尾后与部署刷新统一裁定 |
| G-3 | 💭 daemon 卫生 | tester 的 executor lease 已过期（1795844589）但 lease.status 仍显示 active | 已登记，**批次 4 候选** | daemon 卫生问题；**批次 4 候选，preq 收尾后与部署刷新统一裁定**（与 G-2 合并登记为 daemon 基础设施候选单，暂不立单）；不影响裁决 | 批次 4 候选，preq 收尾后与部署刷新统一裁定 |

- 三项均不阻断，T10 闭环不受影响。G-2/G-3 属 daemon 基础设施/卫生问题（非 preq scope）；G-1 为治理流程教训（候选流程备忘第四条）。
- 本记录为纯文档追加：零 daemon 写操作、零生产代码。

---

## 追加记录 ⑩ — G-1/G-2/G-3 裁定补记 + T11 评审 nit + T10-01 闭环对账 + T6-02 立单 + daemon 不稳定（2026-11-29，主理人裁定与转交）

### 0. 前置补记：G-1/G-2/G-3 裁定执行（承接记录 ⑨，兑现本表「见追加记录 ⑩」引用）

- 主理人裁定（2026-11-28）：**G-1 并入流程备忘**（升格第四条）；**G-2 + G-3 合并登记为 daemon 基础设施候选单（批次 4 候选），暂不立单**。记录 ⑨ 治理观察表 G-1/G-2/G-3 三行的状态/处置/时机列已按裁定更新（原文内容列未改动）。
- **G-1 第四条流程备忘**（与 T3-02/T6-01/T6-04 并列，累计四条）：「证据文件任何变更（含 append-only 勘误）须重新 task.report 声明新哈希，或以新文件版本追加并在 report 中指明版本号；禁止静默改写已 report 引用的证据文件」。四条全表：① T3-02（target_file 白名单纳入配套测试文件，下次开卡起）② T6-01（红绿两轮日志都落盘，下次开测试卡起）③ T6-04（mod 注册白名单披露，并入 T3-02 条目）④ G-1（本次并入，下次涉及证据文件变更时）。
- **G-2/G-3 批次 4 候选标注**：「批次 4 候选，preq 收尾后与部署刷新统一裁定」。主理人理由：① 非 preq scope，修复属 daemon 基础设施线；② 当前 preq 批次还剩 T11/T8 收尾，避免争资源；③ 共享 daemon 部署刷新等用户确认时机，基础设施修复可与部署刷新一并排期。

### 1. T11 评审 2 nit（💭，记录性）

| # | 等级 | 内容（主理人转交） | 状态 | 处置 |
|---|---|---|---|---|
| T11-01 | 💭 | 测试 3 注释路径归属——注释指称路径与实际归属不符 | 已登记，记录性 nit | 留档，不阻断 |
| T11-02 | 💭 | AC.md 行数漂移——文档行数与实际不一致 | 已登记，记录性 nit | 留档，不阻断 |

- 两条均 💭 不阻断；findings 总数 28 → **30 条**。

### 2. T10-01 评审闭环对账

- verdict `V-13b0bcca0027f93b455851be`（blind_first_pass，overall=pass），R1–R4 均 advisory。
- R3 白名单偏差补账已入库：`docs/evidence/t10-adjudication-governance-r3-48202e98.md`。
- 任务已由另一会话关单：closed / completed，3 step 全 done。

### 3. T10-01 主树交付缺口处置

- 关单时 fix 仅在分支 `run/t10fix-s1-48202e98`，主树病灶未消除；主理人已 `--no-ff` 并入 master（**merge commit `272d37c`**，保留原哈希，merge-tree 预检无冲突）。主树病灶已消除，master 基线更新为 272d37c（已含 T10-01 修复 a592e29）。

### 4. T6-02 立单声明（批次 4 候选）

- **task_id**：`T-1795894872707-25b337dc`（2026-11-29 planner 建卡，daemon 回执：status=open、3 steps、三角色合同自动注入 legacy_identity_v1、workspace 1/4baea3ff12c2ea5c、contract_revision=1）
- **title**：`rust_ext 测试基础设施:T6 测试集独立内存泄漏病灶定位（--skip snapshot_state 仍泄漏至 15.88GB）`
- **REQ 首行**：REQ-GAP | finding=T6-02 | 批次 4 候选 | source=T10-01 step2 验证 manifest 采样修正披露（executor 纪有据）
- **action**：audit（只定位不修复，修复单另立）；基线 master 272d37c。
- 病灶要点：`--skip snapshot_state` 全量 `cargo test --lib` 仍泄漏 936MB→7.6GB→15.88GB（递增）；与 T10-01（已修 a592e29 dispatch.rs 流式哈希）表征同根因（commit 空间耗尽 os error 10055/1450 族）但病灶不同源，T10-01 修复不覆盖。
- 台账命名注：既有 T6-02（flaky，test_rpc_multipart_refresh_returns_202_async）已经 T10 复跑核销关闭；本卡为主理人命名的**新立卡 T6-02**（泄漏病灶），两者同族不同源，以「批次 4 候选 + 泄漏病灶」主题区分。
- 领取限制：批次 4 候选——preq 收尾与部署刷新统一裁定排期，**领取前需主理人放行**。

### 5. daemon 不稳定记录（仅事实登记，不立卡）

- 今晚三次换 PID 后全死；已按托管方式恢复（**PID 16468**）；snapshot 全量重建发布（**910,030 syms**）。

- 边界：本记录为纯文档追加 + 一次建单 daemon 写动作（T6-02 建卡）；零生产代码；未改写记录 ①–⑨ 任何历史行。

---

## 追加记录 ⑪ — T8 关单结论 + 批次 2 收束（2026-11-29，主理人转交）

### 1. T8 关单结论

- T8 = `T-1795837037942-710955b4`（work_next 派工过滤，REQ-PREQ-05）已关单 **closed / completed**（apply/close 事件 **18612/18613**），verdict `V-6c3e6f9603009b73f445fdd2`（blind_first_pass，overall=pass：**0 blocker / 1 major / 2 nit**），评审报告 `review-t8.md`。
- 四项核验通过：① 过滤语义（hard_unmet 非空卡不派工）② fail-closed（引擎查询失败整体报错，不降级「无卡可派」）③ 回归零破坏（单线程全量 **2110 passed / 0 failed**，T11 基线 2106 + T8 新增 4 对账闭合）④ 并行病态与 T10-01 **非同族**判定（review-t8.md §7）。
- 交付：`run/preq-t6-integration @ 99cc716`（+61/-1 生产单点 + 164 测试）。

### 2. major（handoff sealing hash 偏差）闭环记录

- 根因：**占位符版旧值误传**——03:08:57 算哈希时 manifest 表内 3 哈希尚为「（见下方补录）」占位符，03:09:05 Edit 后未重算自哈希；数学还原精确匹配。
- 证据本体自洽：5/5 内部哈希一致，mtime 早于终报；corrective 链 event **18610/18611** 均持 `678254ea`；关单以 **event 18611 为权威 handoff**。
- **流程备忘引用（不新增）**：本例与 G-1 同族——证据文件定稿（Edit）后必须重算并重申报自哈希；G-1 备忘（第 4 条，记录 ⑩ §0）已覆盖，此处作为实例引用。

### 3. nit×2 处置

| nit | 内容 | 处置 |
|---|---|---|
| nit-1 | 崩溃现场无日志（workspace 并行 hang/崩溃两次复现仅 AC 文字记载，现场日志未落盘） | 已建候选卡 **T8-R-01 = `T-1795895017560-df957d88`**（批次 4，open/queued；排查时先补崩溃现场日志留存机制） |
| nit-2 | lease 记录未回填 | adjudicator 关单时已补填（**5 生命周期**，以 task_lease_events 为准；fencing 线：executor 1→2→3、reviewer 1→2） |

- T8 评审 3 项 findings（1 major + 2 nit）均随本关单记录闭环：major 经 corrective 链闭合、nit-1 转批次 4 候选卡、nit-2 关单时补填；不新增独立编号，findings 总数维持 **30 条**（计数口径：需独立跟踪处置的 findings）。

### 4. 批次 2 收束声明

- **批次 2（T10 + T11 + T8）全部闭环**：T10 复跑取证（closed）+ T11 测试补强（closed）+ T8 派工过滤（closed）。
- 批次 4 候选现有三单：**T6-02**（`T-1795894872707-25b337dc`，T6 测试集泄漏病灶）、**T8-R-01**（`T-1795895017560-df957d88`，workspace 并行 hang）、**G-2/G-3**（daemon WAL 陈旧读 + 过期 lease 未清理，合并候选，未立单）。三单均待 preq 收尾与部署刷新统一裁定排期，领取前需主理人放行。

### 5. 工件入库记录

- T8 治理工件已由主理人入库 **commit `1f3f9ea`**（review-t8.md / verdict payload / AC / manifest / keylines）。

- 边界：本记录为纯文档追加，零 daemon 写操作、零生产代码；未改写记录 ①–⑩ 任何历史行。

---

## 追加记录 ⑫ — O-2 收尾部署实录：preq 线合并 + daemon 部署刷新（2026-11-29，用户确认后主理人执行，planner 记账）

### 1. preq 线合并（O-2 第 1 项）

- `run/preq-t6-integration`（99cc716）`--no-ff` 并入 master，merge commit **`dbc9994`**（merge-base 40a21d4，merge-tree 干跑无冲突）。
- 带入完整 preq 交付线：12 文件 +1597 行，含 T11/T8 原哈希保留。

### 2. daemon 部署刷新（O-2 第 2 项）

- **部署源隔离**：为避免主工作树 T4 线在途改动（snapshot_state.rs 含 ~30 行未评审生产代码：query.symbol/query.impact 冷加载自愈）混入生产二进制，主理人从 master @ dbc9994 建干净 worktree（`runs/deploy-o2`）构建——部署内容 = 已评审已提交的精确 master 快照，**T4 在途改动零泄漏**。
- **脚本**：`refresh_shared_runtime.ps1 -TaskId T-1795837037942-710955b4 -Configuration release`（从 deploy-o2 worktree 运行）。
- **脚本部分失败（如实记录防误读）**：构建 / 换装（hash 门禁通过）/ core 扩展部署 / authority 探针（exit 0）全部成功，但 daemon 启动失败——CreateProcess **Win32Error=5**（PowerShell 会话 job object 拒绝 breakaway；脚本仅对 ERROR_NOT_IN_JOB=801 降级，对 5 直接抛错）。证据回执 `runtime/evidence/20261129-070837-dbc9994c8458-10f0c143.json` status=failed（仅指 daemon-start 步骤）。
- **恢复**：MCP supervisor 从新 runtime/current 自愈重生 daemon（**PID 33172**），单实例锁由其持有（主理人托管启动尝试因此被拒，无需重复）。
- **铁律核验（三重）**：① manifest daemon_binary_sha256 = `98c2c663dc78a9dd…` 与部署二进制 sha256 完全一致；② T8 独有串「work_next 派工过滤 fail-closed」仅存在新二进制（新 1 / 旧 0）；③ 版本戳 `dbc9994c8458` = merge commit dbc9994 前 12 位。live daemon 健康（schema 61），快照重发布 **911,303 syms / 308,480 edges**。

### 3. 流程备忘候选（G-4，不立卡）

- `refresh_shared_runtime.ps1` 的 `Start-DaemonDetached` 对 WinError=5 无降级分支（仅 801），在受限 job 会话中必失败——建议后续给脚本补 5 的降级或改用托管启动。**候选登记，不立卡**。

### 4. 边界声明

- 部署为用户确认的 O-2 动作；脚本证据 status=failed 仅指 daemon-start 步骤，部署本体（构建/换装/核验）已由恢复路径完成并有铁律三重核验背书。
- 本记录为纯文档追加，零 daemon 写操作、零生产代码；未改写记录 ①–⑪ 任何历史行。

---

## 追加记录 ⑬ — T6-02 放行裁定（2026-11-29，用户确认，planner 记账）

### 1. 事实

- **T6-02**（`T-1795894872707-25b337dc`，T6 测试集独立泄漏病灶，action=audit，3 steps，target `task_collab_tests_prerequisites.rs`）于 2026-11-29 被另一会话直接领取，进入 `in_progress`（0/3 steps，#0 audit 进行中，current_role=executor）。
- 该卡 description 载有「领取前需主理人放行」——属文本约定（G6 已知：卡片文本限制 daemon 不强制拦截，照常判 READY/CLAIM），领取方未先请示即领取。

### 2. 裁定

- 主理人请示用户后，用户裁定：**「放行让它继续跑」**。
- 处置：T6-02 由领取会话继续执行，本团队不介入、不重复领取、不叫停；此记录作为放行凭证，防未来审计误读卡上「需主理人放行」字样。
- **T8-R-01**（`T-1795895017560-df957d88`）仍 open/queued，待后续批次统一裁定放行。

### 3. 边界声明

- 本记录为纯文档追加，零 daemon 写操作、零生产代码；未改写记录 ①–⑫ 任何历史行。

---

## 追加记录 ⑭ — 批次 4 执行令：T8-R-01 放行 + 两候选建卡裁定（2026-11-29，用户确认，planner 记账）

### 1. 用户裁定

- 用户指令「开始逐个做吧」——批次 4 待办四项全部授权执行，按优先级逐项推进：
  1. **G-4 部署生效**：master HEAD（含 daemon-liveness 线 C3/C5 修复 `eecd04d`/`019c5c6`）→ `refresh_shared_runtime.ps1` 完整部署刷新，TaskId 用 `T-1795895017560-df957d88`（T8-R-01，部署为其开工前置环境刷新）。
  2. **T8-R-01 放行**：本记录即放行凭证——卡上「领取前需主理人放行」约定经用户裁定解除，放行后本团队领取执行（audit，3 steps）。
  3. **G-2/G-3 建卡裁定通过**：合并建 1 张卡（T12 编号段），批次 4 候选，action=audit。
  4. **submit_verdict 枚举映射建卡裁定通过**：工具壳契约漂移类，fix 单。

### 2. 执行边界

- T6-02（`T-1795894872707-25b337dc`）仍由领取会话执行中（step#1 audit 已落 master `82935bf`），本团队继续不介入。
- daemon-liveness 根修卡（`T-1795912295988-d2241a30`）由独立线执行中（master 已落 step#1/step#2 两提交），本团队不介入；本次部署从 master HEAD 构建将其已提交的 fix 带入 runtime。

### 3. 边界声明

- 本记录为纯文档追加，零 daemon 写操作、零生产代码；未改写记录 ①–⑬ 任何历史行。部署结果与建卡回执待动作完成后入 ⑮。

---

## 追加记录 ⑮ — G-4 部署实录 + 两卡建卡回执 + T8-R-01 执行启动（2026-11-29，用户执行令下 planner/executor 记账）

### 1. G-4 部署刷新实录（O-2 模式复用）

- **部署源**：master @ `82935bf`（干净 worktree `runs/deploy-g4`，主工作树未提交改动零泄漏）；TaskId `T-1795895017560-df957d88`（T8-R-01，部署为其开工前置环境刷新）。
- **C3/C5 修复实战生效（本次部署最大收获）**：`Start-DaemonDetached` CreateProcess breakaway 返回 **ERROR_ACCESS_DENIED(5)** → 新逻辑自动改走 **WMI 中介**（WmiPrvSE 代启，不在调用方 job object）→ daemon 启动成功。上次部署（⑫）同路径直接 throw 失败——G-4 缺口已闭合。
- **evidence status=failed（误报，如实记录）**：回执 `20261129-111436-82935bf1b7f4-32bcfbb8.json` status=failed，error=「daemon 已退出或无法读取 executable path」——健康等待未检测到 WMI 代启的 daemon 进程（脚本拿到的是 cmd 包装 pid 43728）。**daemon 实际存活**（PID 25416，11:42:29 起，health ok / schema 61），换装与启动均已生效，仅脚本的进程检测口径未覆盖 WMI 代启路径（登记回 daemon-liveness 线）。
- **脚本 nit（登记回 daemon-liveness 线）**：`refresh_shared_runtime.ps1:741` `$coreDeployed.Count` 在 Set-StrictMode 下报 PropertyNotFoundStrict（$coreDeployed 某路径为标量）——证据已写入后触发，不影响部署本体。
- **铁律三重核验**：① manifest `daemon_binary_sha256` = `60a6786f225794bd…` 与 runtime/current 二进制 sha256 完全一致；② 版本戳 `82935bf1b7f4` = 部署源 master HEAD `82935bf` 前 12 位；③ 运行时行为实证——C3/C5 修复（WMI 中介）在本次部署中实战生效（上条），Rust 侧 REQ-RG 线 9 提交（`c33be11`/`10aa74d`/`0cd5812`/`4b9a9f8`/`e6a5f5f`/`17e8fb3`/`3766ca7`/`eecb31a`/`26da8eb`）随构建带入，全为英文标识无中文字符串（铁律串核验以 hash + 版本戳 + 行为实证替代）。
- **环境发现（重要，防未来误读）**：daemon 实际使用 registry = `C:/var/lib/callwarden/registry.db`（`CW_DAEMON_DATA_ROOT` 默认路径，workspace_id **1193**，snapshot `b03e240214fb9c78`）；`~/.callwarden/registry.db`（workspace_id **207**，snapshot `64e25edc28019f0f`）是另一份。task.report 的 snapshot 校验用**前者**——传后者报 `E_TASK_REPORT_SNAPSHOT_MISMATCH`。双 registry 并存，写路径一律以 `C:/var/lib/callwarden/registry.db` 为准。

### 2. 建卡回执（两卡 + 一误建留档）

- **G-2/G-3 合并卡 = `T-1795922748200-6a86a970`**（T12）：open，3 steps（G-2 写事务读路径分歧定位 / G-3 `handle_lease_status` 过期判定定位 / 修复方案产出），target `task_collab_verdict.rs` + `task_collab_lease.rs` + 方案文档；三角色合同注入（contract `e591428b…`，revision 1）。action=audit（只定位，修复单另立）。
- **submit_verdict 映射卡 = `T-1795922837228-250a8a00`**：open，2 steps（fix：phase/overall legacy→v1 映射，复用 `verdict-normalization/v1` 冻结基准；test：全枚举覆盖 + C-1 孪生声明），target `server/tools/tools_collab.py` + `tests/test_http_governance_error_cutover.py`；三角色合同注入（contract `81b17994…`）。决策点已写入卡片：unclear/abstain → UNVERIFIED 非写枚举，处置需 executor/reviewer 裁定。
- **误建留档 = `T-1795922510703-1e95366c`**（probe）：task.create 参数试探时误建（空 title='probe'，无 steps 无合同），task.supersede 需 superseding_id（无替代卡，语义不符）故留档不删；无 steps 无合同不进定时器，无实际影响。

### 3. T8-R-01 执行启动

- executor 身份注册：`preq-continue-executor` / `inst-preqcont-exec-20261129-01` / `sess-preqcont-20261129-1105` / `sage-s2.1-flash`（五元组齐全，instance 非空）。
- lease **`L-ec460081b9aca7a3`**（fencing=1，executor）领取成功；step#0（仅并行复现）in_progress：`cargo test --lib daemon::workspace --test-threads=16` 后台运行，日志 `.t8r01_repro_run1.log`。
- task.report（step#0 in_progress）因 daemon 写事务锁持续超时未落（读路径正常，共享 daemon 资源竞争；T6-02 领取会话同 daemon 执行中）——待锁释放后重试补报，不伪造报告时点。

### 4. 边界声明

- 部署为用户执行令授权动作；建卡为 daemon 写操作（planner 职责，参数经 MCP 工具壳同路径）；本记录为纯文档追加，未改写记录 ①–⑭ 任何历史行。

## 追加记录 ⑯ — T8-R-01 全链闭环：verdict → apply → close → 租约清零（2026-11-29，reviewer/adjudicator 记账）

### 1. 裁决与关单回执（daemon 权威路径，全部持真实 lease 凭证）

- **verdict**：`V-04f07e2feb4da6f2af44f466`（event **957**，phase=blind_first_pass，overall=pass，1 条 observation：内存口径差异）；reviewer 独立复核（step#0/1/2 全部数字从原始日志重算一致；evidence `docs/evidence/t8r01-step2-findings.md` sha256 `7c5d4c0a8ed0905c…`）。
- **阻塞解除**：executor 租约 `L-8c6daee4de08e2da`（fencing=2）active 未释放曾致 `governance_blocked`（blocking=「存在 active 未过期 lease（executor），等待其释放」）；`lease.release` 于 1795937403 释放后路由解锁（review_pending / READY，blocking=[]）。
- **task.apply**：`{"status": "applied", "applied_at": 1795937522.2978487, "reviewer": "preq-continue-reviewer"}` → event **18860**（review→applied）。
- **task.close**：`{"status": "closed", "closed_at": 1795937522.3269284, "completed_assignments": ["A-380e006a3d70255aeb4ce3a0", "A-51d9edbf485c86399f556ffd", "A-885cd6326e4e3c9082de4a56"]}` → event **18861**（applied→closed）+ 18862-64（assignment_completed×3）。
- **终态核验**：`status=closed / lifecycle_status=closed / workflow_status=completed`（task.status 三口径一致），3/3 steps done，事件链完整：18836(reported) → 18840(handoff_structured) → 18860(applied) → 18861(closed) → 18862-64。

### 2. 租约台账（三角色全清零）

| 角色 | lease_id | fencing | 释放时点 | 状态 |
|---|---|---|---|---|
| executor | `L-8c6daee4de08e2da` | 2 | 1795937403 | released |
| reviewer | `L-7502c8f3f5e8e430` | 1 | 1795937653 | released |
| adjudicator | `L-57e9063a1597026b` | 1 | 1795937654 | released |

### 3. 机制发现（A′ 环实证，防未来误读）

- **task.apply/task.close 的租约门禁硬编码 role="reviewer"**（`task_collab_lifecycle_apply.rs:124-132` / `:232-240` → `validate_lease_for_mutation`）：校验 lease_token + fencing_counter + **holder 身份三元组（agent_id/session_id/model_id）必须等于 reviewer lease 持有人**。adjudicator 执行关单时 identity 三元组取 reviewer lease 持有人（与 A′ 环「identity 三元组=lease holder」一致）；adjudicator 独立身份的角色门禁走 verdict.submit 路径（`validate_reviewer_lease_for_adjudication`，要求 identity.role=adjudicator + reviewer lease token）。
- **T4 先例复盘一致**：reviewer verdict pass → apply/close 直接执行，**无需 reviewer→adjudicator handoff**（handler 以 verdict 入账 + reviewer lease 为准；governance projection 由 handoff 驱动、仅 advisory）。
- **review.state 滞后现象**：verdict 入账（event 957）后 task.status 的 review.state 仍为 pending——routing 由 handoff 事件驱动，不回写 review 状态机；apply 门禁直查 `task_verdict_events`，不受其影响，不构成放行缺口。
- reviewer 租约 1h TTL 临近过期（close 于过期前 ~5 分钟完成）——多角色长链操作需预留租约余量，过期不可 renew 只能重领（fencing 递增）。

### 4. 边界声明

- 本记录为纯文档追加 + daemon 治理写（lease.release / task.apply / task.close，均持合法 lease 凭证与身份三元组）；未改写记录 ①–⑮ 任何历史行。临时取证脚本 `_t8r01_*.py` 已清理。**批次 4 执行令四项全部落地**：G-4 部署刷新 ✅ / T8-R-01 放行+执行+闭环 ✅ / G-2·G-3 建卡 ✅ / submit_verdict 建卡 ✅。

---

## 追加记录 ⑰ — submit_verdict fix 卡 + G-2/G-3 audit 卡双闭环：两 commit + 两 verdict + 修复单建议（2026-11-29，主理人执行链记账）

### 1. submit_verdict fix 卡（T-1795922837228-250a8a00）全链闭环

- **交付**：commit `9a2d8fe`（fb212dc..9a2d8fe 已 push）——tools_collab.py 常量修正 + `_normalize_verdict_enum` 归一函数 + submit_verdict 接线 + docstring；14 新用例（TestSubmitVerdictEnumNormalization）；i18n 双语 2 key（collab_verdict_overall_unverifiable / collab_verdict_enum_invalid）。测试 426 passed / 0 failed（目标 115 + 直接受关 127 + 受影响全 13 文件 426）。
- **决策点裁定**：abstain/unclear 本地结构化拒绝（E_VERDICT_OVERALL_INVALID）而非映射 block——UNVERIFIED 是 gate 投影态（非写枚举），把「未定」伪造成「否决」会篡改评审语义；reviewer 必须显式裁定 pass/block。
- **治理链**：executor（agent-svcard-exec / inst-svcard-exec-7f3a91c2）register→lease L-35cdb3bc8f82265c(fencing=1)→report step#0/step#1→handoff（event 18894）；reviewer（agent-svcard-review / inst-svcard-review-2b8e04d7）独立复核（目标文件 115 用例重跑全绿）→verdict **V-e51b725df57559a584d2572c**（event **958**，blind_first_pass，pass）；adjudicator（agent-svcard-adj / inst-svcard-adj-9c41b3e8）apply（event 序列 applied @1795945325.37）→close（closed @1795945325.48，2 assignments 收口）。
- **终态**：closed / closed / completed；三租约 released（executor L-35cdb3bc / reviewer L-b84ca263 / adjudicator L-9f830ca2）。
- **证据**：docs/evidence/t-svcard-step1-test-evidence.md + t-svcard-step1-pytest-final.log（git add -f 全局 *.log 忽略规则）。
- **Adjacent finding（不阻断）**：mcp_server.py:127 中文字面量先在红（他线 ae78373 引入），未修。

### 2. G-2/G-3 audit 卡（T-1795922748200-6a86a970）全链闭环

- **G-2 定性推翻（本卡核心发现）**：原始定性「WAL 陈旧读」不成立——四场景复现实验（.design/preq/_g2_repro.py）证明单连接 WAL 下 autocommit 读与 BEGIN IMMEDIATE 读从不相悖（s1-s3 一致；s4 仅显式挂起读事务固定旧快照，verdict 不属该形态）。真凶：**http_server.rs `store_result` 对 mutation 方法无论成败都 `UPDATE http_dedup SET response_json`**（verdict.submit 在 PROTECTED_MUTATION_METHODS）——verdict #1 失败响应被缓存，同 request_id 重试被 Replay 重放缓存失败（不真实执行），改参数触发 E_REQUEST_ID_REUSE_MISMATCH。时间线证据：event 18415（review 生效 @1795849732.81）早于 verdict #2 成功（lease #2 窗口 1795849~1795852522）——不存在持久陈旧读；「三度被拒」中至少两次是 dedup 重放/拦截，wal_checkpoint(PASSIVE) 系安慰剂处置。
- **G-3 定性成立**：handle_lease_status（task_collab_lease.rs:1915）直返 DB status 列（:1991），无 expires_at 与权威时钟比较——写路径 validate_lease_for_mutation 有 E_LEASE_EXPIRED 判定而读路径无，语义分裂。活体复现：lease.status(T10 executor) 返回 active，expires_at=1795844589 已过期约 28.1 小时。
- **审计文档**：docs/design/daemon-infra-g2g3-audit.md（两病灶定性/复现实验/源码定位/时间线证据/修复方案 A-B-C 风险评估）。
- **治理链**：executor（agent-g23-audit-exec / inst-g23-audit-exec-5d27c1a9）lease L-293f5133f6db0050(fencing=1)→report step#0/1/2→handoff（event 18906）；reviewer（agent-g23-audit-review / inst-g23-audit-review-8e52f4b1）独立复核（复现实验重跑四场景结论全吻合）→verdict **V-e3121968ade6230bab7fc3ca**（event **959**，blind_first_pass，pass，8 clause_results 全 pass）；adjudicator（agent-g23-audit-adj / inst-g23-audit-adj-1a93c7e5）apply（applied @1795946069.29）→close（closed @1795946069.38，3 assignments 收口）。
- **终态**：closed / closed / completed；三租约 released（executor L-293f5133 / reviewer L-2fe81901 / adjudicator L-eb7ddc25）。

### 3. 修复单建议（待主理人裁定立单）

1. **G-2-FIX**：http_server.rs `store_result` 失败响应不缓存（方案 A：成功幂等重放 + 失败可重试），附回归测试（mutation 失败后同 request_id 重试须真实执行）。
2. **G-3-FIX**：task_collab_lease.rs `handle_lease_status` 惰性过期投影（方案 A：expires_at<now 投影 status=expired，只读不改 DB），附测试。

### 4. 边界声明

- 本记录为纯文档追加 + daemon 治理写（report/handoff/verdict/apply/close/lease.release，均持合法 lease 凭证与身份三元组）；未改写记录 ①–⑯ 任何历史行。临时脚本 `_svcard_*.py` / `_g23_*.py` / `_g2_repro.py` 中治理链脚本已清理，`_g2_repro.py` 复现脚本随 commit 入库（.design/preq/）。

---

## 追加记录 ⑱ — G-2-FIX / G-3-FIX 两修复单全链闭环：A′ status 列 + 惰性过期投影（2026-11-29，主理人执行链记账）

### 1. G-2-FIX（T-1795947698420-bedcbfb3）全链闭环

- **交付**：commit `c8a7425`——http_server.rs DedupStore A′ 方案：http_dedup 加 `status` 列（in_flight/done/failed）+ 旧库 ALTER TABLE 迁移（response_json 非空回填 done）。
- **方案演进（对 audit 方案 A 的修正）**：初版「失败即 DELETE 占位行」在全量测试暴露 MISMATCH 守卫丢失（`test_duplicate_mutation_request_id_returns_original` 第三断言得 E_PRINCIPAL_WORKSPACE_REQUIRED 而非 E_REQUEST_ID_REUSE_MISMATCH——DELETE 丢 params_hash 记忆）。定稿 A′：failed 行保留 params_hash（守卫不丢），同参数重试再武装为 in_flight 返回 `ReArmed`（新增 enum 变体），成功才写 response_json+done。
- **ReArmed 轮询语义（A′ 核心设计）**：multipart 入口 ReArmed 不进 202 异步受理——否则轮询遇失败场景永远收到 202（`test_rpc_multipart_refresh_poll_replays_final_result` 复现）；ReArmed 须同步执行返回当次结果（含失败原因）。/v1/rpc 同步路径 First/ReArmed 同等 break。
- **启动清理修正**：只删 `status='in_flight'` 崩残留；failed 行跨重启保留（重启后再武装 First + MISMATCH 守卫保持）。
- **测试**：单测三测重写/扩充（failure 含换参数 Mismatch 断言 + DB status/params_hash 断言；stale 含 failed 跨重启断言）；全量 `cargo test -p callwarden-core --lib` **2259 passed / 0 failed / 1 ignored**（MSVC 隔离构建 CARGO_TARGET_DIR+PYO3_CONFIG_FILE+MSVC link 前置）。修复的 4 红：duplicate_mutation / multipart_refresh_poll（A′ 前红）+ 2 个 G-3 binding。
- **治理链**：executor（agent-g2fix-executor / sess-g2fix-exec-20261129）register→lease→report step#0/1（**report 最后一步自动推进 review 并创建 reviewer assignment**——handoff 的 report_request_id 传新值报 E_HANDOFF_REPORT_NOT_FOUND，实际冗余）；reviewer（agent-g2fix-reviewer）独立复核（dedup 10/10 + multipart 3/3 + duplicate 1/1 重跑，docs/evidence/t-g2fix-review-verify.log）→verdict **V-ba79dd3be60a0ae6282d5bba**（event 962，blind_first_pass，pass，6 clause_results）；adjudicator（agent-g2fix-adjudicator）apply（applied @1795954313.68）→close（closed @1795954313.73，2 assignments 收口）。
- **终态**：closed / closed；三租约 released。
- **证据**：docs/evidence/t-g2fix-cargo-test.log（全量）+ t-g2fix-review-verify.log（独立复核）。

### 2. G-3-FIX（T-1795947698505-ed0f98c7）全链闭环

- **交付**：commit `b4b3d5e`——task_collab_lease.rs handle_lease_status 读路径惰性过期投影：DB status=active 且 `clock.now_secs() as f64 > expires_at` 时投影 status="expired"（只读不改 DB，expires_at/released_at 保留；无 clock 保持原语义；判定镜像写路径 validate_lease_for_mutation）。
- **测试**：新增 test_lease_status_projects_expired_for_expired_active_lease（过期投影 + DB 行仍 active 断言）+ test_lease_status_keeps_active_for_unexpired_lease（回归保护）；两测试补 `seed_task_binding`（seed_workspace 只预置固定 task id 列表，自定义 id 须显式绑定）。
- **治理链**：executor（agent-g3fix-executor）report step#0/1（自动推进 review）；reviewer（agent-g3fix-reviewer）独立复核（lease_status 3/3 重跑，docs/evidence/t-g3fix-review-verify.log）→verdict **V-f9ee0a09c4ea891c26b5aa61**（event 963，blind_first_pass，pass，5 clause_results）；adjudicator（agent-g3fix-adjudicator）apply（applied @1795954402.78）→close（closed @1795954402.81，2 assignments 收口）。
- **终态**：closed / closed；三租约 released。

### 3. 机制发现（防未来误读）

- **task.report 的 snapshot 校验源是 daemon 进程内存态，不是 registry.db**：snapshot.publish 返回 snapshot_id 但**不写回 registry.db 的 daemon_workspaces 行**（实测 publish 后 registry 仍为旧值 64e25edc28019f0f）；daemon 重启后内存态丢失（snapshot.list_workspaces 返回空）→ report 报 E_TASK_REPORT_SNAPSHOT_MISMATCH。**fresh_snapshot 唯一正确实现 = 现场调 snapshot.publish 取返回的 snapshot_id**（内容派生 id 幂等；daemon 刚重启时 publish 同时完成内存态重建）。registry.db 读数只能当历史参考。
- **report 最后一步自动 handoff**：daemon 在最后一步 report 入账时自动 in_progress→review 并 queued reviewer assignment；显式 task.handoff 在此之后冗余，且其 report_request_id 参数必须引用已持久化的 report request_id（传新值 E_HANDOFF_REPORT_NOT_FOUND）。
- workflow_status=governance_blocked = 等 reviewer verdict 的正常中间态，非故障。

### 4. 边界声明

- 本记录为纯文档追加 + daemon 治理写（report/verdict/apply/close/lease.release，均持合法 lease 凭证与身份三元组）；未改写记录 ①–⑰ 任何历史行。部署（refresh_shared_runtime.ps1 以 G-3 TaskId 注入）在本记录落盘后执行，结果见追加记录或部署证据。

### 5. 部署与活体验证（⑱ 补记，同日）

- **部署**：`refresh_shared_runtime.ps1 -TaskId T-1795947698505-ed0f98c7 -Configuration release` → runtime refresh **20261129-202621-b4b3d5e198ac-2f76d683**（含 G-2 commit c8a7425 + G-3 commit b4b3d5e），daemon PID 26344，验证证据 `C:/Users/wanpi/.callwarden/runtime/evidence/20261129-202621-b4b3d5e198ac-2f76d683.json`。
- **G-3 活体验证 PASS**：DB status=active、expires_at=1786461770（过期 100+ 天）的 lease，部署后 lease.status 返回 **expired**（修复前返回 active——audit 病灶活体消除）。
- **G-2 活体验证 PASS**：部署后 daemon 打开的 `~/.callwarden/http-dedup-v1.sqlite` 已带 `status` 列（ALTER TABLE 迁移生效），766 行历史成功记录回填 done。
- 临时治理脚本 `_g23fix_create_cards.py` / `_g2fix_exec.py` / `_g2fix_review_adj.py` / `_g3fix_exec.py` / `_g3fix_review_adj.py` / `_retry_report_step0.py` 已清理（token 目录 `~/.callwarden-g2fix` / `~/.callwarden-g3fix` 在 repo 外）。
