# Reviewer Review — REQ15-BLOBSTORE-RECHECK T-1798008671569-e4df9a78（round1）

- Role: reviewer（RuntimeRole: reviewer，独立会话，blind_first_pass 只读审查）
- task_id=T-1798008671569-e4df9a78 | step_id=S-1798008722994-45203c60
- 审查身份：agent_id=wb-review-blobstore-e4df9a78-r1 / agent_instance_id=inst-wb-review-blobstore-e4df9a78-r1 / session_id=sess-wb-review-blobstore-e4df9a78-r1 / model_id=sage-2.1-flash / role=reviewer
- Task Contract rev1 sha256:d66ef0aedf626a42202df3baa44d04254e33544037c7157db98b26f17f2d7ab7
- Reviewer Role Contract rcl-T-1798008671569-e4df9a78-reviewer rev1 sha256:5eca93a49e2883a14dc5b76eb2a537c4d9275b15c68e3fe1c12ae05881e00805
- 审查 snapshot：93775442e6c45632（与 executor report 事件 25238 绑定的 daemon 权威值同版）
- 前棒引用：executor report request_id=req-fbb5767e5ea1（event 25238）→ handoff executor_ready_for_review（event 25239，request_id=req-hdoff-e4df9a78-r1-68081f9b）

## 1. 审查范围与版本声明

- 候选树：`C:/Users/wanpi/.codex/worktrees/blobstore-concurrency-159889d8/callwarden` @ HEAD `073f888f546c8b6ce83d6a1c266556de18839dea`（只读复用，未切分支/未清理/未安装/未改动）
- 基线：`e0e3d9f834d773bec296520f28530a54acc4f642`；候选 diff=单文件 `rust_ext/src/daemon/graph_store/blob_store.rs`，159 insertions，0 deletions
- 受验文件 sha256：`532a06b48897de216270f01858157cbdd3e9b9f8556ccbc6a0830d4173bafb77`（本会话自行重算，与 B2.md 声明一致）
- 候选树完整性：`git rev-parse HEAD`=073f888f546c8b6ce83d6a1c266556de18839dea ✔；`git status --porcelain` 为空 ✔（审查前后各查一次）
- Executor 证据：`evidence/T-1798008671569-e4df9a78/executor/round1/`（18 文件）与树外原件根 `C:/Users/wanpi/.codex/visualizations/2026/12/09/01a25a3e-2bb8-7f72-8c0d-c1d197dc56c8/req15-recheck-20261222/evidence/T-1798008671569-e4df9a78/executor/round1/` 逐文件 SHA256 全量比对，**逐字节一致**；manifest sha256:ed26c2600141a12ba1c88f6646c19c04e6b587ff3087508e9617757ae9b72a38 与事件 25238/25239 evidence_hash 一致
- 本审查为独立会话只读盲审：未改候选树、未改代码/测试、未改 Executor 证据原件、未 apply/close/supersede、未触碰旧卡 T-1797982714322-159889d8（仅只读查询复核 B4 披露）

## 2. 代码审查（ensure_parsed 并发修复）

逐项结论（对照基线→候选 diff 与候选全文实读）：

1. **冲突分支先 drop(tx) 再 drop(conn) 后回读**：✔ 候选 :357-377，`drop(tx)`（:362）→ `drop(conn)`（:366）→ `self.find_parse(...)`（:367）。顺序正确且由借用检查强制（`tx` 借用 `conn`，必须先释放事务再移动锁守卫）。落败方事务经 drop 回滚，无残留。
2. **std Mutex 同线程重锁死锁消除**：✔ `find_parse`（:443-461）内部 `self.conn.lock()`（:449）；基线在持锁状态调用它导致同线程死锁（B1 实证）；候选在回读前释放守卫，回读时重新加锁，死锁路径消除。
3. **等待有界**：✔ 十轮回归每方 `recv_timeout(30s)` 有界等待（:941-951 附近）；生产回读为单次「锁+查询」，修复未引入新的无界等待；全局锁策略（单连接 Mutex）未变。
4. **Existing/Err 双语义保留**：✔ 回读命中 → `ParseOutcome::Existing{parse_id, status}`；回读未命中（唯一约束保证下异常态）→ `Err(E_BLOB_STORE_FAILED「唯一约束落败且回读失败」)`；非唯一约束错误仍走 `BlobStoreError::sql(e)` 原样映射。未吞错、未伪造成功。
5. **不同语言/指纹隔离**：✔ 唯一键为 `(blob_id, language, parser_fingerprint)`，INSERT 与回读 `find_parse` 均按同一三元组；既有用例 `different_language_distinct_parse_rows`、`fingerprint_change_reparses` 在 132 全量回归内通过。
6. **新风险排查**：✔ `drop(conn)` 仅存在于冲突分支，该分支后续所有路径均 `return`（成功路径 :358 起不经过此分支，不存在 use-after-drop）；`insert_parse_row`/`ingest_canonical` 的内部加锁调用点全部位于 :348 手工加锁之前或其作用域之外，无嵌套加锁；探针模块整体 `#[cfg(test)]`；无 unsafe、无签名变化、无生产路径行为变更（仅冲突分支内部）。
7. **cfg(test) 隔离三点**：✔ 源码 :293（wait 调用）、:613（mod conflict_readback_probe）、:656（mod tests）。双产物符号对照（本会话自行重算）：`conflict_readback_probe` 普通构建 cw-daemon.exe=0 / 测试构建 exe=2；`ten_rounds` 0 / 1；`B1-PROBE` 0 / 0——与 B4.md 声明逐项一致。

**代码审查结论：修复正确、最小、语义保留，无阻断性问题。**

## 3. Executor 证据逐项核对（B1-B4）

- **B1 基线探针**：✔ `B1_baseline_probe_run.log` 实见 `[B1-PROBE] unique constraint hit`（ThreadId(4)）→ `[B1-PROBE] loser about to readback via find_parse (conn lock still held)` → 落败线程 15s 无结果 panic（预期终止），`test result: FAILED. 0 passed; 1 failed; ... finished in 19.21s`、`RC=101`；构建先期完成（Finished in 1.79s），排除构建慢假因。基线根因（旧分支持 conn 锁回读死锁）成立。
- **B2 冲突回读安全**：✔ `B2.md` 源码引用与候选实文一致；十轮独跑 `B3_new_test_solo_10rounds.log`：`--exact --test-threads=1` → `1 passed; 0 failed; 0 ignored`，`finished in 21.02s`，`RC=0`；测试断言覆盖：同一 parse_id、恰一方 Parsed 一方 Existing、status=ok、符号/调用计数>0、同一三元组恰 1 行。
- **B3 冻结逐名+全量**：✔ `blob13_sorted.txt`（13 名）与 `blob13_from_actual.txt` diff exact，且两者 SHA256 均等于冻结 `frozen/manifest.json` 内 `blob/blob13.txt` 的 cc9fccac...；`graphstore131_sorted.txt`（131 名）diff exact 且等于冻结 `graph-store.txt` 的 91f22cf8...；`graphstore132_actual.txt` = 131 + `concurrent_conflict_readback_ten_rounds` 恰 1 处（diff 仅新增 1 行）；`blob14_actual.txt` = 13 + 新增 1。全量 `B3_full_regression.log`：`132 passed; 0 failed; 0 ignored; 0 measured`，`finished in 269.15s`，`RC=0`；`B3_graph_store_junit.xml`：132 testcase、0 failure/error/skipped，testsuite 属性一致。冻结 manifest.json 本身 SHA256=8119557c900ca56d39a512758b30616b53c11da1836d2ac13499130ef4c855f5（自算吻合）。
- **B4 普通构建+隔离+旧卡登记**：✔ `cw-daemon.exe` SHA256 自行重算=`7941e65237b04c35fc0ef451fd743596617ce3a08cc48b64767c605004d63933`（与 B4.md/manifest 一致）；`B4_daemon_build.log`：`callwarden-core v0.3.23`、`Finished in 6m 19s`、`RC=0`；测试构建产物 SHA256=`1261de2a0e1ae21bc719ce1db7d47ab035c0e750a8be498ccd08b5f7a448f691`（自算一致）、`candidate_test_build.log` RC=0。旧卡 T-1797982714322-159889d8 经 daemon 只读查询复核：`lifecycle_status=closed`、`workflow_status=completed`、`decision=COMPLETE`、`next_action=finalize`、`required_role=null`——stale 属实；到期租约 `lease.status`：`L-e6b2fbcc0f3c6fd0`、role=reviewer、agent_id=wb-closer-blobstore-159889d8、session_id=sess-wb-closer-blobstore-159889d8-r1、model_id=Sage-S2.1-Flash、fencing_counter=4、acquired_at=1798003963.0、expires_at=1798007563.0（expired）——与 B4.md 披露逐字段一致。仅登记披露，本卡未写任何事件。

## 4. 治理偏差核验（snapshot 指定值被拒）

- 绑定卡记载：executor report 首次以 snapshot `64e25edc28019f0f` 提交被 daemon 拒绝（`E_TASK_REPORT_SNAPSHOT_MISMATCH`），改用 daemon 权威值 `93775442e6c45632` 并在 result 摘要披露。
- 核验：① 事件 25238（reason_code=reported，in_progress→review）已持久化且 `snapshot_id=93775442e6c45632`（非空）——daemon 接受的最终报告绑定的是权威值；② daemon 投影 `task.next_action` 显示 review_pending、inbound_handoff 指向 25239、evidence 链完整；③ 被拒的 RPC 尝试按 daemon 设计不落事件账本（拒绝不写 task_events），证据树中无 `64e25edc` 字样——该披露仅存在于 executor 会话 result 摘要（未归档为证据文件），与绑定卡（现场主理人实读）记载一致，本审查认可其为已披露偏差。
- 同版影响：**不影响**。`E_TASK_REPORT_SNAPSHOT_MISMATCH` 门禁保证最终落账的 25238 与 workspace authority 一致；本 reviewer verdict 与后续 handoff 均使用同一 snapshot `93775442e6c45632`，同版保证成立。

## 5. 事件链只读核验（task.events）

25227 `created`（none→open）→ 25228 `assignment_queued`（executor A-6642c2020aa095305b478e94）→ 25231 `claimed`（open→in_progress，implementer sess-wb-exec-blobstore-e4df9a78-r1）→ 25232 `assignment_claimed`（A-f118cc843f12e462260c1931）→ 25235/25236 `assignment_completed` → 25237 `assignment_queued`（reviewer A-8c3b5194d36d11dab63a22b0，source_request_id=req-fbb5767e5ea1）→ 25238 `reported`（snapshot_id=93775442e6c45632 非空；evidence_path=`evidence/T-1798008671569-e4df9a78/executor/round1/executor-evidence-manifest.md` 5 段相对路径；evidence_hash=sha256:ed26c260... 与 manifest 实测一致）→ 25239 `handoff_structured`（executor_ready_for_review；task_id/step_id/from_role=executor/target_role=reviewer/evidence_path 5 段相对路径/evidence_hash 均与 manifest 一致；request_id=req-hdoff-e4df9a78-r1-68081f9b；report_request_id=req-fbb5767e5ea1；independence_requirement=required）。**事件链完整、无缺口、无越权写入。**

## 6. 结论

盲审（blind_first_pass）全部独立证据核对通过：修复代码正确（死锁消除、双语义保留、隔离成立、无新风险），B1-B4 证据均有实证支撑且两处归档逐字节一致，治理偏差已披露且不影响同版保证，事件链与候选树完整性成立。**无阻断性 finding，overall=PASS。**

非阻断观察（不进 findings）：
1. snapshot 偏差披露文本未归档于证据树（仅会话 result 摘要），最终落账事件 25238 已绑定 daemon 权威 snapshot，同版保证由 daemon 门禁强制。
2. executor manifest 内列 17 个文件 SHA256 + manifest 本身 = 18 文件，与「18 文件两处归档」口径一致。

后续：正式提交 pass verdict 并按协议交接 reviewer_pass 予 Adjudicator（同版 snapshot 93775442e6c45632）。
