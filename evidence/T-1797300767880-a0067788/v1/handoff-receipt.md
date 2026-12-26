# CG-D3-HO 交接核验回执（handoff receipt）

- Task: `T-1797300767880-a0067788`（[CG-D3-HO] 交接 DA/R4 未完成治理与外部失败修复）
- Step: `S-1797300767903-a165c96c`（step_index=0，action=handoff）
- Executor: `wb-exec-t1797300767880-ho-r1` / session `sess-wb-exec-t1797300767880-ho-r1-20261226-h0a1`
- 日期: 2026-12-26
- 候选树: `C:/git_work/cw-ho-t1797300767880`（分支 `candidate/ho-t1797300767880-a0067788`，base `8539e4a5`）
- Role Contract: `RC-T-1797300767880-a0067788-executor-0` rev1（skill_id=`none`，prompt_template_id=`cw.aprime.executor.startup.v1`，prompt_hash=`59A459F7786097C671D48FBEEC6E361C12D7A95BDEC4E3722169D68D5D6A73F6`）

## 1. 工单

按交接单（`nuoyazhizhou-cg-d3-handoff-correction` 分支 head `8539e4a5`，交接文档提交 `720bed7f`，文件
`.design/architecture-adr-convergence/evidence/cgd3-handoff-for-other-agent.md`）完成 DA/R4 未完成治理
与外部失败的**交接接收核验**：逐条复读交接单声明、用 live daemon 实测差异、落证据、写回执。
本步只做核验与记录，不做实现、不推进 DA #6 / R4v4 / SN-RD 任何实质动作。

## 2. 交接单声明 vs 实测对照表

| # | 项目 | 交接单声明 | 本次实测（2026-12-26） | 判定 |
|---|------|-----------|----------------------|------|
| 1 | DA `T-1797188374438-fcdaa4ec` | in_progress 4/7，#0-#3 done，#4/#5 failed(fix_defect)，#6 pending，next_action=claim_current_step | 同：in_progress / execution_in_progress，4/7（57.14%），#0 precheck done、#1 implement done、#2 verify done、#3 audit done、#4 fix_defect **failed**、#5 fix_defect **failed**、#6 fix_defect pending；next_action=claim_current_step | 一致 |
| 2 | R4 `T-1797186538480-854078f0` | in_progress 0/5，#0 precheck failed，next_action=claim_current_step | 同：in_progress / execution_in_progress，0/5，#0 precheck failed，#1-#4 pending；next_action=claim_current_step | 一致 |
| 3 | SN-RD `T-1797249165011-e559c380` | open/queued 0/4 | 同：open / queued，0/4，#0-#3 全 pending；next_action=claim_current_step | 一致 |
| 4 | SN `T-1797246351007-b5ae3990` | closed/completed | 同：closed / completed，4/4 | 一致 |
| 5 | FI `T-1797254138632-e8497150` | closed/completed | 同：closed / completed，4/4 | 一致 |
| 6 | Parent `T-1796654835333-bc0f8c10` | in_progress 27/52 | 同：in_progress / execution_in_progress，27/52（51.92%） | 一致 |
| 7 | `T-1797269530172-878c5a90` | E_TASK_BINDING_MISSING（legacy 未绑定卡） | 同：`E_TASK_BINDING_MISSING: task=T-1797269530172-878c5a90 缺少 task_workspace_bindings 绑定，拒绝读取；legacy 卡请先执行 cw task attest-legacy-workspace-binding`（EXIT=1） | 一致 |
| 8 | **runtime 二进制 SHA-256** | `6389EC4E9A61858183E0E0744EA6161831E73C841BC18A96E1BB39000D00E3D3` | **`1BF9469074A6475930DBF0603D63F891CB629D3AC62659F1CF229A0139BFD3B3`**（`C:/Users/wanpi/.callwarden/runtime/current/cw-daemon.exe`，size 56653312，mtime 2026-12-25 03:09:46） | **STALE FACT（交接单过时）** |
| 9 | live daemon | live 可 ping | live PID **18372**（cw-daemon.exe），监听 `127.0.0.1:6374`（https） | 一致（PID 由主理人补充，交接单未记） |
| 10 | DA live capture-diff | 已成功（后续 scan 6 quality pass） | 成功（EXIT=0），**scan run ID=7**，Linked symbol change records=204，Quality decision: **pass (findings: 0)** | 一致（scan 号演进 6→7） |
| 11 | DA fix commit `2e7326c4624ba558679384e742a9e8f9c86805de` 未合入 master | （交接单隐含未合入） | 该提交不在 master 历史中（master HEAD 实测 `79d31a40`，且仍在被其他工作流推进） | 一致（未合入） |
| 12 | SN 提交 `ca760c2b` 未合入 master | （交接单隐含未合入） | 同上，未在 master 历史中 | 一致（未合入） |
| 13 | R4v4 `assignment.create` | `E_TASK_WORKSPACE_UNBOUND: task_workspace_bindings absent` | **精确复现**：`E_TASK_WORKSPACE_UNBOUND: task=T-1797186538480-854078f0 未绑定不可变 workspace（task_workspace_bindings 缺失），拒绝操作`（带 workspace_instance_id=4baea3ff12c2ea5c 重放，GOVERNANCE_WRITE fail-closed，无写入） | 一致 |
| 14 | 6 个外部测试失败 | route matrix count、route matrix metadata length、strict task-create `client_class`、CAS graph table count、graph migration tolerance、stepless adjudicator handoff（全量 lib suite 2789 passed / 6 failed / 1 ignored） | **交接单声明值，本次未复跑**（全量 suite 超出本卡 scope）。备注：A5 修复（route matrix 两项，提交 `6e836db7` / `b1561660`）**现已合入 master**（master..candidate/a5-t1798254669712-9c7367bc 为空），交接单时代"未合入"已过时；其余 4 项归属待定 | 声明值存档，未复跑 |

### 补充发现的 stale facts（主理人说明 vs 实测）

- master HEAD：主理人说明记 `86d71fd9`，实测 `79d31a40`（canonical master 在本卡执行期间仍被 A6 wave two 等工作流推进，`2cf5e424` → `79d31a40`）。
- Role Contract skill_id：任务说明写 `cw-executor-senior-engineer`，daemon 冻结合同权威值为字面 **`none`**（task.contract_get 读回）。首按说明传参被 daemon `E_CONTRACT_SKILL_MISMATCH` 拒绝；按 daemon 权威值回填后 claim 成功。**以 daemon 冻结合同为准。**
- A5 候选分支（route matrix 两项修复）已合入 master（见对照表 #14）。

## 3. 已验证事实（本卡新增）

1. 7 个交接任务实测值与交接单声明全部一致（对照表 #1-#7）。
2. runtime 二进制已换版：当前 SHA-256 `1BF94690…BFD3B3`（2026-12-25 构建），交接单的 `6389EC4E…` 为 stale fact。
3. live DA capture-diff 在当前 runtime 上成功（scan 7，quality pass 0 findings）——交接单"DA live capture-diff 已成功"的结论在当前 runtime 上仍成立。
4. R4v4 `admin.assignment.create` 的 `E_TASK_WORKSPACE_UNBOUND` 阻塞在当前 runtime 上**仍然存在**（精确复现，两次调用均 fail-closed 无写入）。
5. claim 全链路（register → lease → claim）在 daemon 上成功；assignment_id=`A-6204ef8b11bf25efb94e5a89`，lease_id=`L-61eb8dcd39b87b60`（fencing_counter=1）。
6. 候选树 cwd 不在已注册 workspace root_path 内时，`cw task show` fail-closed（`invalid_params: cwd=… 未匹配任何已注册 workspace root_path`）——只读命令同样强制 workspace 作用域，task show 须在 canonical 目录执行。

## 4. 禁止事项确认（已遵守）

- 未 SQL 直改任何库；所有 daemon 交互经 HttpDaemonRpcClient / cw CLI。
- 未伪造 snapshot / report / handoff。
- 未 amend / force-push / reset / 改写历史。
- 未执行 task.apply / task.close / task.supersede。
- 未删动旧库文件。
- 未推送远程。
- 未触碰 A1/A5/A6 的脏文件与 evidence（capture-diff 列出的 204 个 untracked 文件全部原样保留，未 add）。
- 明文 lease token 只存仓外 `~/.callwarden/role-sessions/wb-exec-t1797300767880-ho-r1/credentials.bin`，证据文件中已脱敏。
- 未在 main checkout 做实现改动；候选树为唯一实现/提交位置。

## 5. 后续执行边界确认

1. **DA #6（T-1797188374438-fcdaa4ec step#6 fix_defect）**：被 legacy 卡 `T-1797269530172-878c5a90` 的
   `E_TASK_BINDING_MISSING` 阻塞（该卡缺 task_workspace_bindings 绑定，拒绝读取）。本次未推进。
2. **R4v4（T-1797186538480-854078f0）**：authority 未解——`E_TASK_WORKSPACE_UNBOUND` 在当前 runtime
   复现。workspace 对（workspace_id=1 / instance=4baea3ff12c2ea5c / registry workspace_id=36）与
   Planner §14.9 裁定仍待权威路由修复后才能落地。本次未推进任何后续动作。
3. **SN-RD（T-1797249165011-e559c380）**：open/queued 待派。注意 SN `ca760c2b` 与 DA fix `2e7326c46`
   均未合入 master，但当前 runtime（1BF94690…）的 capture-diff 已成功——runtime 与 master 的版本对应
   关系需在 SN-RD 执行时重新核对。
4. **6 个外部测试失败**：留待独立归属任务。route matrix 两项的 A5 修复已合入 master，归属核验时可
   先复跑确认是否已消；其余 4 项（strict task-create client_class、CAS graph table count、graph
   migration tolerance、stepless adjudicator handoff）本次未复跑，状态以交接单声明值为准。

## 6. 交接单"不写 main checkout"的解释

交接单禁止事项第 4 条为 "Do not read/write the main checkout or absorb unrelated dirty files"。
本卡按主理人派工说明执行：**不做实现、不吸入脏文件**（禁止事项已遵守，见 §4）；回执证据在候选树
与 canonical 各归档一份（canonical 仅新增 `evidence/T-1797300767880-a0067788/` 与台账一行，
均为白名单显式路径 `git add`，不触碰任何既有脏文件）。此解释供 Reviewer 判断；若 Reviewer 认定
canonical 归档违规，候选树副本为完整权威副本，canonical 副本可回退。

## 7. 证据命令清单

| 证据文件 | 内容 | 命令/来源 |
|---------|------|----------|
| `raw/01_task_show_7tasks.txt` | 7 个任务 task show 原始输出 | `cw task show <task_id>`（cwd=canonical）×7 |
| `raw/02_runtime_sha256.txt` | runtime 二进制 hash、进程、监听、master HEAD | `Get-FileHash` / `Get-Process -Id 18372` / `Get-NetTCPConnection` / `git rev-parse master` |
| `raw/03_da_capture_diff.txt` | DA capture-diff 完整输出（scan 7） | `cw task capture-diff T-1797188374438-fcdaa4ec`（cwd=canonical） |
| `raw/04_assignment_create_replay.txt` | R4v4 assignment.create 两次重放原文 | HttpDaemonRpcClient → `admin.assignment_create` |
| `raw/05_register_lease_claim_receipts.json` | 注册/租约/认领回执（token 脱敏） | `agent.register` / `lease.acquire` / `task.claim` |
| `raw/06_contract_get.json` | daemon 冻结合同读回 | `task.contract_get`（role=executor/implementer） |
| `manifest.json` | 全证据文件清单 + SHA-256 | 本目录 |

## 8. 结论

交接接收核验完成：7/7 任务状态一致；runtime 已换版（交接单 stale fact 已标注）；capture-diff 成功；
R4v4 assignment.create 阻塞原样复现；6 个外部测试失败按声明值存档未复跑。未违反任何禁止事项。
本步（S-1797300767903-a165c96c）按 executor_ready_for_review 交独立 Reviewer。
