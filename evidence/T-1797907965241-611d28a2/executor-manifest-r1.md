# Executor 证据清单 · 轮次 1 · T-1797907965241-611d28a2

- task_id: T-1797907965241-611d28a2
- dispatch_id: REQ15-G4-STREAM-BARRIER-611d28a2
- assignment_id: A-35738ee31227503f684fb7f6（首步；第2步 assignment A-ca28d739fe60418942e5b44c）
- 执行者: wb-executor-g4-611d28a2 / inst-wb-executor-g4-611d28a2-20261222 / sess-wb-executor-g4-611d28a2-20261222 / sage-2.1-flash / executor
- 候选树: C:/Users/wanpi/.codex/worktrees/g4-stream-barrier-611d28a2/callwarden（分支 codex/g4-stream-barrier-611d28a2，基线 32d10b8db6ae3c5de5b0718b2f2fd4690ecb43fc）

## 改动摘要

### 第1步 S-1797908016994-d3c29f38 · rust_ext/src/daemon/task_collab_review_evidence.rs
- 仅 cfg(test) 追加 `g4_stream_barrier` 同步观测点模块（origin 标记 `g4-stream-barrier` 定向）：metadata 预检拒绝分支写 `<目标>.g4precheck`（`precheck_len=<字节>`）；流式读取首个非空块完成后写 `<目标>.g4paused`（`precheck_len=<字节>,first_chunk=<字节>`）并有界等待 `<目标>.g4release`（60s 超时放行、不死锁）。
- `read_evidence_bytes` 内两处 cfg(test) 钩子：预检拒绝记录、首块暂停。生产逻辑、签名与非测试行为零变化，无新增生产接口；正常构建不含测试钩子。
- diff：+91 / -0，全部为 cfg(test) 内容。
- blob：before 0bfbe5c0673b382385c1c351c2be297094c82e78 → after 6d1c231b7032d5bb2031b1b65b3b9ada41db40a0
- 提交：b487287796b47ac57fe1338aacaf444cae64c86a
- report：request_id=req-g4-exec-s1-r1，snapshot_id=907e2a2288309637，change_ids=[CA-6862cfbc30737a240d1c208d]

### 第2步 S-1797908016994-d3c3b878 · rust_ext/src/daemon/task_collab_tests_receipt_proof.rs
- 改写 `r2proof_evidence_grow_during_streaming_read_rejected`（名字保留）：替换旧「Barrier + 延时追加 + 最多 32 次碰撞」竞态方案为 cfg(test) 同步观测点驱动的单次确定性序列——组1 等值不追加完整读且逐字节一致；组2 预存 +1 仅 metadata 预检拒绝（.g4precheck=precheck_len=8388609，无 .g4paused）；组3 首块完成后追加 1 字节并 flush、释放读者、恰读限额+1 流内拒绝。两拒绝均 E_EVIDENCE_SIZE_LIMIT 且观测 8388609 字节。
- 新增测试侧 helper：`sidecar_path`、`wait_for_path`（存在且内容非空方为信号完成，规避文件创建与内容落盘间微窗口）。
- 清理改写后不再使用的 `use std::time::Duration;`（Barrier/Arc 仍被既有并发测试使用，保留）。其余 5 个既有测试与全部 helper 逐字保留。
- diff：+139 / -64，仅此文件。
- blob：before 694e2c0c5b73c0c5038e6e9015cb072a0412f9ac → after cc7762ba904de9b125cbb1412ab8f2bf5d3a61af
- 提交：f1318e797082b58214f99cf06c9f4c2dce7d0f24

## 测试机报结论（专用 target C:/Users/wanpi/AppData/Local/Temp/cw_g4_611d28a2_target）

- 第1步后 `cargo test --lib gate_evidence`：12 passed / 0 failed / 0 ignored（2893 filtered out）——既有用例零回归。
- 第2步后 `cargo test --lib r2proof`：6 passed / 0 failed / 0 ignored（2899 filtered out），含改写后的确定性测试（终态 15.01s→16.19s 单次通过）。
- 第2步后 `cargo test --lib gate_evidence`：12 passed / 0 failed / 0 ignored（2893 filtered out）。
- 中间失败留档（未覆盖，按失败点整改后单次重跑验证）：
  1. r2proof-after-step2.log：编译期 E0597（thread::spawn 要求 'static，闭包借用了局部 dir）——以 owned PathBuf 捕获修复，断言未弱化。
  2. r2proof-after-step2-rerun1.log：`.g4paused` 读到空内容（文件创建与内容落盘间微窗口）——wait_for_path 改为等待「存在且内容非空」修复，断言仍为单次精确匹配。

## 提交

- 第1步：b487287796b47ac57fe1338aacaf444cae64c86a
- 第2步（当前 HEAD）：f1318e797082b58214f99cf06c9f4c2dce7d0f24
- 候选树状态：干净（两步仅白名单两文件，证据/日志/临时文件未提交）

## 树外证据文件清单（SHA256）

根：C:/Users/wanpi/.codex/visualizations/2026/12/09/01a25a3e-2bb8-7f72-8c0d-c1d197dc56c8/req15-observe-20261221/evidence/T-1797907965241-611d28a2/executor/轮次1/

| 文件 | SHA256 |
| --- | --- |
| gate_evidence-after-step1.log | 05363fe56217545d2d41af968942836c733652ea3a8257bcd6e6fc05b8dfddf8 |
| r2proof-after-step2.log | 3f01981e1f48bb5df0231aaa0c7fe86f524e2cb8d95dd3f7bcc43ae9af0e8e9f |
| r2proof-after-step2-rerun1.log | 8dded0cf606d8c42a85f0f4515f611229690a386fb8e16a815631c6211b98dd8 |
| r2proof-after-step2-rerun2.log | f240b93577291ae2a89850b47bab2988d9c47563e2b06b109c57deee65ece2bf |
| gate_evidence-after-step2.log | da113462284aea8a039c061bf0bce5b579239573e1e92417bb6257cd12895138 |

## 风险与未覆盖项

- 旧测试模块级文档（task_collab_tests_receipt_proof.rs 顶部 §G4 行）仍描述「Barrier 同步屏障」，属既有行不在本步白名单改动内，未改；语义以改写后测试与其 doc 注释为准。
- 全库测试未跑（与其他卡共用机器，错峰由 Tester 统一安排）；本卡按派工只跑 gate_evidence 与 r2proof 定向集。
- G4-3 并行调度与正常无钩子构建由独立 Tester 按计划另验。
