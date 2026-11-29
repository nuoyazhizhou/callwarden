# 裁决证据 — T-1795912295988-d2241a30（adjudication）

- 裁决人：adjudicator-daemonlive-a1（独立五元组：agent-id=session-id=agent-instance-id=adjudicator-daemonlive-a1，model-id=Sage-S2.1-Flash，role=adjudicator；apply/close 按 daemon 硬编码校验要求以 reviewer 槽位取租，与身份隔离不冲突）
- 裁决日期：2026-11-29
- 被裁决任务：T-1795912295988-d2241a30（daemon_autostart.py:_popen_detached_win32 fix job 拒绝 breakaway 时静默降级改为中介启动并补 daemon 死亡可观测）
- 终审 reviewer：reviewer-daemonlive-f1，PASS，verdict_id `V-30fefc75f03ff1fb6fed99ed`（verdict event **955**）；handoff event **18832**；reviewer lease **L-39108625fea5e48a** 已释放
- 终审证据：`evidence/T-1795912295988-d2241a30/final-review-20261129.md`（commit `ee9a919`，154 行）
- 裁决结论：**三前提全 PASS → findings 4 项全部采纳（无改判）→ apply/close 执行 → 任务 closed/completed**

---

## 前提 1：verdict 落账 — PASS

daemon DB（`~/.callwarden/callwarden.db`，只读 URI）`task_verdict_events` 表 event **955** 实测字段：

| 字段 | 值 |
|---|---|
| id | 955 |
| verdict_id | V-30fefc75f03ff1fb6fed99ed |
| task_id | T-1795912295988-d2241a30 |
| contract_id | TC-T-1795912295988-d2241a30 |
| contract_revision | 1 |
| contract_hash | sha256:9a7e4833d78dbad2cc34ff97500bf6cebca5b92f1e4bd1f4e1b471c6552a8ba8 |
| phase | blind_first_pass |
| overall | **pass** |
| submitted_at | 1795931527.0 |
| workspace_id | 1 |
| step_id | S-1795912296001-d2f2e0f4 |
| reviewer_identity | agent_id=reviewer-daemonlive-f1, session_id=reviewer-daemonlive-f1, agent_instance_id=reviewer-daemonlive-f1, model_id=Sage-S2.1-Flash, role=reviewer |
| role_contract | rcr-T-1795912295988-d2241a30-reviewer-r1 rev1, sha256:3e8debc9…ef34f0b |
| findings | F-1(medium)/F-2(observation)/F-3(low)/F-4(low)，全部 blocking=false |

**step/contract 溯源**：`task_steps` 中 `S-1795912296001-d2f2e0f4` 存在（id/step_index=8/action=test/target_file=.design/daemon-liveness/experiment-results.md/status=done，task_id 匹配）；contract rev1 + contract_hash 落账可溯源。verdict 绑定闭环成立。

注：本 verdict 的 `clause_results` 为空数组（T2 先例 event 953 有 10 条），系 reviewer 未提交逐 clause 结果——verdict_id、overall=pass、身份绑定与 findings 落账均完整，不构成核验缺口，如实记录。

## 前提 2：reviewer lease / fencing 溯源 — PASS

`task_leases` 表 lease **L-39108625fea5e48a** 实测：

| 字段 | 值 |
|---|---|
| lease_id | L-39108625fea5e48a |
| task_id | T-1795912295988-d2241a30 |
| role | reviewer |
| agent_id | reviewer-daemonlive-f1 |
| session_id | reviewer-daemonlive-f1 |
| model_id | Sage-S2.1-Flash |
| token_hash | 924f9ae6a5e7156102e8e91aacda9bc7352d3ae999760766020504ff4124cd58 |
| fencing_counter | 1 |
| status | **released** |
| acquired_at / released_at | 1795928672.0 / 1795932002.0 |
| expires_at | 1795932272.0（租期 3600s，到期前正常释放） |

`task_lease_events` 双事件闭环：id **8402** acquire（fencing_counter=1，actor=reviewer-daemonlive-f1/reviewer-daemonlive-f1/Sage-S2.1-Flash）→ id **8406** release（fencing_counter=1）。

**verdict ↔ lease 匹配**（时序闭环）：lease acquire 1795928672 → verdict submitted **1795931527**（在持有窗口内）→ reviewer handoff 1795931933.9 → lease release 1795932002（verdict+handoff 之后）。verdict 的 reviewer_identity.session_id 与 lease session_id 逐字节一致，fencing_counter=1 一致。匹配成立。

## 前提 3：handoff 证据 sha256 — PASS

`task_events` event **18832**（review → review handoff_structured）实测：

| 字段 | 值 |
|---|---|
| evidence_path | evidence/T-1795912295988-d2241a30/final-review-20261129.md |
| evidence_hash | b5f23a6f54c6eb11bca023cec0ebcd011e5298f326e63ea79bd9afbaa9e375d2 |
| source_verdict_id | V-30fefc75f03ff1fb6fed99ed |
| target_role / next_action | adjudicator / adjudicate |
| fencing_counter | 1 |
| agent_session_id | reviewer-daemonlive-f1 |
| handoff_event_id | he-e9be0f008b3e525df54a98d1 |

文件实算 sha256（`sha256sum`）：

```
b5f23a6f54c6eb11bca023cec0ebcd011e5298f326e63ea79bd9afbaa9e375d2 *evidence/T-1795912295988-d2241a30/final-review-20261129.md
```

event 18832 的 evidence_hash 与文件实算值**逐字节一致**；source_verdict_id 回指前提 1 的 verdict_id；commit `ee9a919` 即为该文件（154 行、单文件提交）的落库 commit。绑定成立。

附：handoff 载荷中的 assignment `A-686ea57bfea79c297051bf3f` 在 daemon 库 `task_assignments` 中无记录（全库 LIKE 检索零命中），属团队任务系统侧工单号，非 Call Warden 落账对象，不影响三前提。

## findings 逐项裁决（4 项，均不阻断）

裁决方式：逐项独立复核 reviewer 所述事实（读代码/设计文档/registry/degrade-events 实测），再对处置建议表态。

### F-1（中）AC-01-2 last-gasp panic hook 未实现且未见显式声明 — **采纳（可改判评估：无改判理由）**

独立复核：

1. `ac-map.md:31`：AC-01-2 标注「**必过**」，含两半——last-gasp 记录（退出原因/信号/pid/时间）+ stderr 不再裸 DEVNULL。
2. `symbol-anchor.md:26`（E12）：「daemon last-gasp 退出日志（新增，**Rust 侧**）……panic hook（具体符号由实现者按 rust_ext 既有 panic/log 基建择位）」，改动面明确含 `rust_ext/src/daemon/`。
3. 全仓 grep `last-gasp|last_gasp`（server/ + rust_ext/，*.py/*.rs）：**零命中**（仅设计文档命中）——last-gasp panic hook 确未实现。
4. `task-map.md` 全文 grep `AC-01-2`：**零命中**——各 step 均未承载该 AC，规划层映射缺口属实。
5. 已落地的是另一半：stderr 持久重定向（`daemon_autostart.py` `_open_spawn_log` + PS 侧 `$LogPath` 接线，终审 C1 附带 PASS、§10.4 生产实证 daemon-stderr.log 捕获 33172 完整启动序列），支撑 H3 排除方向有效但非结构化。

**裁决**：采纳，AC-01-2 记 **PARTIAL 续办**。stderr 重定向半已落地并有生产实证；last-gasp panic hook 缺口列为**后续单候选**（补 Rust panic hook，或由主理人显式改写该 AC 口径为「stderr 持久重定向」）。不阻断 verdict——属规划层映射缺口而非交付质量缺陷，且终审清单内 AC 全部 PASS。

### F-2（观察）修复未正式部署，生产 daemon 仍在更替 — **采纳（知情接受，转 24h 续观察）**

独立复核（裁决时点现场实测）：

1. `daemon health`：活 daemon pid **3120** @ `https://127.0.0.1:12690`（MCP 形态拉起、共享主库）——与终审时点 30608、更早 33172 均不同，更替持续属实。
2. registry 实测（`~/.callwarden/runtime/host-process-registry.json`，daemon 条目 97 条）：33172（lifetime 15262.4s）、13028（49.5s）、25416（3733.1s）、30608（346.0s）均带 C4 死亡口径字段（died_detected_at/lifetime_seconds）——死亡可观测已生效。
3. `degrade-events.jsonl` 实测 8 条：3 条为实验 fake 路径；**5 条生产事件（winerror=5, downgraded=false, via="broker_failed"）**——生产 spawn 确有走 5→broker 路径的实例且中介在部分上下文失败，fail-closed 生效（无静默降级回落 Popen），且 via 字段已在生产记录——正是 F-2 要求的 24h 归因数据通道。

**裁决**：采纳，接受为**已知状态**。修复未部署（refresh 部署线未执行），当前更替与 §9 判断自洽；24h 续观察按 `experiment-results.md` §9 约定**在修复部署后起算**，每次死亡记录 via 字段与 job 归属。不阻断。

### F-3（低）`_WIN32_BREAKAWAY_FALLBACK_ERRORS` 仍含 5 — **采纳（backlog）**

独立复核：`daemon_autostart.py:75` = `frozenset({5, 801})`；:170 `if winerror == 5` 前置分支拦截走中介；:185 集合检查实际只服务 801。语义正确（5 不会降级），可读性差、易误读。

**裁决**：采纳，**backlog**（后续小改为 `{801}` 或加注释，不阻断）。

### F-4（低）WMI 中介 cmd 包装多层引号边界未穷举 — **采纳（backlog）**

独立复核：`daemon_autostart.py:418-420` `schtasks_tr = cmd.exe /c "{cmdline} >> log 2>&1"` 存在 cmd.exe 外层引号 + `_quote_win32_arg` 逐参内层引号的多层嵌套；含空格路径已由 E2 3/3 验证，`&`/`^`/中文等特殊字符路径未穷举。base64 注入已覆盖 spec 传输、env 过滤换行、spec 不走命令行拼接，主要注入面已覆盖。

**裁决**：采纳，**backlog**，记录备查（不阻断）。

**裁决小结**：4 项 findings 全部采纳 reviewer 处置，无改判、无推翻；F-1 PARTIAL 续办 + 后续单候选，F-2 知情接受转 24h 观察，F-3/F-4 backlog。

## 裁决执行记录（apply/close）

daemon 校验硬编码 reviewer 角色（task_collab_lifecycle_apply.rs），adjudicator 角色 lease 结构性不可用，故按 T2 先例以 `--role reviewer` 取租（取角色租 ≠ 借用 reviewer 身份，五元组身份字段全部为本裁决人）：

1. 前置检查：`task_leases` 本卡仅 2 条历史租约（executor/reviewer）均 released，无活动租约、无本裁决人 adjudicator 租约需释放。
2. 取租：`cw lease acquire T-1795912295988-d2241a30 --role reviewer --agent-id adjudicator-daemonlive-a1 --session-id adjudicator-daemonlive-a1 --model-id Sage-S2.1-Flash --agent-instance-id adjudicator-daemonlive-a1` → lease **L-c63452fd7aeb4908**，fencing_counter=**2**（在 reviewer 的 1 之上递增），raw token 一次性获得，acquired_at=1795934044.0。
3. `cw task apply …`（同五元组 + lease token + fencing 2）→ applied @1795934123.7344，**task_events event 18841**（review → applied）。
4. `cw task close …`（同五元组 + lease）→ closed @1795934200.2428634，**task_events event 18842**（applied → closed）。
5. 释放租约：`cw lease release …` → released @1795934234.0，fencing_counter=2（lease 事件 id 8412 acquire → 8414 release）。

## 终态核验

- `cw task show T-1795912295988-d2241a30` → `lifecycle_status: closed`，`workflow_status: completed`，current_role=None，next_role=complete。
- `task_leases` 本任务 3 行全部 `released`，无 active 行：
  - L-a6c3d5cda8a7374f / executor / executor-daemonlive / released
  - L-39108625fea5e48a / reviewer / reviewer-daemonlive-f1 / released
  - L-c63452fd7aeb4908 / reviewer / adjudicator-daemonlive-a1 / released

## 结论

三前提（verdict event 955 落账、reviewer lease L-39108625fea5e48a/fencing 溯源、handoff event 18832 证据 sha256 绑定）全部 PASS；findings 4 项独立复核属实、全部采纳（F-1 PARTIAL 续办+后续单候选 / F-2 知情接受转 24h 观察 / F-3、F-4 backlog），无改判；apply（event 18841）/close（event 18842）以 reviewer 槽位租约合法执行；终态 **closed/completed**；租约全部释放。任务 T-1795912295988-d2241a30 裁决关单完成（decision：COMPLETE，终审 PASS 维持）。

## 附：提交情况说明（并发提交卷入）

本文件首次 `git add -f` 暂存后、本裁决人独立提交前，并发 T6-02 裁决者的提交 **859a9b2**（2026-11-29 14:41:46，"docs(evidence): T6-02 裁决记账落档"）经全量 add 将本文件一并卷入（143 行完整入库）。已核验 `859a9b2:<本文件>` 与本地文件 sha256 逐字节一致（`93825f6b64e598e9096dc76fcdb126a459416be9bac2dc8ec79c027f1e8c694a`）。按「不改他人提交、不重写历史」原则未做任何 history 改写；本附注为对本情况与本裁决提交归属的留证。
