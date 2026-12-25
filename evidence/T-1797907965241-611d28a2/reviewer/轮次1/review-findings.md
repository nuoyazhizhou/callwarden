# G4-STREAM-BARRIER 独立盲审清单（Reviewer 柯明察 · 轮次1）

- task_id: T-1797907965241-611d28a2
- step_id（本棒绑定）: S-1797908016994-d3c3b878（第1步 S-1797908016994-d3c29f38 一并核验）
- dispatch_id: REQ15-G4-STREAM-BARRIER-611d28a2
- assignment_id: A-90cbd2c4dfd9e3f6be964b20（reviewer / step2）
- 候选树: C:/Users/wanpi/.codex/worktrees/g4-stream-barrier-611d28a2/callwarden
- 分支: codex/g4-stream-barrier-611d28a2；HEAD=f1318e797082b58214f99cf06c9f4c2dce7d0f24；`git status --porcelain` 干净
- 代码基线: 32d10b8db6ae3c5de5b0718b2f2fd4690ecb43fc
- 冻结 manifest SHA256: c48ce5f8cfe47f8cfe295304ce2af4d8ee3b91291132f936f1bc58cfe3192974（本地复算一致）
- Task Contract: TC-T-1797907965241-611d28a2 rev1 sha256:c53f92b32992437ab21b47fc325d0f69deaaf8b9884d251b6abfa4537fc7073c（daemon 读回一致）
- Role Contract: rcr-T-1797907965241-611d28a2-reviewer-r1 sha256:0f28567eaa44c56c523fa9c33171072cfa749740fa19d28df0df04b2057ae881（daemon role prompt bundle 读回一致）

## 1. 独立性

- 本棒身份与 Executor（wb-executor-g4-611d28a2 / inst-wb-executor-g4-611d28a2-20261222 / sess-wb-executor-g4-611d28a2-20261222）零重叠；instance/session 均为新注册。
- 未参与实现；结论只依据磁盘原文、diff、机报原件与 daemon 账本。

## 2. diff 范围（G4-3 / C1）

- `git diff 32d10b8d..f1318e79 --stat`：仅 2 文件，+230/-64；两提交各恰一文件。
- 第1提交 b4872877：task_collab_review_evidence.rs +91/-0，0 删除行；全部新增位于 `#[cfg(test)]`（mod g4_stream_barrier 整体 + read_evidence_bytes 内 3 处钩子）。
- 第2提交 f1318e79：task_collab_tests_receipt_proof.rs +139/-64，仅 import 清理 + r2proof_evidence_grow_during_streaming_read_rejected 改写 + 新增 sidecar_path/wait_for_path 两个测试 helper；其余 15 个函数逐名保留（fn 名单 diff 仅新增 2 helper）。
- `#[test]` 计数基线=6、HEAD=6，逐名一致：r2proof_remediation_return_receipt_replay_after_status_advancement / r2proof_evidence_grow_during_streaming_read_rejected / r2proof_single_object_limit_plus_one_byte_rejected / r2proof_task_total_quota_plus_one_byte_rejected / r2proof_concurrent_distinct_contents_over_quota_only_one_commits / r2proof_reparse_point_path_rejected。
- 生产签名/逻辑零变化；正常构建（cargo check --lib，dev profile）通过，cfg(test) 钩子不参与。

## 3. 观测点语义（第1步）

- origin 定向：`is_target` 仅匹配 `origin == "g4-stream-barrier"`；全仓该字符串仅出现在 ORIGIN_MARKER 定义与第2步测试（组2/组3），生产调用方（verify_evidence_ref、recheck、evidence_pin 150/735/782）传入真实 origin，零介入。
- 预检拒绝分支（task_collab_review_evidence.rs:350-354）：marker 目标写 `<canon>.g4precheck`（内容 `precheck_len=<字节>`）后返回 E_EVIDENCE_SIZE_LIMIT。
- 首块暂停（:388-394）：`n > 0 && !g4_first_chunk_done` 时写 `<canon>.g4paused`（`precheck_len=…,first_chunk=…`）并等 `<canon>.g4release`，RELEASE_WAIT=60s 超时放行（不死锁、异常释放）；暂停点在 `buf.extend_from_slice` 之后，放行后继续原读取逻辑，不注入错误。
- 路径隔离：sidecar 以 resolved_canon（canonicalize）为基准；组1/组2/组3 各用独立 tempdir 文件（grow.md / static_plus1.md），并行不串扰。

## 4. 测试改写语义（第2步）

- 组1（控制，origin=r2proof-grow-control 非 marker）：恰限额完整读 + `assert_eq!(control, exact)` 逐字节一致（较旧版仅断言 len 更强）。
- 组2（静态超限，origin=marker）：预存 +1 → 预检拒绝，断言 code=E_EVIDENCE_SIZE_LIMIT、message 含 8388609、`.g4precheck` 内容=precheck_len=8388609、`.g4paused` 不存在（无首块事件）。
- 组3（主组，origin=marker，后台 reader 线程）：wait_for_path(.g4paused, 30s) 有界等待 → 断言 paused 内容=precheck_len=8388608,first_chunk=262144（机器证明预检长度=8 MiB 且首块已读）→ 追加 1 字节 + sync_all → 写 .g4release → join 断言 Err(E_EVIDENCE_SIZE_LIMIT) 且 message 含 8388609（实际读到限额+1）→ 终态断言 len=LIMIT+1、前 8 MiB 未改写、追加字节为 '!'。
- 顺序证明链成立：grow.md 此前仅被组1（非 marker）读取，无 sidecar 遗留；.g4paused 只能由组3 reader 写入，其内容证明预检观测为 8 MiB，而错误观测 8388609 只能来自流内读到追加字节 → 流内拒绝（区别于预检拒绝）。
- 转红路径核验：去掉暂停钩子 → 组3 30s 超时转红；去掉预检钩子 → 组2 read_to_string(.g4precheck) panic 转红；追加挪到预检前 → 无 .g4paused → 超时转红；断言未弱化（无同步移除、无冒用预检通道）。
- 组1/组2/组3 均单次运行、无 sleep 竞态、无重试；旧「Barrier+延时+最多32次碰撞」方案被替换（属修缺陷，非弱化）。

## 5. 验收条款对照

- G4-1 序列证明：组3 paused 信号 + 错误观测字节数机器证明 预检=8MiB → 首块完成 → 追加 1 字节 flush → 释放 → 读到限额+1 → 流内拒绝；单次运行。✔
- G4-2 三组实证：组1 等值完整读逐字节一致；组2 预存+1 仅预检拒绝且无首块事件；组3 读中增长流内拒绝；两拒绝均 E_EVIDENCE_SIZE_LIMIT；去同步/挪追加均转红。✔
- G4-3 隔离与构建：并行（默认线程）与串行（--test-threads=1）各实跑 r2proof 6 passed；gate_evidence 12 passed；cargo check dev profile 通过；旧 6 项逐名保留全跑；生产签名不变。✔
- C1：单树单步一文件；独立四棒；旧用例逐名全保留；Executor 首个失败原件（E0597 编译失败）与 rerun1 语义失败（.g4paused 空内容，left=""）及 rerun2 成功机报均排他留档于 executor/轮次1/。✔
- C2：机报与原件对照——executor rerun2（6 passed）与本棒独立复跑一致；失败原件未被当作命中。✔

## 6. 机报与复跑对照

Executor 原件（executor/轮次1/）：
- r2proof-after-step2.log（sha256 3f01981e…）：E0597 编译失败（中间版本，root 借活期不足）——失败对照留档。
- r2proof-after-step2-rerun1.log（8dded0cf…）：5 passed / 1 failed，r2proof_evidence_grow… 在 584:5 断言失败（left=""，.g4paused 空内容微窗口）——失败对照留档，且证明 HEAD 的 wait_for_path 非空检查为必要修复。
- r2proof-after-step2-rerun2.log（f240b935…）：6 passed / 0 failed。
- gate_evidence-after-step1.log（05363fe5…）/ gate_evidence-after-step2.log（da113462…）：12 passed / 0 failed。

本棒独立复跑（reviewer/轮次1/，隔离 target cw_g4_611d28a2_target）：
- r2proof-parallel-reviewer.log：6 passed / 0 failed（20.93s）。
- gate_evidence-reviewer.log：12 passed / 0 failed（2.78s）。
- r2proof-serial-reviewer.log（--test-threads=1）：6 passed / 0 failed（60.67s）。
- cargo-check-dev-reviewer.log：dev profile 通过（1.87s，276 warnings 为既有基线）。

## 7. Findings（PASS 附建议，均不阻断）

1. suggestion · owner_route=executor · 组3 等待窗口不对称：测试侧 wait_for_path 30s（task_collab_tests_receipt_proof.rs:588）短于读者侧 RELEASE_WAIT 60s（task_collab_review_evidence.rs）。极端负载下读者慢于 30s 到达首块时测试转红而读者仍在等待——失败方向安全、无死锁，但可能产生环境性假失败。建议对齐两窗口或在测试注释标明不对称是有意的。
2. nit · owner_route=executor · 组3 断言 first_chunk=262144 隐含「首次 read 满读 256 KiB」假设（task_collab_tests_receipt_proof.rs:593）；网络盘/特殊 FS 部分读会转红。当前验收环境（本地 NTFS + 隔离 target）实测满足，属宁严勿松方向。

## 8. 结论

PASS（blind_first_pass）。两提交范围、cfg(test) 隔离、观测点定向语义、三组测试语义、旧用例保留、正常构建无钩子均核验通过；独立复跑并行/串行全绿；无 🔴 blocker。
