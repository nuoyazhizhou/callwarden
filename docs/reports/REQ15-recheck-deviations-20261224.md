# REQ-15 复核卡偏差登记与本地集成回执（2026-12-24）

本文件登记两张整改复核卡（BLOBSTORE-RECHECK / GATE-B-RECHECK）在关单时披露、经原主理人裁决「登记偏差后本地集成和回收」的历史偏差，以及本次本地集成的回执。仅本地集成，未推送、未部署。

## 1. BLOBSTORE-RECHECK（T-1798008671569-e4df9a78，源卡 T-1797982714322-159889d8）

| # | 偏差 | 处置 |
|---|---|---|
| D-B1 | task.events 缺 executor_ready_for_review 与 reviewer_pass 两次正式交接（历史事件无法事后补签） | 登记偏差；以 verdict V-9751774f（blind_first_pass, PASS）+ adjudicator_accepted（event 25248）+ closed/completed 终态为权威依据 |
| D-B2 | Tester 首次编译 0xc0000005 崩溃日志被覆盖（同命令重试 RC=0；Reviewer/Adjudicator 评估非 MASKING：零断言改动、B1 正对照仍可红） | 登记偏差；以重试成功轮证据为准 |
| D-B3 | 收尾 reviewer 作用域租约未显式 release（复读脚本缺 workspace_instance_id 崩溃丢 token），经 daemon 路径 lease.recover（本人 adjudicator 身份）回收为 expired，released_at 已记录 | 登记偏差；daemon 已记 expired，无派工/claim 副作用 |
| D-B4 | snapshot 指定值 64e25edc 与 daemon 权威值 93775442 不一致（daemon 维护切换后 registry 变更），Executor 改用权威值并披露 | 登记偏差；同版保证由 verdict 与全部交接绑定同一 snapshot 成立 |

## 2. GATE-B-RECHECK（T-1798008671581-2dca6684，源卡 T-1797982714327-01e1e257）

| # | 偏差 | 处置 |
|---|---|---|
| D-G1 | 已释放租约的明文 token 文件（Temp/gateb-recheck-r1/adj-phase2-token.txt） | 原主理人授权仅删除该文件；2026-12-24 实核该文件已不存在（复核 agent 已清理或路径误报），无残留。现存 *_lease_token*.txt 均为 git 追踪的历史冻结证据（worktree-cleanup-20261214/A-7），不在授权范围，未触碰 |
| D-G2 | Tester 25/55/包检查缺独立 JUnit 原件（关单时包检查跳过） | 登记偏差；复核轮已补：P4/P5 差集 added=25/removed=0、全库 217/217、0 skip |
| D-G3 | Adjudicator phase2 首派回报 completed 但账本无 apply/close（agent 自报 ≠ 账本入账） | 以账本为准重派 r2 入账并双读通过；教训已记入工作日志 |

## 3. 本地集成回执（2026-12-24）

| 卡 | 候选 | 集成提交 | blob 核验 | 边界 |
|---|---|---|---|---|
| BLOBSTORE-CONCURRENCY | 073f888f（基线 e0e3d9f8） | callwarden master **57e9d464**（merge --no-ff） | blob_store.rs = 946bd92a… 与候选逐字节一致 | 仅 blob_store.rs +159；master 后续提交零重叠；**生产代码变更，共享 daemon 未刷新，部署须另行授权** |
| GATE-B-COMPAT | d0f3584（基线 e74e4e8 = 当时 main HEAD） | cw-alm main **0cc22ec**（merge --no-ff） | gate_observer_checks.py = 1bac341d… 与候选逐字节一致 | 仅 gate_observer 两文件 +686/−15；基线即主线，零漂移 |

两卡候选树在集成后回收（树干净、已全部合入）。本登记与集成不构成发布授权。
