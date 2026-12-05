# Reviewer Verdict R1 · T-1795466682197-466d7dd0「深读 orca：worktree 并行编排实现」

- dispatch_id：DSP-REV-T1795466682197-R1-20261201
- 评审官：agent_id=callwarden-alm-reviewer-t1795466682197-r1，role=reviewer，phase=blind_first_pass
- 评审版本（snapshot 派生值）：`359d56e`（master 血统；`7778712` + `17c8073` + `359d56e` 三提交均已 `git merge-base --is-ancestor … master` 实证）
- 合同：TC-T-1795466682197-466d7dd0 rev=1 sha256:28b509c0cc8d3d586074c557671cc50514bb658c48309946a6299519c4e74427；角色合同 rcl-…-reviewer rev=1 sha256:3e8debc9…（与 `task next-action` 实时投影逐字一致）
- 治理通道：CLI（canonical workspace `C:/git_work/callwarden`）；开工预检通过（`cw.py task next-action --json` 只读探针 + 本轮 verdict/handoff 写入）。
- 独立性：本人身份为本次全新注册（agent.register 回执 status=registered），与 executor（legacy 流程 callwarden-exec-worker-fa2e）的 agent_instance_id / session_id 均不同。
- 审查对象：orca 参考仓 `testcode/orca` HEAD `02a1251c2d721a29e3b69848bc793f1e3aa21ef0`（与深读时一致，**无漂移**；`orca@1.4.176-rc.1`），工作树 `git status --porcelain` 为空（**只读参考物未被改动**）。

## 一、审查方法

1. 固定版本：核对三提交落在 master 血统，orca HEAD 与证据声明一致。
2. 出处真实性：对 14 条可借鉴点中的 **13 条**逐条以 `sed -n` 抽取 orca 源码实际行内容核对（覆盖三个重点方向全部 14 条所属文件中的 6 个文件），每条至少核对 2-8 个行锚点。
3. 数量与覆盖：核对 located-files 声称的 5 个核心文件 + 行数；核对回填报告 74-87 条目与 borrowings 文件的逐条映射。
4. 范围纪律：`git show --stat` 三提交仅触 docs/；orca 仓 status 干净。

## 二、出处核对表（13/14 条逐字命中）

| 借鉴点 | 分类 | 核对锚点（实测） | 结果 |
|---|---|---|---|
| 1 单飞扫描+mutation generation（→74） | 可直接落地 | worktree.ts L694/L697/L709/L717/L753(Why)/L754(key 四元)/L931/L744/L909 | ✅ 逐字命中 |
| 2 写后 finally 失效+不吞错（→80） | 需改造 | worktree.ts L790(Why)/L791-792(console.warn+return [])/L918/L932 | ✅ 命中 |
| 3 延迟目录删除（→83） | 需改造 | worktree.ts L1184(函数签名)✅；**L1187-1189 声称 WSL 例外——实测为函数参数行；WSL 例外实际在 L1190-1193；L1193-1199 声称干净证明——实际在 L1194-1200**（语义均属实，子锚点偏移 1-3 行） | ⚠️ 部分偏移（🟡） |
| 4 SSH/folder/runtime 多宿主（→86） | 不适用 | ipc/worktrees.ts L2394-2395(remove 注册)/L2404-2412(inFlight 去重)/L2425(pty_sweep)/L2427-2430(ownerHost fence+Why) | ✅ 命中 |
| 5 单类 Coordinator 收敛（→79） | 需改造（报告列可直接落地，见 💭-2） | coordinator.ts L84/L140/L161(Why 早停)/L205-212(tick 顺序) | ✅ 命中 |
| 6 并发槽位+每 tick 单建（→75） | 可直接落地 | coordinator.ts L79(=4)/L354/L362/L369-375(Why 单建) | ✅ 命中 |
| 7 drift 门禁不烧熔断（→81） | 需改造 | coordinator.ts L43(=20)/L398-399(Why)/L416-425(静默 return)/L448-449(strippedSpec)/L485 | ✅ 命中 |
| 8 决策门人工裁决（→82） | 需改造 | coordinator.ts L342-343(Why 不 auto-resolve)；db.ts L6586-6599(createGate) | ✅ 命中 |
| 9 decompose 未实现反例（→87） | 不适用 | coordinator.ts L192-203(Why 注释+抛错) | ✅ 命中 |
| 10 DAG 事务内提升（→76） | 可直接落地 | db.ts L3774(createTask)/L3794-3803(依赖校验+status)/L3941(调用点)/L3949(promoteReadyTasks) | ✅ 命中 |
| 11 handle+pane 双身份锁（→77） | 可直接落地 | db.ts L6156/L6168-6170(仅 ready)/L6172-6179(pane 锁 Why)/L6181-6185(failure_count MAX) | ✅ 命中 |
| 12 熔断 3 次+回 ready（→78） | 可直接落地 | db.ts L6554(failDispatch)/L6563(≥3→circuit_broken)/L561(CHECK)/L6575(Why 回 ready)/L6576 | ✅ 命中 |
| 13 squash 三重证明（→84） | 需改造 | git-branch-cleanup.ts L9(=200)/L48/L65/L86(fetch --prune)/L109/L115(merge-tree)/L146(cherry)/L166/L174(patch-id --stable)/L178/L197-199/L212-217(Why)/L229/L261 | ✅ 命中 |
| 14 HMAC 会话绑定（→85） | 需改造 | agent-session-claim-identity.ts L52(realpathSync)/L56/L88/L101(createClaim)/L112-120/L121-126/L130-135(双 digest)/L141/L154(0o600) | ✅ 命中 |

核对方式：全部为本轮对 `testcode/orca`（HEAD `02a1251`）的 `sed -n`/`grep -n` 实际输出，非引用 executor 证据文本。

## 三、覆盖矩阵

| 改动点 | 核验方式 | 覆盖 | 缺口 |
|---|---|---|---|
| 7778712 located-files（5 核心文件+34 锚点） | git show 全文 + orca 源码抽样复验 | 5 文件、行数（1638/546/6807/282/3473/177）与 HEAD 全部实证一致 | "34 处行锚点"内部计数未逐条重算（抽样命中率高，见未覆盖路径） |
| 17c8073 borrowings（14 条） | 13 条逐字核验 | 三方向全覆盖（A:1-4，B:5-9，C:10-14）；负向验证第 9 条反例属实 | 第 3 条 2 处子锚点偏移（🟡-1） |
| 359d56e 回填报告 74-87 | 与 borrowings 逐条映射比对 | 14 条编号、内容、file:line 一致 | 79 条分类与 borrowings 第 5 条不一致（💭-2，报告文内有解释） |
| 范围纪律 | git show --stat + orca status | 三提交仅 docs/；orca 仓零改动 | 无 |
| 台账/evidence | dispatch 声明 + 目录实测 | `evidence/T-1795466682197-466d7dd0/` 原为空目录（legacy 线无 evidence 沉淀） | 属 legacy 流程系统性口径，本轮由 reviewer 补写本目录 |

## 四、Findings（无 🔴；1 🟡 + 2 💭 → PASS）

- 🟡 **F1（owner_route=executor，scope=in_scope，blocking=false）borrowings 第 3 条与报告 83 条的子锚点偏移**
  - 位置：`docs/evidence/T-1795466682197-466d7dd0-orca-deepread-borrowings.md` 第 3 条；`docs/reports/testcode-11-repo-analysis-2026-11-23.md` 第 83 条。
  - 现象：声称 WSL 例外在 `worktree.ts L1187-1189`——实测 L1187-1189 为 `tryRemoveWorktreeWithDeferredDirectoryDeletion` 的参数续行；WSL 例外（Why 注释+条件判断）实际在 **L1190-1193**。声称 force=false 干净证明在 `L1193-1199`——实际在 **L1194-1200**。函数级锚点 L1184 与三条机制描述（rename 到 trash / 清 git 注册 / 异步删）均属实。
  - 影响：证据文本同时声称"行锚点逐字核对 34/34 命中"，该断言对此 2 处子锚点不成立，属验证声明的准确性瑕疵；结论本身可溯源、语义正确，不阻塞交付。
  - 修好条件：把两处子锚点改为 L1190-1193 与 L1194-1200（borrowings 第 3 条 + 报告 83 条同步），并复核"34/34"计数（若按修正后口径应如实改写为 32-34/34 或重跑全量核对）。
- 💭 **F2（scope=in_scope）borrowings 第 5 条（需改造）与报告 79 条（列于"可直接落地（74-79）"标题下）分类不一致**
  - 报告 79 条文内有自解释（"故列可直接落地的是状态机语义，非整体实现"），内容无矛盾；建议回填时在 borrowings 第 5 条同步加一行标注，或把报告 79 移入"需改造"段，避免读者对照两文档时误判口径。
- 💭 **F3（scope=governance，非本卡缺陷）**：located-files 声称步骤 0"逐字核验 34 处行锚点"——本轮抽样复验 located-files 引用锚点全部命中，但 34 的内部清单未随证据留痕（无法逐条重算）。建议后续深读卡把锚点清单落成可重跑的核对表。

## 五、未覆盖路径（明确列出，不留空）

1. "34 处行锚点"的完整逐条重算未执行（抽查了 13/14 条借鉴点、6 个文件的 60+ 锚点，全部命中除 F1 两处外）。
2. located-files "负向验证捕获 L2394→L2395 偏移已修正"的历史过程声明：最终态 L2394-2395 已实证（`worktrees:remove` handler 注册块首行/通道名行），但修正前的初筛值无从复核。
3. executor 证据文内声称的 daemon RPC 往返（agent.register/claim/report 等）为历史记录，本轮未重放；本轮以本人自己的 next-action/lease/verdict/handoff 往返作为治理通道独立证据。
4. orca `package.json` 版本号 `orca@1.4.176-rc.1` 未复核（非结论支撑锚点）。
5. 回填报告其余 11 仓段落（1-73）不在本卡 diff 面（仅动 4 行上下文），未评审。

## 六、结论

**PASS**（overall=pass）。核心判据"结论有真实出处"成立：13/14 条借鉴点逐字溯源命中，5 个核心文件与 HEAD 无漂移，三方向覆盖齐全，零代码改动、orca 只读参考物未被动。findings 以 JSON 数组随 verdict 提交（1 🟡 + 2 💭 全量列报）。

评审官声明：本轮未 apply/close/supersede，未改任何被评审文件，未动他人工作树；lease token 仅存进程内存。
