# Reviewer Verdict R1 — T-1796110066832-ef0e7350（S3 snapshot 与 overlay）

- 评审身份：reviewer-adr-s1（instance reviewer-adr-s1-inst1 / session reviewer-adr-s1-20261203），
  与 executor 身份完全分离（blind first pass）。
- 评审日期：2026-12-03
- 快照：ee9bb88c28ed2715（workspace_instance 4baea3ff12c2ea5c，publish generation 1，
  symbol_count 922225 / call_count 331371）
- view_manifest_hash：8fa3303aefebdd842d978cb0d3459a92129a9a8b4ad084bac33c55424ecf45bb
  （role_view.get，contract_hash 与 TC-T-1796110066832-ef0e7350 rev1 一致）
- 合同：TC-T-1796110066832-ef0e7350 rev1 sha256:ab2f4e99…；
  role contract rcl-T-…-reviewer rev1 sha256:3e8debc9…（c14n role-contract-c14n/v1）

## 复核内容

1. **证据哈希复算（7/7 一致）**：task.events 中 7 份 evidence_hash 与磁盘文件
   SHA256 逐条吻合（s13.1 c75703b8…、s13.2 e6c6b77c…、s13.3 d1d9d35b…、
   s13.4 886d5b0b…、s13.5 9c98a257…、s13.6 868063eb…、s13.7 13ce302a…）。
2. **提交存在性与范围**：55c8e3cb（snapshot_git.rs）、5ed1ee5c（snapshot_plain.rs）、
   348ad7f4（overlay.rs）、698ae337（workspace_view.rs）、efe7ef02（data_class_guard.rs）、
   c6a10f3（install.py + tests/test_install_git_version.py + s13.6 证据）、
   cece6ad（snapshot_integration.rs + s13.7 证据）、a8d68b8（commit ledger）。
3. **回归复核（独立重跑）**：cargo test --test snapshot_integration → 3/3 passed；
   pytest tests/test_install_git_version.py → 11 passed（与 test_install_hooks_unified.py
   合计 32 passed）。

## Verdict

7 个 step 全部 **PASS**（blind_first_pass，phase=blind_first_pass，overall=pass，
findings=[]），逐 step verdict_id：

| step | step_id | verdict_id |
| ---- | ------- | ---------- |
| #0 s13.1 snapshot_git.rs | S-1796110066846-efe291a8 | V-90d01c24847b4e2670df25f2 |
| #1 s13.2 snapshot_plain.rs | S-1796110066846-efe4b488 | V-1629d26b711c99edf9222548 |
| #2 s13.3 overlay.rs | S-1796110066846-efe526fc | V-d7f8bb8e0cb24d888a9a3a93 |
| #3 s13.4 workspace_view.rs | S-1796110066846-efe5f6cc | V-390c48637e3d0269470d2e02 |
| #4 s13.5 data_class_guard.rs | S-1796110066846-efe648d4 | V-e8610127490d98e8f4912277 |
| #5 s13.6 install.py | S-1796110066846-efe68ba0 | V-8665beaf5621c3860ffa705e |
| #6 s13.7 集成测试 | S-1796110066846-efe86894 | V-324b871a0edcc34aed9f7bf1 |

（step#0 另有一条早期探针 verdict V-e8bb699bb5be90d1ecda719e（attestation 为
探针文本），已被同 step 的正式 verdict V-90d01c24… 覆盖。）

## 披露（均不构成 blocking finding）

1. **白名单缺口（计划侧）**：step#5 白名单仅 install.py；新增测试文件
   tests/test_install_git_version.py 在白名单外。沿用 s13.5（mod.rs）披露先例：
   changes-json 只报白名单文件，测试文件在 result 文本披露；commit c6a10f3
   全量清单含该文件。属计划侧缺口，交后续 Planner 修订步骤白名单。
2. **result 文本笔误**：step#5 result 称"新增 12 测试（32 passed 含 20 现有
   install_hooks）"，实际新增 11 个（hooks_unified 现有 21 个），合计 32 正确。
3. **实现期断言修正**：s13.7 集成测试 `cp12_overlay_reread_skip_and_prune`
   还原后视图断言首版误写空集，实现期已修正为"回到 base（含该文件）"。
4. **环境修复（非本任务 scope）**：闭环期间 daemon git probe 间歇性返回
   E_GIT_PROBE_FAILED（exit 0xC000013A，STATUS_CONTROL_C_EXCEPTION）。
   根因是 daemon 运行于沙箱 job object 内导致 git 子进程被间歇终止；将 daemon
   迁出沙箱重启后 6/6 稳定。属环境级修复，未改动任务代码。
5. **诊断残留**：git_probe.rs 存在诊断性未提交改动（错误分支加入 exit/stderr
   输出），闭环后回滚；workspace 38（cw-probe-nongit）注册条目因 principal
   授权不足无法软删（磁盘目录已清理），留痕。

## 结论

任务 T-1796110066832-ef0e7350 七步交付全部复核通过，未 apply / 未 close /
未 supersede / 未裁决；移交 adjudicator 独立裁决（adjudicator 必须使用与 reviewer
分离的身份/会话，并以真实 lease 执行 apply/close）。
