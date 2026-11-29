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
| 13:57:51 | `1e5ad85` step1 偏移改分段常数（`≤2381→+112`、`≥2392→+117`） | 未单独 report，但 **14:02:43 的 PASS 裁决审的正是它**（clause S2 + attestation 明文核过分段常数、未见全局 +117） |
| 14:12:01 | `0212e97` 修 R1/R2（`step2-verification.md` 2 行） | 未走 report，主理人代执行 → **裁定追认** |

**追认理由（裁决者逐数字独立复算）**：

1. `git show 0212e97 --stat` = 1 file changed, 2 insertions(+), 2 deletions(-)，两个 hunk 分别落在 §11（:302-305）与 §13.1（:382-385），无第三处、无空白级夹带。
2. R1 的四个数字全部为真：`git rev-list --count ff7314a..82935bf` = 20、`--no-merges` = 20、按文件 `fs_handlers.rs` = 2、`rust_ext/src` = 6。
3. R2 三项全落：标注 tree/testbin 对象、改「未观测到越线」、标采样分辨率约 2.5s。`1,868,984` / `1,921,880` 与 `step2-summary.json` 的 `test_peak_testbin_kb` / `test_peak_tree_kb` 完全一致；「同刻」经 CSV 核验为 `elapsed=537.462s` 单 tick 同时取到两值；「护栏判据为 `tree_total`」经 `step2-sampler.py.txt:235` 源码核实。
4. **变更方向是收紧不是放宽**：结论强度只降不升，不可能把本该 BLOCKED 的评审抬成 PASS。
5. **零扩容**：5 个数据文件哈希未动、`.design` 工件三值未动、`step1-candidate-ranking.md` 未动（`41ead4aa`）。
6. R3 未改**合规**：其 fix_condition 原文为「可选…不修不影响验收」，且 `:197` 紧邻的 `:199` 与 `:202-205` 已给全双锚与两行实读。

## 四、不变量复核值（裁决者自取）

| 项 | 值 |
|---|---|
| `.design/t6-02-card-fix/requirements-brief.md` | `12977 B` / `sha256=937c40359cc1a4afabdcf50162df8ccb599ff7190ddd5342b03b9d44c2ce0627` / mtime `2026-11-29 07:55:42` |
| `step0-misanchor-verification.md` | `57287e2f` |
| `step1-candidate-ranking.md` | `41ead4aa` |
| `step2-verification.md` | `311c8dd7`（step#4 report 时）→ `312d11cd`（`0212e97` 后），**哈希漂移见 §八** |
| `step2-cargo-output.log.txt` | `d08ab810` |
| `step2-rss-curve.csv` | `b7e745dd` |
| `step2-sampler.py.txt` | `8057efc3` |
| `step2-summary.json` | `b301a1e6` |
| 判据 A 反向断言正则 | **0 命中**（rc=1） |

## 五、实测主结论（本卡产出）

在 `82935bf` + 独立 worktree + `--skip snapshot_state` + `CARGO_BUILD_JOBS=2` 下，`cargo test --lib`（2188 tests）运行 23m44s：

- **900s 窗口内未复现单进程单调递增型泄漏**；测试期峰值 tree `1,921,880 KB`（=1.83 GB，2GB 阈值 **91.64%**）、testbin `1,868,984 KB`（=1.78 GB）
- 531–545s 出现 1.78 GB 瞬态尖峰（test+18.9s，20 秒内自释放），随后 870 秒恒定在 92–95 MB
- 主证据为末段平台：`elapsed ≥ +800s`，n=**41**，tree `147,244–147,264 KB`，spread **20 KB**（相对基线约 0.014%）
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

## 八、daemon 留痕缺口（如实登记）

本卡存在一处**结构性缺口**，由 executor 在收尾时主动上报，主理人裁定「维持现状 + 记账」，不通过 `reopen` 补齐：

| 提交 | git 留痕 | daemon report 留痕 |
|---|---|---|
| `7503acb` | ✅ | ✅ `req-t6-02-revise-03`（step#4，`S-eae6b2e80efd38ce09f34edd`） |
| `1e5ad85` | ✅ | ❌ 未单独 report；但 **14:02:43 的 PASS 裁决 `V-7347b28a…` 审的正是它**（clause S2 + attestation 明文核过分段常数 `+112/+117`、未见全局 `+117` 表述） |
| `0212e97` | ✅ | ❌ 未 report（见第七节，主理人代执行） |

**证据哈希漂移**：step#4 的 report 绑定 `evidence_hash` 为 `step2-verification.md` 的 `311c8dd7…`（report 时刻真值，不改写）；现盘为 `312d11cd…`。

**为什么不用 `reopen` 补齐**：
1. 任务已 `closed/completed`（apply event 18853、close event 18854），`reopen` 会把 lifecycle 拉回 `in_progress`，需重走一整轮 review + 新 verdict，代价是为一处 **reviewer 自己开出、裁决者已逐数字复算为真、变更方向收紧**的 2 行文字再跑一次 blind review。
2. 该缺口不触及 F1/F3 两个 blocker 的任何关闭依据（§13 三条、`:197/:199/:215/:392/:435` 撤销、7 处双锚、数据文件字节）。
3. `evidence_hash` 的语义是「report 时刻的哈希」，事后改写反而破坏留痕真实性；本文件是本卡**持久裁决记账**，已完整覆盖该缺口。
4. 与同仓 precedent 一致：`T-1795912295988-d2241a30` 也是以 `adjudication-evidence-*.md` 作持久记账，未为收尾提交补 report。

**向前看（流程项，非本卡缺陷）**：PASS 之后的任何提交也应走一次 report（哪怕 2 行），收尾时 executor 应显式 `lease.release`，避免堆积「`active` 但已过期」的行。此条建议后续入规。

**另一处历史措辞**：step#3 的 daemon `result` 文本仍保留旧表述（「2GB 护栏未触发」等），属已落库的历史记录，**不改写**；正确口径以本卡 `step2-verification.md` 的 §5 / §11 为准。

## 九、本文件的位置说明

本文件放在 `docs/evidence/t6-02-card-fix/`（本卡 7 份证据文件同目录），而非 `evidence/<task_id>/`。理由是裁决记账需与被裁决的证据同目录才能就近追溯；不另建副本，避免双源。

本文件的五、六节为裁决回执正文的落档，其余内容为治理事实记录。
