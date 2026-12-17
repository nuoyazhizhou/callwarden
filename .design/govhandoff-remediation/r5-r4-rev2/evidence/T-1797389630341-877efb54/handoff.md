# REQ-15 · R5 主理人集成与共享文件交还记录

Role=原主理人 / RuntimeRole=Team Lead / Task=T-1797389630341-877efb54 / Skill=callwarden-alm、cw-task-loop、test-cw

Allowed=核验、合入本地 master、证据归档和本卡工作树回收 / Forbidden=代行裁决、改原件或其他卡、推送及生产变更 / Handoff=原主理人保管，待 R2 放行。

## 版本与交接

2026-12-17T04:21:04-08:00 核对候选 4ccf2aec4877bb2207e51b22c5a6a16b2a97c137，基线 9a486196f1122b9bb09e8729e877f4d02d0e3a79，合入本地 master 6cf539d1b40a9dc002bd6326b3292bd755da8afe。全部 Rust 文件与已审候选无差异。三提交、步骤和文件如下。

| 步骤 | 提交 | 文件 | 合入行数 |
|---|---|---|---:|
| S-1797389630354-884477f8 | 7b62a2d1 | task_collab_verdict.rs | 977 |
| S-1797389630354-8845cf54 | 0cea255e | task_collab_query.rs | 1473 |
| S-1797389630354-88464b28 | 4ccf2aec | task_collab_tests_core.rs | 4414 |

共享文件 rust_ext/src/daemon/task_collab_tests_core.rs 由 R5 交还原主理人。Git blob 为 46c58cb76842c4229b11cf4174f41f01ef35ecab，SHA256 为 e0e1a52a2f7a986aea492fb756387cdbe8d219811905f0ffd2d925488c2f29a7。R2 为下一预定使用者，须待 R1-A 和 R1-B 组合版本通过、主线可达、接口及范围重新核准再另行放行。R4 暂限只读。各卡要保留前序测试断言。

## 回执和复核

- daemon 原卡 rev2，closed / completed / COMPLETE / NONE，finalize，无阻塞。3 个步骤 done，8 个 assignment 全 completed，其中关单后 5 条尾部收敛。Executor、Reviewer 和 Adjudicator 最近租约均已释放。
- PASS V-9c9f15487e12bf21d2926fd8。交接链 24648 → 24649 → 24658，apply 24662，close 24663。核对三个交接会话彼此独立，verdict 与交接的 step、snapshot、view manifest hash 相同。
- 125 份文件原件已逐项校验归档。Reviewer、Tester、Adjudicator 清单分别 15、24、21 项吻合。事件 24649 指向目录，交接时评审笔记的 9791 字节前缀匹配原始 SHA256。当前原件追加了第 9 节，已另存前缀快照，不能用最新全文或最终清单替代交接版本。24658 哈希匹配裁决核验报告。原件和治理事件均未改写。
- 树外证据位于 r5-r4-revise-20261216/integration/T-1797389630341-877efb54/。originals.zip SHA256 为 f63a371b44895ddbbf4f0e756a02b26d3ce51bddcc7b09fb5f25f058c39a6fa4。本目录 integration.json 保存候选与主线映射、事件、哈希及进程对照，inventory.json 为原始文件清单，master-tests.json 为实跑结果。
- 独立隔离 RPC 复验沿用 Tester 的数据夹具和断言，用新的临时根、独立凭据、端口和本机子进程。基线为合入前同版 Rust 代码，7 项基线对照通过。候选使用原 Tester 已核二进制，45/45 通过。相同提交从原有两条事件、无摘要变为新增一条 verdict_submitted 和一条真实摘要，业务幂等重放成立，两进程已退出。两份测试进程 manifest 的 git_commit 都为 unknown，版本依据为隔离构建记录、进程路径、PID、二进制哈希和源码核对。结果仅针对隔离验收。
- 5 项指定测试先用原 Tester 测试二进制验证，再用合入主线后新编译的测试二进制逐名 --exact 核验，均 5/5。原 Tester 扩展回归 verdict 54/54，task_collab 259/260，既有失败 test_task_handoff_stepless_adjudicator_arms_and_step_guard 仍需单独处理。本次未重跑全库。

- daemon::task_collab::tests::core::test_r5_verdict_replay_and_id_conflicts_never_double_write
- daemon::task_collab::tests::core::test_r5_verdict_submitted_event_rolls_back_on_failure
- daemon::task_collab::tests::core::test_r5_multiple_verdicts_distinct_linkage_and_sensitive_fields
- daemon::task_collab::tests::core::test_r5_legacy_verdict_ledger_only_and_handoff_linkage
- daemon::task_collab::tests::core::test_verdict_submission_visible_in_task_events

## 规则 47 拆分计划与遗留

原报告将 4414 行写为软线，按规则 47 此处更正为既有超过 3000 行。冻结 ownership 规定本轮原位变更，现补记拆分安排，不篡改原报告。待 R2、R4 交还共享文件后，由 Planner 单独冻结技术债卡。先将 R5VerdictFixture 与上列 5 项按裁决时间线职责迁至独立测试模块，再按 report / handoff、assignment 与 lease 域拆出独立模块，在原测试聚合处接线。保留共用夹具的最小可见性，建立原名与新 nodeid 一一映射，逐组对照回归并限制每个模块不超过 1500 行。生产 verdict 文件已从 721 增至 977 行，下一步可分离摘要查询与关联，保留提交事务。query 文件余 27 行空间，不在其内追加大段逻辑。

assignment 心跳归属、既有失败、原始 query 行读取的 flatten 以及 workspace_id 兼容回退仍为相邻观察，未在 R5 修改。未刷新共享 runtime，不授权其他卡提前实施。

## 工作树回收

2026-12-17T04:22:20-08:00 核验 R5 候选树已从 git worktree list 和磁盘移除。保留候选分支和共享 stash。仅有的忽略项为 TokenSlim 审计日志，已另存树外。master-tests.json 为按 LF 归档的测试回执，原始字节及两种哈希分别保存在树外和 integration.json。
