# T6-02 裁决记账（Adjudication Record）

- 任务：`T-1795911337314-9cb49918`
- 标题：T6 泄漏定位重锚定与安全实测修正卡
- 裁决时刻：2026-11-29 14:39（applied `1795934358` / closed `1795934361`）
- 终态：`status=closed` / `lifecycle_status=closed` / `workflow_status=completed` / progress `5/5 = 100%`
- 裁决者：`callwarden-alm-adjudicator-2`（`cwalm-adj-inst-t6-t602-close-01` / `cwalm-adj-sess-t6-t602-close-01` / `deepseek-v4.1-flash` / `adjudicator`）
- 租约：`L-d7f292d22361139f`，role=reviewer（= 投影 `authorization.lease_role`），fencing=3，`released_at=1795934387`

## 一、裁决结论

**CLOSED（APPROVED）**。采纳最新裁决 `V-7347b28a6bfd0d275b0ccc27`（overall=pass，phase=blind_first_pass，step=`S-eae6b2e80efd38ce09f34edd`，snapshot=`123f769d44fae400`，submitted_at=1795932163，`task_verdict_events` event 956），clause_results 10 条全 pass（1 条 pass_with_note）。

旧裁决 `V-83481748bcc90d5e9ab3c718`（overall=block，event 954）**原样保留未覆盖**。

## 二、治理链完整轨迹

| 阶段 | 角色 | 结果 |
|---|---|---|
| step#0 / #1 | executor | audit done |
| step#2 / #3 | executor | test done |
| 首轮评审 | reviewer | `V-83481748bcc90d5e9ab3c718` BLOCKED，9 findings（F1/F3 blocker、F2/S1/S2/S3 suggestion、N1 nit、A1/A2 adjacent） |
| step#4 `fix_defect` | executor | `S-eae6b2e80efd38ce09f34edd`，提交 `7503acb`（+104/−28，2 文件），report `req-t6-02-revise-03` |
| 复评 | reviewer | `V-7347b28a6bfd0d275b0ccc27` PASS，9 条 findings 全部关闭，新增 R1/R2/R3 非阻塞 |
| 裁决 | adjudicator | `task.apply` event **18853**（review→applied）、`task.close` event **18854**（applied→closed） |

## 三、PASS 之后的改动追认（核心裁定）

提交时间序：

| 时刻 | 提交 | 性质 |
|---|---|---|
| 13:39:37 | `7503acb` REVISE 整改主体 | 已 report |
| 13:57:51 | `1e5ad85` step1 偏移改分段常数（`≤2381→+112`、`≥2392→+117`） | 未单独 report，**且未被 verdict 覆盖**（见 §八更正；snapshot 已于 13:43:36 冻结）。其内容由主理人逐行复核 + reviewer 独立得出同一结论（§8.6），但不构成 verdict 覆盖 |
| 14:12:01 | `0212e97` 修 R1/R2（`step2-verification.md` 2 行） | 未走 report，主理人代执行 → **裁定追认** |

**追认理由（裁决者逐数字独立复算）**：

1. `git show 0212e97 --stat` = 1 file changed, 2 insertions(+), 2 deletions(-)，两个 hunk 分别落在 §11（:302-305）与 §13.1（:382-385），无第三处、无空白级夹带。
2. R1 的四个数字全部为真：`git rev-list --count ff7314a..82935bf` = 20、`--no-merges` = 20、按文件 `fs_handlers.rs` = 2、`rust_ext/src` = 6。
3. R2 三项全落：标注 tree/testbin 对象、改「未观测到越线」、标采样分辨率约 2.5s。`1,868,984` / `1,921,880` 与 `step2-summary.json` 的 `test_peak_testbin_kb` / `test_peak_tree_kb` 完全一致；「同刻」经 CSV 核验为 `elapsed=537.462s` 单 tick 同时取到两值；「护栏判据为 `tree_total`」经 `step2-sampler.py.txt:235` 源码核实。
4. **变更方向是收紧不是放宽**：结论强度只降不升，不可能把本该 BLOCKED 的评审抬成 PASS。
5. **零扩容（就 `0212e97` 本身而言）**：5 个数据文件哈希未动、`.design` 工件三值未动、`step1-candidate-ranking.md` 在 `0212e97` 中未动 —— 它保持 `1e5ad85` 之后的 `41ead4aa`（注意：相对 `7503acb` 的 `52ad456e` 已被 `1e5ad85` 改变，两笔要分开算，不可合并成「step1 未变」）。
6. R3 未改**合规**：其 fix_condition 原文为「可选…不修不影响验收」，且 `:197` 紧邻的 `:199` 与 `:202-205` 已给全双锚与两行实读。

## 四、不变量复核值（裁决者自取）

| 项 | 值 |
|---|---|
| `.design/t6-02-card-fix/requirements-brief.md` | `12977 B` / `sha256=937c40359cc1a4afabdcf50162df8ccb599ff7190ddd5342b03b9d44c2ce0627` / mtime `2026-11-29 07:55:42` |
| `step0-misanchor-verification.md` | `57287e2f` |
| `step1-candidate-ranking.md` | `41ead4aa` |
| `step2-verification.md` | `311c8dd7`（step#4 report 时）→ `312d11cd`（`0212e97` 后）→ `fdc50c63`（缺口 #5 修补后），**哈希漂移见 §八** |
| `step2-cargo-output.log.txt` | `d08ab810` |
| `step2-rss-curve.csv` | `b7e745dd` |
| `step2-sampler.py.txt` | `8057efc3` |
| `step2-summary.json` | `b301a1e6` |
| 判据 A 反向断言正则 | **0 命中**（rc=1） |

## 五、实测主结论（本卡产出）

在 `82935bf` + 独立 worktree + `--skip snapshot_state` + `CARGO_BUILD_JOBS=2` 下，`cargo test --lib`（2188 tests）运行 23m44s：

- **900s 窗口内未复现单进程单调递增型泄漏**；测试期峰值 tree `1,921,880 KB`（=1.83 GB，2GB 阈值 **91.64%**）、testbin `1,868,984 KB`（=1.78 GB）
- 531–545s 出现 1.78 GB 瞬态尖峰（test+18.9s，20 秒内自释放），随后 870 秒恒定在 92–95 MB
- 主证据为末段平台：**test 相对 `elapsed ≥ +800s`**（即 `elapsed_s − 518.585 ≥ 800`），n=**41**，span 101.2s，tree `147,244–147,264 KB`，spread **20 KB**（相对基线约 0.014%）
  > ⚠️ **口径警示（必须带限定词）**：若按**原始** `elapsed_s ≥ 800` 筛选（不减去 test 阶段起点 518.585s），同一 CSV 得到的是 n=**242**、span 618.3s、tree `145,180–150,580 KB`、spread **5,400 KB** —— 与上表差 270 倍。引用「≥+800s」时必须写明「test 相对」，否则任何人按字面复算都会得出不同结论。
- 护栏触发的是**超时 901.3s**，不是 RSS
- 测试集 2188 = 1863 ok + 0 FAILED + 1 ignored + 324 未执行
- **47 个挂起测试**全在 `daemon::workspace`（`workspace::tests` 41 + `migrate_handler_tests` 6），挂起期间 testbin 仅 92–95 MB → **行为学 hang，与内存无关**

## 六、遗留项（adjacent，不属本卡 scope）

| 编号 | 内容 | 状态 |
|---|---|---|
| A1 | `.design/**` 未入库（`git ls-files --error-unmatch` 报 did not match），设计工件无 commit 锚点，构成误订正的结构性成因 | open，**无 task_id**，建议单独立卡规范入库纪律 |
| A2 | 47 个 `daemon::workspace::*` 挂起测试，独立行为学缺陷 | open，**无有效 task_id**（历史引用 `T-1795895017560` 是截断号，需新建） |
| A3 | 全库 **510 笔 `status='active'` 但早已过期**的租约（总 active 512，仅 2 笔有效；reviewer 312 / implementer 174 / executor 18 / adjudicator 4 / tester 1 / independent_reviewer 1，最老过期于 2026-08-11）。daemon 仅在**同任务**被新租约请求时才按「已过期则覆盖」处理，跨任务无清理机制 | open，建议单独立卡 |
| A4 | `job_runner.rs` 的 `jobs` map 只 insert、无 remove/retain/clear，长跑 daemon 无界累积 | open，建议单独立卡 |

## 七、主理人代执行披露

`0212e97`（R1/R2 两行修正）由主理人在 executor 因 429 额度用尽中断后**代执行并提交**，非 executor 本人所为。裁决者已独立复核该提交内容与上述六项不变量的相容性，并裁定追认。

## 八、daemon 留痕缺口（如实登记，含一处已更正的事实错误）

> ⚠️ **本节曾写错一处，由 reviewer 在收尾时指出、主理人复核后更正**：原文写「`1e5ad85` 已被 PASS 裁决覆盖」。**该结论不成立**，原因是 verdict 绑定的是**不可变 snapshot**，而该 snapshot 生成于 `1e5ad85` 之前。更正后的覆盖分析如下。

### 8.1 关闭态是否被 verdict 覆盖（逐提交）

> **哈希口径声明（本节全部为工作区 `sha256`，前 8 位）**：`git rev-parse <commit>:<path>` 返回的是 **git blob OID（SHA-1，40 位）**，与 `sha256` 是两套完全不同的值，**不可混写**。本节初版曾把 `step2` 的 blob OID `b16cf195` 与 `step1` 的 `sha256` `52ad456e` 并列在同一行，属**同类错误**（与本卡 F2 的 `orig` vs `blob` 两套哈希同源），已由 reviewer 指出并更正。两套值的对照：

| `7503acb` 时的文件 | 字节 | 工作区 `sha256`（本节用） | git blob OID（不用于本节） |
|---|---|---|---|
| `step1-candidate-ranking.md` | 27,399 | `52ad456e` | `5c1441c6` |
| `step2-verification.md` | 29,212 | `311c8dd7` | `b16cf195` |

时间线（均为 2026-11-29）：

| 时刻 | 事件 |
|---|---|
| 13:39:37 | `7503acb` 提交（step1=`52ad456e`、step2=`311c8dd7`，均为 sha256） |
| **13:43:36** | step#4 report，绑定 `evidence_hash=311c8dd7`，**生成 snapshot `123f769d44fae400`** |
| 13:57:51 | `1e5ad85` 提交（step1 → `41ead4aa`）—— **晚于 snapshot** |
| **14:02:43** | PASS 裁决 `V-7347b28a…`，绑定 snapshot `123f769d44fae400` |
| 14:12:01 | `0212e97` 提交（step2 → `312d11cd`）—— **晚于 verdict** |
| 收尾 | 缺口 #5 修补（step2 → `fdc50c63`）—— **晚于 verdict**，见 §8.2 表 |
| 14:39:21 | apply / close |

**结论**：

| 提交 | git 留痕 | verdict 覆盖 |
|---|---|---|
| `7503acb` | ✅ | ✅ **完整覆盖**（verdict 的 snapshot/evidence_hash 均指向它） |
| `1e5ad85` | ✅ | ❌ **未覆盖**。虽在裁决时刻之前落盘，但 snapshot 已于 13:43:36 冻结，reviewer 的判据 A–G 是在 `52ad456e` 上执行的、未对 `41ead4aa` 复跑 |
| `0212e97` | ✅ | ❌ 未覆盖（晚于 verdict，主理人代执行，见第七节） |

**因此：关闭态的字节内容（step1=`41ead4aa`、step2=`fdc50c63`）未被任何 verdict 覆盖。** 这是事实，不做粉饰。

### 8.2 证据哈希与审查绑定（含缺口总表）

| 项 | 值 |
|---|---|
| step#4 report 绑定的 `evidence_hash` | `sha256:311c8dd7…`（`step2-verification.md`，report 时刻真值） |
| verdict 绑定的 snapshot | `123f769d44fae400`（13:43:36 生成） |
| 现盘 `step2-verification.md` | `fdc50c63`（29,877 B） |
| 现盘 `step1-candidate-ranking.md` | `41ead4aa` |

**缺口总表（final，五项 + 一条已修项，按 reviewer 编号）**：

| # | 缺口 | 状态 |
|---|---|---|
| 1 | **基线未被 pin**：step#4 report 绑 `311c8dd7`；attestation 只写「提交 7503acb」，**未钉 step1 的 `52ad456e`**；且「核实过」与「核对过」两词混用 | 未闭合（须 pin 哈希） |
| 2 | **`1e5ad85` 未被 verdict 覆盖**（snapshot 13:43:36 冻结，晚于其 13:57:51） | 未闭合 |
| 3 | **`0212e97` 未被 verdict 覆盖**（晚于 verdict 14:02:43） | 未闭合 |
| 4 | **规格缺陷（F3 fix_condition 自身）**：示范写法 `（偏移 +117）` **未限定作用域**，`7503acb` 照抄成块级表述。原版 `82935bf`（`c3c5f9d9`）`117` 字面 **0 次** → 偏移叙事系 `7503acb` 首次引入，`1e5ad85` 收紧为分段常数 | 未闭合（reviewer 主动认责） |
| 5 | **`step2-verification.md` §5 判据 `≥ +800s` 未写「test 相对」**，给 n=41，而字面按 `elapsed_s ≥ 800` 筛选得 **n=242 / spread 5,400 KB**，**差 270 倍** | **本提交已修**（`:139`/`:177` 补「test 相对」及反例） |
| — | §8.1 与 §三 曾对「`1e5ad85` 是否被 PASS 覆盖」持相反结论 | **已修** |
| ~~4'~~ | ~~evidence.append 可补记录~~ → **已撤**：该通道 P1–P5 五处缺陷（§8.5），不构成可行方案 | 撤销（方案否决，非缺口） |

**关于「3 处全局口吻」的最终定性（三版实测）**：

| 版本 | `117` 字面 | D3（`下移117` 无空格） | D3（`下移 ?117` 可选空格） |
|---|---|---|---|
| `82935bf`（`c3c5f9d9`，原始） | **0** | 0 | 0 |
| `7503acb`（`52ad456e`，整改） | 9 | **0** | **3** |
| `1e5ad85`（`41ead4aa`，修正） | 9 | 0 | 0 |

**结论**：reviewer 的「0→0→0」与主理人的「0→3→0」**不矛盾**，差在正则实现（有无可选空格）。二者都成立：按 D3 的全局口吻定义确实 0 次违规；而 `7503acb` 确实**首次引入**了 3 处**块级**偏移表述（`:199` `:394` `:438`，主语为「该区块/区块」），`1e5ad85` 将其收紧为显式分段常数。**「3 处」准确表述应为「块内指代精度不足」，不是「全局口吻」** —— 主理人此前用后者定性，属用词越界，已在 §8.7 撤销。

**第 1 项的实证价值**：`52ad456e` 的 `:212` 一行里同时出现 `2520（=ff7314a:2403，+117）` 与 `（ff7314a:2259 ≡ 82935bf:2371）`—— **前者标了 +117、后者没标 +112**。读者极易由此推出 `2371 − 117 = 2254`，而 `ff7314a:2254` 实测是文档注释 `/// - 阶段 0：扫描 + file_instances 全量预取…`，`2259` 才是 `fn run_build_graph(` —— **错 5 行**。`1e5ad85` 正是补了这个标注（`:220` 写成「定义 `82935bf:2371` = `ff7314a:2259`，+112」）。这条证明 `1e5ad85` 修的是**实质可误导点**，不只是措辞美化。

### 8.3 为什么不 reopen 补齐

1. **系统设计不支持「close 绑定证据」**：`handle_task_close` / `handle_task_apply` 均不读 `evidence_hash`；`cw task apply|close --help` **无 `--evidence-*` 参数**；全库 12 个已关闭任务的 close 事件**无一绑定 hash**（12/12）。即使 reopen 重走一轮，close 事件仍不会带 hash —— 这是 **gate 层缺陷**，不是本卡可修。
2. **两项未覆盖改动均为改进，不引入新错误**：`1e5ad85` 把「区块下移 117 行」这类近全局表述改为分段常数（修的是 `7503acb` 里潜在的表述不准）；`0212e97` 执行 reviewer 自己开出的 R1/R2，且变更方向**收紧**（「护栏未触发」→「未观测到越线」）。
3. **不触及 F1/F3 两个 blocker 的任何关闭依据**（§13 三条、`:197/:199/:215/:392/:435` 撤销、7 处双锚、数据文件字节）。
4. **`evidence_hash` 语义是「report 时刻的哈希」**，事后改写反而破坏留痕真实性；本文件是**持久裁决记账**，完整登记该缺口。
5. **同仓 precedent 一致**：`T-1795912295988-d2241a30` 同样以 `adjudication-evidence-*.md` 作持久记账，未为收尾提交补 report。

### 8.4 真正的根因（应单独立卡）

**三条链全断，且断在 gate 层而非操作层**（reviewer 与主理人各自独立验证）：

| 链 | 实测 | 后果 |
|---|---|---|
| verdict → 文件哈希 | **workflow 不落**。verdict 只存 `snapshot_id` + `view_manifest_hash`，不存任何 target_file 的 sha256 | 无法回答「关闭态是否 = 被审态」 |
| snapshot → 文件清单 | **断电**。`workspace_snapshot_map` **全表 0 行**（不限于本卡） | snapshot 只是代码图代数标记，**不携带任何文件内容**，不能充当哈希源 |
| report → 证据账本 | **双轨**。`task_evidence_events` 全库 241 行、**本卡 0 行**；`artifact_identities` 全库 2 行、**本卡 0 行**。step 级证据只存在于 `task_events.evidence_hash` 的单值字段 | 无逐文件 manifest，无收尾快照机制 |

**因此修正 reviewer 提出的修法**（它原建议「把关闭态各 target_file 的 sha256 与 **verdict 绑定值**比对」——但 verdict 没有绑定值可比）：

> PASS 之后、`close` 之前增加 **mutation_recheck**：由 `report` 阶段写入一份**逐文件 sha256 manifest**（落到 `task_evidence_events.file_hashes` 或等效位置），`close` 时重算并比对，不一致则 fail-closed 要求重新 report + 复评。

**另有一条独立缺陷**：本卡所有 step 的 `target_file` 都是**目录**（`docs/evidence/t6-02-card-fix/`），而 `task_collab_lifecycle.rs:285-316` 对 `changes[].file_path` 做的是**与 `target_file` 完全相等**校验 —— 目录型 target 因此**永远无法做逐文件 change 记账**（executor 实际只能提交一条目录粒度的 change，见其回执）。这条与上面的 manifest 缺口互为因果，应同卡修。

**优先级判断**：这三条比在本卡上补一次 report 有价值得多 —— 补 report 只修一个点，gate 修正修一类。

### 8.5 `evidence.append` 通道本身有缺陷（「补写证据账本」方案不可行）

收尾核查时曾考虑「用 `evidence.append` 补一条关闭态证据」，实测否掉了这个方案 —— **该通道当前无法产生可校验的 manifest**：

| 缺陷 | 证据 |
|---|---|
| **P1 · 幂等查询引用不存在的列** | `task_collab_evidence.rs:~113` 的 `SELECT evidence_id, payload_hash, step_id FROM task_evidence_events ...` 中 **`step_id` 列不存在**（该表 22 列，无 `step_id`）。主理人直接在只读连接复现：`OperationalError: no such column: step_id`。因外层是 `if let Ok(existing)`，**错误被静默吞掉**，结论永远是「无既有证据」→ 跨重启幂等已失效 |
| **P2 · `step_id` 收了不存** | `step_id` 是必填参数（缺则 `invalid_params`），但 `INSERT` 的列清单里**没有它**，`VALUES` 也对不上 —— 调用方填的 step 归属不落库 |
| **P3 · `manifest_path` 收了不读** | 该参数做了路径校验（必须 `docs/evidence/` 下），但全文件 **0 处 `fs::read` / `File::open` / `read_to_string`** —— manifest **从未被打开** |
| **P4 · `evidence_json` 读后即弃** | `let _evidence_json = ...`，下划线前缀标明有意丢弃 |
| **P5 · `file_hashes` 是调用方自报** | `params.get("file_hashes").map(Value::to_string)` —— 只把**调用方传的字符串**序列化存库，**不读文件、不计算**。即哈希是 `caller-asserted`，不是 `verified` |

**结论**：即使 `evidence.append` 能对 closed 任务写入（它确实不校验 lifecycle），写进去的也只是**调用方自报的哈希**，不构成「daemon 独立校验过的关闭态证据」。用它「补证据」只会制造**看起来完整、实际未校验**的假象 —— 比不补更糟。

**修法**：`evidence.append` 要么按 `manifest_path` 实读并计算哈希，要么在表里补 `step_id` 并把幂等查询改对；两者都不做，证据账本形同虚设。此条独立于本卡成立，应纳入 gate 卡一并修。

### 8.6 收尾态复验（补做，非 verdict）

因关闭态未被 verdict 覆盖，主理人对**最终盘面**补做了一次全量判据复验，值如下（任何人可复算）：

| 判据 | 收尾态实测 |
|---|---|
| F3 反向断言正则（六模式） | **0 命中**（A 类 5 处错误断言在 `1e5ad85` 后仍为撤销态，未被回退） |
| `1e5ad85` 改动性质 | `:199` 「区块下移 117 行」→「分段常数偏移」；新增 `:201-207` 分段依据（`@@ -43,6 +43,118 @@` 净增 112、`@@ -2382,10 +2494,15 @@` 净增 5）；`:220` 补 `+112` 双锚；`:229` 块头改 `ff7314a:2394-2425`（**由单锚增强为双锚**） |
| `1e5ad85` 是否削弱 F3 关闭依据 | **否，为增强**。仅改表述精度，未触碰任何「撤销」结论 |
| 设计工件三值 | `12977 B` / `937c40359cc1a4af…` / mtime `07:55:42` —— 零漂移 |
| 5 个数据文件哈希 | `57287e2f` / `d08ab810` / `b7e745dd` / `8057efc3` / `b301a1e6` —— 全 SAME |
| 判据 D（无全局 `+117` 表述） | 通过，`+117` 均贴 `2403/2520` 或 `≥2392` 区间 |

**独立性的补充说明（措辞已按 §8.7 更正）**：本卡 reviewer 在其第一轮 attestation 中已独立写出「行号偏移为分段常数（<2382 为 +112、≥2392 为 +117、2382–2391 为 hunk 逐行映射）」这一三段式结论 —— 与 `1e5ad85` 的 `:201-207` 语义一致。

**该结论的来源已核实（措辞按 reviewer 反驳再更正）**：`52ad456e` 全文 `112` 字面出现 **0 次**、`分段` **0 次**、`2382` **0 次**（`grep -c` 实测）—— 所以它不可能**抄自** `52ad456e` 的文本。

**但这不等于「无法从中推出」**：`52ad456e:212` 同时含 `ff7314a:2259 ≡ 82935bf:2371`，而 `2371 − 2259 = 112`，**+112 可由该行算术得出**。主理人此前据「112 字面 0 次」推出「物理不可能」属推理过头，已按 reviewer 反驳撤回该措辞。

**来源的最终认定**：reviewer 自述来自**自己的双基线相邻版本 diff**（`ff7314a` 向前 +1 版、`82935bf` 向后 −1 版各自 diff，独立得出 `+112` / `+117` / `2382` 边界）。无论它是纯 diff 推导还是借 `:212` 的 2259↔2371 对照，**「分段常数」这一实质判断由它独立得出**，非转述 `1e5ad85`。

但要注意它证明的是**结论**独立，不是**字节**被审：`1e5ad85` 本身的字节仍未被任何独立方审过（只有主理人自查，见上表）。两者不可混为一谈。

**仍未闭合的部分（如实）**：这不构成 verdict 覆盖。若未来要求「关闭态必须被 verdict 覆盖」，唯一正当路径是 `reopen → report → 复评 → close`；主理人未执行，理由见 8.3。

### 8.7 一处已被撤销的指控（主理人过宽判据造成的误判，含 reviewer 的假认错）

> **本节记录一次「三方各错一环」的争议，结论是我方指控不成立。保留全程，因为教训比结论重要。**

**起始指控**：attestation 原文写「……**全文未见全局 +117 表述**」。主理人据此认为该句在 `52ad456e` 上为假，理由是自己跑一条正则得到 3 处命中：

| 版本 | 主理人正则命中 | 位置 |
|---|---|---|
| `52ad456e`（`7503acb`） | 3 处 | `:199`「因该区块**下移 117 行**」/ `:394`「因**区块 +117 行**」/ `:438`「（**区块 +117**）」 |
| `41ead4aa`（`1e5ad85`，现盘） | 0 处 | — |

**撤销理由（裁决者反驳 + 主理人复验）**：

判据 D 的本名是 **D3「全局口吻」**，但主理人把它实现成了 `下移 ?117|区块 ?\+?117|全文 ?\+?117|整体平移|整段下移|整体下移` —— **把「区块 +117」这类合法陈述也纳入了违规集合**。逐行核对 `52ad456e` 全部 9 处 `117`：

| 位置 | 原表述 | 主语 | 是否全局口吻 |
|---|---|---|---|
| `:29` `:212` `:413` `:466` | `2520（=ff7314a:2403，+117）` | 2403↔2520 行对 | 否 |
| `:217` | `ff7314a:2403 ≡ 82935bf:2520（偏移 +117）` | 2403↔2520 行对 | 否 |
| `:221` | `2511-2542（对应 ff7314a 减 117）` | 2511–2542 块（均 ≥2392） | 否 |
| `:199` | `因该区块下移 117 行` | **该区块**（2392–2416） | 否 |
| `:394` | `因区块 +117 行` | **区块** | 否 |
| `:438` | `（区块 +117）` | **区块** | 否 |

**「整体 / 全文 / 所有 / 一律 / 全部 / 全局」与 `117` 同现：在 `52ad456e` 上 0 命中**（`grep -E "整体|全文|所有|一律|全部|全局|整个文件|通篇" | grep 117` → 空）。

> ⚠️ **这条检查立即被弃用，不可作为永久判据**。三版实测同一条检查：`82935bf`=0、`7503acb`=0、**`1e5ad85`=1**。现盘 `:207` 会被命中 —— 该行原文是「对 `2382` 之前的行号**一律**用 `+112`（反例：拿 `+117` 去反推 `2259` 会得到 `2254`，错 5 行）」，其中「**一律**」修饰的是 **`+112`**，句内同时出现 `+117` 只是举反例。**行级 grep 无法区分修饰对象**，因此它会把一条**说 +117 有边界的正确句子**判成全局口吻。
>
> 这已是本记录第 **3** 次同型事故（判据不能区分对错）：① 命中数须=11 误杀拆行；② D3 正则把区块级当全局级；③ 本条行级共现误伤现盘。**结论：任何靠行级正则判「全局 vs 区块」的尝试都不可靠，此类判断只能人工读句。**

**因此**：reviewer 那句「全文未见**全局** +117 表述」在 `52ad456e` 上**是真的**。主理人把「区块级」误当「全局级」，指控不成立。

**三方各错在哪**：

| 方 | 错 |
|---|---|
| 主理人 | 扩展判据时**越过了原判据的语义边界**（D3=全局口吻 → 实际把区块级也算进去），并据此判定他人陈述为假 |
| reviewer | 面对该正则的 3 处命中**直接认错**，未回去核判据本名 —— 属**假认错**（把「对方判据说我错」当成「我真错了」），一度把不存在的缺陷写进记录 |
| 裁决者 | 顶住压力指出「这 3 处主语都是区块、算数全对」，拦下了一次错误定性 —— **这是本轮最有价值的一次反驳** |

**真正的教训**：本项目铁律「**判据不能区分对错，就是坏判据**」这次打在主理人身上。扩展判据时必须守住原判据的语义边界；否则越过边界的判据会把**合法陈述**判成缺陷，而且因为看起来「更严格」，反而更难被质疑。

**向前看（流程项）**：PASS 之后的任何提交也应走一次 report（哪怕 2 行）；收尾时 executor 应显式 `lease.release`，避免堆积「`active` 但已过期」的行。

**另一处历史措辞**：step#3 的 daemon `result` 文本仍保留旧表述（「2GB 护栏未触发」等），属已落库的历史记录，**不改写**；正确口径以本卡 `step2-verification.md` 的 §5 / §11 为准。

## 九、本文件的位置说明

本文件放在 `docs/evidence/t6-02-card-fix/`（本卡 7 份证据文件同目录），而非 `evidence/<task_id>/`。理由是裁决记账需与被裁决的证据同目录才能就近追溯；不另建副本，避免双源。

本文件的五、六节为裁决回执正文的落档，其余内容为治理事实记录。
