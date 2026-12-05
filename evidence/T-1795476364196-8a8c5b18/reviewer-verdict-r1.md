# Reviewer Verdict R1 — T-1795476364196-8a8c5b18

- dispatch_id: DSP-REV-T1795476364196-R1-20261201
- reviewer: callwarden-alm-reviewer-t1795476364196-r1 (inst-reviewer-t1795476364196-r1-0c875366 / sess-reviewer-t1795476364196-r1-6c8df79a, hunyuan-hy)
- 评审日期: 2026-12-01
- 任务: pytest 基线修复（第二轮）：当前 HEAD 69 失败 8 族逐族收敛
- 基线: 2026-11-23 全量 pytest（HEAD f540178 + 在途），69 failed + ~20 error，8 族
- 结论: **PASS**（无 🔴 blocker；🟡/💭 全列）

## 0. 版本固定与治理预检

- next-action 投影（评审时）: lifecycle=review, workflow=review_pending, READY/REVIEW, required_role=reviewer, blocking_reasons=[]
- task_contract: TC-T-1795476364196-8a8c5b18 rev1 sha256:79f4abbe…e7351（与派工一致）
- reviewer role_contract: rcl-…-reviewer rev1 sha256:3e8debc9…34f0b（与派工一致）
- review_input_snapshot（投影）: snapshot_id=37076736ac967564, evidence_path=outputs/audit/pytest_full_round6_20261124.log
- 评审版本（考证出的修复提交集）: cbe13e5 + 3fc3687 + d096e8f（带本卡 id）∪ 1cca6aa（族2 源码修复，归属他卡"语义夹带"）∪ 3f56282（wip 提交，吸收族7/族8/cli02/b_p7b/conftest/task_verdict_mcp 等大量改动）∪ 72488f7 前后 cli_tree 冻结面
- 当前 HEAD: 3788febbd2beed5055847ef7e98066527ea8d880（复跑基线）
- lease: L-f7d7da05bbe7fa23（fencing=1）

## 1. 提交集考证

grep "T-1795476364196" 全历史仅 3 提交：

| commit | 内容 | 归属 |
|---|---|---|
| cbe13e5 11-25 13:50 | 族2 测试对齐：register 键集 +git_main_root；status 拒绝码→E_PRINCIPAL_WORKSPACE_REQUIRED | 本卡 |
| 3fc3687 11-25 14:01 | 族6 CLI-004 authority failure 拒绝码候选扩充（不放宽、仍要求抛异常） | 本卡 |
| d096e8f 11-26 00:56 | 族8 journal CLI 翻译键 + install.py _is_package_installed 改 find_spec（install --check 超时） | 本卡 |

其余修复改动考证：

- **族2 源码修复**（SnapshotDaemonState.resolve_instance_workspace_id 覆写，registry `daemon_workspaces` 优先，未命中回落 capture/ws- 约定，仍过 dispatch principal.workspace_allowed）→ 落在 `1cca6aa`（11-24），commit 归属 **T-1795466935294-3433ca6c**（build_flight 异步卡），提交说明自认"语义夹带不可剔除"。源码在 master，功能归属本卡 family12 报告，provenance 混杂（🟡）。
- **族7 test_rust_cli_diff _find_daemon_binary 复用 _w3_harness（mtime 最新）+ python/rust 退出码契约差登记**、**族8 tools_task.py 4 处中文→i18n keys**、**族8补 cli02/cli_02 拒绝码**、**test_b_p7b_integration WAL 快照/readonly 修复**、**conftest/query_file mTLS 对齐**、**test_i18n_cleanup_c5 扫描收敛**、**语言钉住（task_verdict_mcp/task_create_subtask_steps）** → 全部并入 `3f56282`（11-26 "wip: 保全主仓工作树在途工作"，无 task id）。
- **cli_tree manifest 重新冻结**（docs/testing/manifests/cli/cli_tree.json）：窗口内该文件无本卡后提交（最近为 72488f7 11-23）；冻结动作与当前测试通过状态一致（12/12 passed），提交溯源未验证。

## 2. 断言弱化检查

- 3f56282 中 pytest.skip 变更均为既有环境守卫（"隔离 HTTPS daemon 不可用"）的缩进搬移，-/+ 同数，无新增 skip/xfail。
- cbe13e5/3fc3687 为错误码候选集合**扩充**并保留原集合（commit 说明与 diff 一致），不放宽。
- d096e8f 为翻译键补齐与 find_spec 改写，无断言删除。
- 结论：未发现跳过/弱化断言违例。

## 3. 留痕真实性（outputs/audit/，untracked 本机文件）

| 文件 | 时间 | 内容 |
|---|---|---|
| pytest_full_round2_20261124.log | 11-24 11:21 | 全量（78F+38E 起点） |
| pytest_round3_targeted_20261124.log | 11-24 12:24 | 29 失败文件定向复跑（残余 6F+6E 均他人异步重构） |
| pytest_full_round3_20261124.log | 11-24 14:00 | 7F+41E |
| pytest_full_round4_20261124.log | 11-24 16:22 | 7F+6E |
| pytest_full_round5_20261124.log | 11-24 20:34 | 46% 卡死中止（daemon 选取踩坑，报告有根因与处置） |
| pytest_full_round6_20261124.log | 11-25 15:19 | 最终：4F+6E，全部归因他人 build_graph 异步重构（6）+ 资源竞争 flake（2，定向复跑全绿） |
| pytest_round2_family12_20261124.md | 11-25 17:30 | 8 族修法/前后对照/根因完整报告 |

- round6 日志 sha256 = 11b71bf0f6a5ea4bb60abd5a889bdcd158108933e6650b97f9291bb86f3fabc，与 fix_defect/verify 步骤补报声称值（11B71BF0…F3FABC）**一致**。
- fix_defect(step#9, T-1795587881998-4d819b48) 与 verify(step#8, S-1795476364202-8ae6463c) 于 11-25 daemon 恢复后补报（req-8cdb76a891c1 / req-665227e58a54）；后者与投影 assignment.source_request_id **一致**。fix_defect 源 verdict 内容因 CLI 无事件查询入口**未验证**（仅核到补报 provenance 与证据 hash）。
- outputs/audit 未入 git（untracked），证据仅存本机（💭，已由本 manifest 固化关键 hash）。

## 4. 8 族对照表（声称修法 vs 实际 diff vs 当前 HEAD 复跑）

| 族 | 原报 | 声称修法 | 实际考证 | 当前 HEAD(3788feb) 复跑 | 判定 |
|---|---|---|---|---|---|
| 1 get_db ×19 | 测试 patch 目标对齐 _route | 「无需改动，在途修改已收敛」 | 该族文件窗口内无本卡 diff | 4 文件 70 passed（本机复跑 2026-12-01） | ✅ 当前 HEAD 已收敛（归因：工作树/后继在途修改，非本卡冒领） |
| 2 workspace 隔离 ×~20 | 源码修复（registry 解析覆写）+ 测试 stale 对齐 | 源码+测试 | 源码在 1cca6aa（他卡夹带）；测试 cbe13e5（本卡）+ snapshot/write 于 3f56282 | 3 文件 40 passed | ✅ 修复存在且生效；provenance 混杂 🟡 |
| 3 release_acceptance ×7 | 随族2 daemon 重建自动转绿 | 无改动 | 与族2 同一二进制 | 19 passed / 1 skipped（既有平台守卫） | ✅ |
| 4 cascade_close ×4 | 自动收敛 | 无改动 | 无 diff | 24 passed（含族5 合跑） | ✅ |
| 5 srv_019 ×4 | 自动收敛 | 无改动 | 无 diff | 同上 | ✅ |
| 6 CLI 路由 ×7 | 测试错误码候选扩充（对齐 principal 门禁前置） | 测试 | 3fc3687（本卡）；cli02/cli_02 补充在 3f56282 | 7 文件 72 passed / 1 skipped | ✅ |
| 7 环境/flaky ×5 | harness daemon 选取修复 + rc 契约差登记 | 测试 | 3f56282（无 task id） | rust_cli_diff 2 F（后继 spawn fail-closed 漂移，见 finding A2）；t5_llm 1 F（LLM HTTP 0.00，环境）；rust_storage_service passed | ⚠️ 本卡窗口已收敛；现存 3F 均非本卡遗留 |
| 8 其他契约 ×12 | tools_task 中文→i18n（源码）+ cli02/cli_tree 补齐 | 源码+测试 | d096e8f（本卡）+ 3f56282 + cli_tree 冻结 | abi/b3/c14_c15/c4/i18n_keys/placeholder/install_hooks/legacy_237/http_compat/cli02/cli_02 全绿；唯一失败 mcp_i18n[server/mcp_server.py] 为后继卡 ae78373（11-26）引入的相邻缺陷（finding A1） | ✅ |

复跑命令（2026-12-01，C:\Python314，CW_DAEMON_BIN=release 二进制显式指定，-p no:cacheprovider）逐批留痕于本文件 §4 表与回传消息；全量 pytest 未复跑（历史耗时 65–100 分钟超 40 分钟预算），按派工以「8 族定向 + 抽样」代替并如实声明。

## 5. Findings

- 🟡 F1 [governance, owner_route=executor] 台账 0 登记：cw_task_commit_ledger.json 对本卡零命中，10 步全部 done 但无任何 {task_id, commit_id, status} 条目。证据：grep 计数 0；git log --grep 仅 3 提交。修好条件：按协议 §7 顺序补登记本卡修复提交集（至少 cbe13e5/3fc3687/d096e8f 三条，1cca6aa/3f56282 的夹带份额在 note 中注明），并单独提交台账。不阻断本次交付（工作与留痕可独立考证）。
- 🟡 F2 [governance, owner_route=planner] 提交 provenance 混杂：族2 源码修复落在 1cca6aa（归属 T-1795466935294-3433ca6c，"语义夹带不可剔除"）；族7/族8/cli02/b_p7b/conftest/语言钉住等大量修复并入无 task 标记的 wip 提交 3f56282。考证依赖 family12 报告交叉定位，跨卡审计成本高。修好条件：后续卡片统一"每步提交 message 内嵌 task_id + 台账登记"；对本卡，建议主理人在台账补登记时注明 1cca6aa/3f56282 的归属份额。
- 💭 A1 [adjacent_defect, introduced_by_change=false, owner_route=executor(后继卡), blocking=false] server/mcp_server.py:127 运行时中文字面量 "spawn 未就绪且无存活的权威 daemon"（error 参数传给 t()），复现：pytest tests/test_mcp_i18n_messages.py::test_converted_module_has_no_runtime_chinese_literals[server/mcp_server.py] 失败。引入提交 ae78373（11-26，根修卡 T-1795507699058-41d9fcbc Step3）——与本卡族8修复同类违规，非本卡引入。最小修复：改用 mcp.messages.* key 并同步 zh_CN/en_US。
- 💭 A2 [adjacent_defect, introduced_by_change=false, owner_route=executor(后继卡), blocking=false] python 薄壳无 daemon fail-closed 错误码漂移：现返回 E_HTTP_DAEMON_UNAVAILABLE（spawn_http_daemon 无法从权威 manifest 解析 bind 拒绝无参启动），test_rust_cli_diff::test_task_read/audit_rust_authoritative_and_python_boundary 仍断言 E_HTTP_MANIFEST_MISSING → 2F。引入窗口：11-28/29 spawn fail-closed 后继改动。最小修复：测试断言对齐新 fail-closed 契约或 daemon 恢复原码（需归属卡裁决），保留严格性不放宽。
- 💭 A3 [adjacent_defect, blocking=false] 族7 t5_llm 依赖外部 LLM HTTP（当前 0.00 < 0.8），环境归因与本卡判定一致，维持"环境依赖"登记。
- 💭 A4 [info] outputs/audit/ 全部留痕为 untracked 本机文件，不入库即存在单机丢失风险；关键 round6 log sha256 已在本 manifest 固化。

## 6. 覆盖矩阵

| 改动点 | 调用方/下游 | 覆盖 | 缺口 |
|---|---|---|---|
| snapshot_state.resolve_instance_workspace_id 覆写 | dispatch principal 门禁 → workspace.status/activate/snapshot.* | 3 个 workspace HTTP 测试文件 40 passed；release_acceptance 19p/1s | registry 未命中回落分支无定向测试证据（未验证）；Rust 单测未跑（未验证） |
| cbe13e5/3fc3687/3f56282 测试对齐 | CLI/RPC 调用链 | 族2/6/8 定向全绿 | — |
| d096e8f install find_spec + i18n keys | cw install --check、journal CLI | test_i18n_* / install 相关抽样全绿 | install --check 全量满负载场景未复现验证 |
| test_rust_cli_diff harness/rc 契约 | rust vs python CLI diff | 本卡窗口全绿（报告）；当前 2F 为后继漂移（A2） | — |
| cli_tree 冻结 | inventory 测试 | 12/12 passed（抽样） | 冻结提交溯源未验证 |

## 7. 未覆盖路径

1. 全量 pytest 回归未在本轮复跑（预算限制），以 8 族定向 + 代表性抽样代替；round6（11-25）为本卡最终全量留痕。
2. fix_defect step#9 的源 verdict/finding 内容：CLI 无事件查询入口，未验证；仅核验补报 provenance 与 round6 证据 hash 一致。
3. Rust 侧测试（snapshot_state 覆写、workspace registry 解析）未独立复跑。
4. cli_tree.json 重新冻结的提交溯源未验证（窗口内无本卡提交触及该文件，但当前测试通过）。
5. 族1/3/4/5「自动收敛」归因依赖 family12 报告与修前复跑留痕，本卡之前的因果链未逐 nodeid 复算。
