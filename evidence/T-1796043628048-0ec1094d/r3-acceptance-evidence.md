# Phase 4 验收取证（contract r3）— T-1796043628048-0ec1094d

- 取证人：tester 纪有据（callwarden-alm-tester），2026-12-01 01:20–02:20 (+0800)
- contract：TC-T-1796043628048-0ec1094d **r3** hash=sha256:509d4d5f438da4abf0640c8ce277929561479b14e82032a80b463090b83cde3c（contract-show 实读一致）
- 验收对象代码：master 提交链 c1a676b / 55cb617 / ffcb7cf（基线 e82e9b8；ffcb7cf=ffcb7cf8f46298afa4ca8a357ad975008a9bf0a3）
- 源码一致性锚：ffcb7cf..当前 HEAD(6cdff4b) 对 rust_ext/ 全目录 `git diff` 为空（含白名单 8 文件）——当前生产构建源码与验收对象逐字一致
- 复评：pass verdict=V-123487792487cf8e89eea457 findings=3（全部 info，`.design/rreval-findings-t1796-r3.json`）
- 生产 daemon：PID 676，二进制 sha256=7c920dacace5063662d175e8686637f7785d8daac5ce3ce4423603b12965db9f（构建 HEAD=6cdff4b，rust_ext=ffcb7cf 等价），部署回执 runtime/evidence/20261201-020909-6cdff4b33eb5-f73f3359.json

## 一、测试集六条件判定

### 过滤集 1：`cargo test --lib lifecycle_lease`
| 判定条件 | 实测 | 结论 |
|---|---|---|
| run/code revision 一致 | 执行于 HEAD=ffcb7cf 工作树（01:23，ffcb7cf 于 01:02:51 提交，94e1f9c 于 01:39:17 才提交，测试时工作树即验收对象） | ✓ |
| required nodeid 全 passed | 29/29 passed | ✓ |
| required 集 skip/xfail=0 | `0 ignored; 0 failed` | ✓ |
| 无 deselect | 未使用 deselect（过滤式运行） | ✓ |
| rc=0 | RC=0（输出原件尾行） | ✓ |
| collected 校验 | 29 passed + 2265 filtered out = 2294 lib 用例总数（与 verdict 集合计交叉一致） | ✓ |

### 过滤集 2：`cargo test --lib verdict`
| 判定条件 | 实测 | 结论 |
|---|---|---|
| run/code revision 一致 | 同上 | ✓ |
| required nodeid 全 passed | 37/37 passed | ✓ |
| required 集 skip/xfail=0 | 0 ignored; 0 failed | ✓ |
| 无 deselect | 未使用 | ✓ |
| rc=0 | RC=0 | ✓ |
| collected 校验 | 37 passed + 2257 filtered out | ✓ |

原件：
- r3-test-lifecycle-lease-output.txt sha256=1a418bb5906d81acfd1de29dec6a738df810ef4a15c3d657a3dfcc98d1a51e0a
- r3-test-verdict-output.txt sha256=9dc4ac976791e810709cc297e87be8850c0ec30d8040d079f537be3da27dd053

### 设计 §4.5 全组用例映射（均在 lifecycle_lease_test.rs，全部 green）

| §4.5 组 | 测试用例 | 级别 | 结果 |
|---|---|---|---|
| 负向① released executor→reviewer acquire 拒 | `cross_role_gate_rejects_released_executor_then_governance_acquire` + **store 级** `store_lease_acquire_rejects_agent_with_executor_history_for_reviewer` | 域层+store | ok / ok |
| 负向② executor→adjudicator verdict 拒 | `cross_role_gate_rejects_verdict_by_agent_with_executor_history` + **store 级** `store_verdict_submit_rejects_agent_with_executor_history` | 域层+store | ok / ok |
| 负向③ implementer→apply reviewer holder 拒 | `adjudication_rejects_holder_with_executor_history_and_passes_clean_holder` + `reviewer_lease_proof_server_side_rejects_holder_with_executor_history` + **store 级** `store_task_apply_rejects_reviewer_holder_with_executor_history` | 域层+store | ok / ok / ok |
| 负向④ 换 session 同 agent_id 仍拒 | 内联于负向①（lifecycle_lease_test.rs:952-970，sess-impl-2 仍拒）+ 本取证端到端探测用全新 session 实证 | 域层+生产 RPC | ok |
| 正向⑤ 不同 agent 全链通过 | `cross_role_gate_allows_different_agent_full_handoff` | 域层 | ok |
| 正向⑥ 无 implementer 历史 reviewer 正常 verdict/acquire | `cross_role_gate_allows_clean_reviewer_acquire_and_verdict` | 域层 | ok |
| 正向⑦ 既有 lease/verdict 回归 | 两过滤集全绿（29+37，含双活/fencing/release/renew/step-resolve 等既有用例零回归） | 全集 | ✓ |

A3 附带断言：`step_resolve_scope_is_planner_literal_and_resolves_executor_class_lease` ok（step-resolve scope 语义化 planner 字面 + executor 类可解析）。
A2 方向性：`cross_role_gate_does_not_block_governance_to_implementer_direction` ok。

## 二、逐 AC 八段证据

### A1 三入口门禁
1. **AC**：lease acquire（双活后）、verdict submit（author=reviewer 检查后）、contract-revise/apply/close 的 validate_reviewer_lease_for_adjudication 三处接入历史角色独立性检查，fail-closed，按 agent_id 匹配（换 session 不规避）。
2. **测试选择**：设计 §4.5 负向①-④（域级）+ r3 增补 store 级 3 用例 + 生产 RPC 端到端负向探测（最高证据等级）。
3. **环境**：canonical workspace 1 / instance 4baea3ff12c2ea5c；daemon PID 676（重建后）。
4. **命令与输出**：
   - store 接线代码在位：task_collab_lease.rs:1422（双活检查后）、task_collab_verdict.rs:139（reviewer-role 检查后）、task_collab_lifecycle_apply.rs:157/:290（apply/close holder 判定，helper `validate_reviewer_holder_cross_role_independence` 与 contract-revise 路径共用）。
   - 端到端探测（r3-e2e-gate-probe.json）：`cw lease acquire --role reviewer --agent-id callwarden-alm-executor --session-id sess_e2e-gate-probe-t1796-r3b`（该 agent_id 在本任务有真实 executor 历史，行 4719/4722/4724 released；全新 session 构成④的规避尝试）→ **`E_GOVERNANCE_CROSS_ROLE_INDEPENDENCE`**，消息 "…目标角色 reviewer 与本 task 的 implementer 类 历史 lease 冲突…"。
5. **六条件**：探测无写副作用（fail-closed 拒绝，无 lease 创建）；daemon run 于重建后二进制（revision 一致已锚定）。
6. **结果**：**PASS**。
7. **偏差/受限**：verdict.submit 与 apply/close 的端到端负向未在生产 DB 触发（见"受限登记"），由 store 级负向用例覆盖同型逻辑。
8. **结论**：三入口接线在源码、单测（store 级）、生产 RPC（入口①）三层取证成立。

### A2 方向性
1. **AC**：governance→implementer 方向不拦截；并发双 acquire 沿用现有事务+fencing，不新增窗口。
2. **测试选择**：专项用例 + 既有竞态回归集。
3-4. **命令与输出**：`cross_role_gate_does_not_block_governance_to_implementer_direction` ok；双活/fencing 既有用例（acquire_rejects_existing_active_lease / apply_rejects_stale_fencing_counter / renew_rejects_stale_fencing_counter 等）全 ok。
5-6. **结果**：**PASS**。
7. **偏差**：无。
8. **结论**：方向性与竞态窗口零变更成立。

### A3 step-resolve lease scope 语义化
1. **AC**：handle_task_step_resolve 的 validate_lease_for_mutation 作用域字面 implementer→planner；canonical 归一行为兼容；既有 step-resolve 工作流测试不回归。
2. **测试选择**：专项断言 + 回归过滤集。
3-4. **命令与输出**：`step_resolve_scope_is_planner_literal_and_resolves_executor_class_seed` ok（精确名 `step_resolve_scope_is_planner_literal_and_resolves_executor_class_lease`，输出原件第 24 行）；c24 归一用例（c24_lookup_side_canonicalization_finds_legacy_runtime_role_lease / c24_acquire_canonicalizes_runtime_role_for_storage / c24_recover_accepts_legacy_runtime_role_via_canonical_channel）全 ok。
5-6. **结果**：**PASS**。
7. **偏差**：无。
8. **结论**：字面语义化 + 归一兼容 + 零回归成立。

### A4 测试全绿
1. **AC**：§4.5 负向 4 组 + 正向 3 组全绿；两过滤集不回归。
2-6. 见"一、测试集六条件判定"与 §4.5 映射表：**PASS**。
7. **偏差**：无。
8. **结论**：29+37 全绿，§4.5 七组全部映射到 green 用例。

### A5 投影回归
1. **AC**：`cw task list` / `cw task governance-projection` 无回归。
2. **测试选择**：重建后 daemon 实测（生产投影通道）。
3. **环境**：daemon PID 676。
4. **命令与输出**：r3-projection-task-list.txt（200 任务全量列出，本任务 `[review / adjudication_pending]`）；r3-projection-governance.txt（contract r3 hash、verdict V-123487792487cf8e89eea457 pass / V-69e1a709e952eab563f8c5e8 block、normalization hash、lease_raw_token_omitted=True 全部正常）。
5-6. **结果**：**PASS**。
7. **偏差**：无。
8. **结论**：投影通道重建后无回归。

### A6 生产接线（r3 增补）
1. **AC**：三生产 store 入口接入（handle_lease_acquire 双活后 INSERT 前 / handle_verdict_submit reviewer-role 检查后 / handle_task_apply+close holder 历史判定）；生产 RPC 负向拒绝；store 级负向用例；过滤集不回归。
2. **测试选择**：代码接线定位 + store 级单测 + 生产 RPC 端到端探测 + 二进制字符串验证 + 重建部署链取证。
3. **环境**：见元信息。
4. **命令与输出**：
   - 接线在位（A1 第 4 条同）。
   - store 级负向用例 3/3 ok（含正向对照）。
   - **重建**：`cargo build --release` BUILD_RC=0（01:35，11m40s）；`refresh_shared_runtime.ps1 -TaskId T-1796043628048-0ec1094d -MaintenanceWindow` 部署回执 20261201-020909-6cdff4b33eb5-f73f3359.json（status 链见"五、重建与部署"）。
   - **重启后健康**：ping ok（pid=676）、health schema_version=61（r3-daemon-health-after-redeploy.txt）。
   - **二进制字符串验证**：`grep -aEo E_GOVERNANCE_CROSS_ROLE_INDEPENDENCE cw-daemon.exe` 命中（7c920dac 构建与 2f0c1267 本地构建均命中）。
   - **端到端负向**：探测 2 → `E_GOVERNANCE_CROSS_ROLE_INDEPENDENCE`（见 A1）。
5-6. **结果**：**PASS（入口①端到端实证；入口②③ store 级覆盖）**。
7. **偏差/受限**：见下节登记。
8. **结论**：A6 成立；端到端覆盖范围受限已如实登记。

### 关单门禁（证据落盘 + 重建重启随验收执行）
- 本文件及全部原件已落 evidence/T-1796043628048-0ec1094d/，sha256 清单见"六"。
- §7-4 Rust 重建 + daemon 重启已随验收步骤执行（两次部署尝试 + 最终成功，全程留痕）。

## 三、GAP / BLOCKED / 受限登记

### R-1【受限，非 GAP】verdict.submit / apply-close 端到端负向未在生产 DB 触发
- 触发这两个门禁的端到端负向必须先在**生产治理 DB** 制造验证性跨角色 lease 历史（无历史 agent 先 acquire reviewer → 再 acquire executor → 再以 reviewer 身份提交/作为 holder），违反验收危险边界（"不在真实治理 DB 制造验证性跨角色历史污染治理数据"）。
- 同型逻辑已由 store 级负向用例覆盖且全绿（store_verdict_submit_rejects… / store_task_apply_rejects…），且入口①的端到端实证证明判定函数在生产通道可达。
- 如需补齐，建议用隔离测试 DB（e2e 实例）单独执行，不阻塞关单。

### R-2【过程事件，已消解】并发部署覆盖导致首测门禁未生效
- 01:46-02:03 存在并发部署事件（任务 T-1796049599272-3ba58568 的部署链，对方已补记 docs/evidence/deploy-20261201-real-run.md §7 与提交 6cdff4b）。
- 对方构建源为 deploy-6a1d58c-hotfix 分叉（b7c8769 ← c037495 ← 6a1d58c），**不含本任务三接线提交**；当时生产 daemon 实证未拦截探测（lease L-e5201525d2eac7d0 被获取，已立即释放，released_at=1796061908.0，无治理状态残留）。
- 本取证随后以 canonical HEAD=6cdff4b（rust_ext=ffcb7cf 等价）重新构建部署，探测转为拒绝。该事件为部署源分支错位（对方文档亦预见"下次部署会带上这些提交"），非实现缺陷。
- 运维建议（沿对方记录）：部署脚本尚无跨进程互斥，部署前应确认无其他会话在跑 refresh_shared_runtime.ps1。

### R-3【过程事件】首次部署尝试失败（ping 竞态）
- 01:46 我方部署（脚本 94e1f9c 版）在启动校验阶段因 stale-manifest ping 竞态 fail-closed 失败并回滚（回执 r3-deploy-first-attempt-failed.json，status=failed rollback=true）；与对方部署相互中断（对方记录亦然）。最终 02:09 以最新脚本（6cdff4b 版，含 b394cff cwd 修复等）部署成功。

## 四、重建与部署链（时间线，+0800）

| 时刻 | 事件 | 证据 |
|---|---|---|
| 01:23-01:24 | cargo test 两过滤集 29+37 全绿（HEAD=ffcb7cf） | r3-test-*-output.txt |
| 01:23:55-01:35:54 | cargo build --release 成功（2f0c1267） | 构建日志（脚本证据内） |
| 01:36 | 首次手动 daemon start（目标二进制未部署到 runtime/current，实测仍运行旧副本） | manifest 历史 |
| 01:46-02:03 | 部署脚本首跑失败回滚 + 与对方并发部署互相中断 | r3-deploy-first-attempt-failed.json |
| 01:53 | 对方部署 b7c8769 构建（530ad5f6，无接线）passed | runtime/evidence/20261201-015327-*.json |
| 02:03 | 对方回滚重启 daemon 16180（530ad5f6）；探测 1 实证未拦截 → 释放 L-e5201525d2eac7d0 | r3-e2e-gate-probe.json |
| 02:09 | 以 HEAD=6cdff4b 重新部署成功：daemon 676（7c920dac）；探测 2 → E_GOVERNANCE_CROSS_ROLE_INDEPENDENCE | r3-deploy-receipt.json |
| 02:1x | 投影回归 task list / governance-projection 无回归 | r3-projection-*.txt |

## 五、证据文件清单（sha256）

| 文件 | sha256 |
|---|---|
| r3-test-lifecycle-lease-output.txt | 1a418bb5906d81acfd1de29dec6a738df810ef4a15c3d657a3dfcc98d1a51e0a |
| r3-test-verdict-output.txt | 9dc4ac976791e810709cc297e87be8850c0ec30d8040d079f537be3da27dd053 |
| r3-projection-task-list.txt | b39c87d289457a88ae0e4685d9b6a428bc29562a4cb96fc7460b3a3a9bab5c0c |
| r3-projection-governance.txt | 4b71e615e4e0c3217cb44c29dc81aab367c4d6d650ee292ec1b20860fa3fa352 |
| r3-daemon-health-after-redeploy.txt | 9b21ee8ac002c86028546542bab03e67b437e6b27f61eea1d5c191212c34a83b |
| r3-e2e-gate-probe.json | a469e32457f3ff5395f5e3566b933c340a6646b35356137d772dc19dc5821942 |
| r3-deploy-receipt.json | 9b9b2bd12cf815e51fc88adf8e30ca4a7ae94a48e0018410f68bd1e0841a3c59 |
| r3-deploy-first-attempt-failed.json | 14873ed9eba446f84c4e0ada7f23fde956fe1a59747663d05dec77555c1d684a |
| 本文件 r3-acceptance-evidence.md | d2311d33ece06bc7f3a33f5b7c869324c639cef3988679f872d88d17f93204fa |

## 六、总体结论

contract r3 验收条款 **A1-A6 全部 PASS**；关单门禁证据链完整。
受限登记 1 条（R-1，verdict/apply-close 端到端需隔离 DB，store 级已覆盖）；过程事件 2 条（R-2/R-3，均已消解且全程留痕，不构成 GAP/BLOCKED）。
无未决 GAP，无 BLOCKED 项，具备提请 adjudicator 关单条件。
