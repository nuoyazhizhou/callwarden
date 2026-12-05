# 独立评审报告 reviewer-verdict-r1
- dispatch_id: DSP-REV-T1795513761767-R1-20261201
- task: T-1795513761767-d77a6c10（workspace_id=1，instance=4baea3ff12c2ea5c）
- step: S-1795513761791-d8eac554（assignment A-07ab1f8837345351e02eb264）
- 评审固定版本：e5ae0b9（Step1，卡 T-1795507699058-41d9fcbc）+ f595dac（方案② 重建，本卡）；snapshot_id=f595dac
- 合同：TC-T-1795513761767-d77a6c10 rev=1 sha256:2b1fb3c7…31a8a；角色合同 rcl-…-reviewer rev=1 sha256:12957928…b361（与实时投影逐字段一致）
- 评审身份：agent_id=callwarden-alm-reviewer-t1795513761767-r1，instance/session=sess/inst-reviewer-t1795513761767-r1-50w3vuke（全新注册，daemon 回执 status=registered）
- 评审日期：2026-12-01

## 结论

**PASS**（无 🔴 blocker；🟡×2 + 💭×3，全部列明，均不阻塞当前交付）

## 1. 治理预检回执

- L0：读文件/写文件/shell 均可用（PowerShell + Git Bash + Read/Write）。
- L1：CLI 通道（cw.py，--workspace C:/git_work/callwarden）。探针 `task next-action`：
  lifecycle=review / workflow=review_pending / current_role=reviewer / next_action=review_current_step /
  decision=READY / blocking_reasons=[]。合同与角色合同 hash 与派工一致。
  注：派工提到的 `governance-projection` 独立子命令在 cw.py 不存在（--help 21 类无此项），
  以 `task next-action --json` 投影作为权威投影，不影响判定。
- lease：L-26b4ee0f8f43b5a1，fencing_counter=1，token 仅内存持有。

## 2. 版本固定与血统核验（关键事实）

- `git merge-base --is-ancestor e5ae0b9 HEAD` rc=0、`f595dac HEAD` rc=0 → 两提交均在 master 血统（与派工一致）。
- **但 e5ae0b9 不是 f595dac 的祖先**（merge-base=f5401787，`--is-ancestor` rc=1）：两提交在 f5401787 分叉、
  各自演进后经 merge 合流；Step1 的 15s→ZERO 改动在 f595dac..HEAD 区间由重放提交 21a8e10
  （"重放 Step1——build_graph 等待移出全局状态锁（merge 后重应用）"）并入 master。
  因此 `git diff e5ae0b9~1..f595dac` 的树对树 diff 会混入两条血统的全部中间提交（会话准入、9496098 receipts 等）；
  本评审按派工指示**逐提交 git show 精确限定** diff 面：e5ae0b9（5 文件 +520/-10）+ f595dac（fs_handlers.rs +162/-32）。
- f595dac 树上的 handle_build_graph_async 是方案②修复版；e5ae0b9 树上是 Step1 原始版
  （begin 先于 db 检查、finish 无回执回调，commit message 明示三处 badpath"留给在途卡 T-1795513761767 修复"）。
  整改链自洽：本卡（f595dac）修复的正是父卡 9496098 把 finish 移入 and_then 闭包后 open 失败不执行闭包体的泄漏。
- HEAD 漂移：f595dac..HEAD 有 28 个提交触及四个评审文件（head-drift-log.txt）。HEAD 实测
  handle_build_graph_async：db 检查+open 仍在 begin 之前（行 ~2849-2856）、E5 哨兵/统一回执/spawn 失败出口
  完整存活、rx.recv_timeout(Duration::ZERO)（Step1）、另有后续卡新增的 memory gate（begin 前，T8/REQ-RG-05）。
  **本卡修复语义在 HEAD 完整存活，结论对 HEAD 适用。**

## 3. 方案②正确性核验（核心，逐出口）

f595dac:rust_ext/src/daemon/fs_handlers.rs `handle_build_graph_async`（行 1617-1810）：

| # | 出口 | 单飞 | build_seq | 回执 | 依据 |
|---|------|------|-----------|------|------|
| 1 | codegraph_db 未配置 | 不占（begin 前） | 不耗 | 无需（无可审计构建） | 行 1675-1677，先于 1680 begin |
| 2 | open_codegraph_write 失败 | 不占（begin 前） | 不耗 | 无需 | 行 1678 先于 begin；**本卡 blocker 修复点** |
| 3 | build_too_large | 不占（begin 前） | 不耗 | 无需 | 行 1658-1667 |
| 4 | begin 冲突 build_in_progress | 不新增 | 不耗 | 无需 | 行 1680-1692 |
| 5 | 后台 workspace 行映射失败（E5） | finish 释放 ✓ | 注入 lastBuild | **0 回执 + 注释**（E4 降级口径，planner 并入项 a 授权） | 行 1712-1725 |
| 6 | spawn 失败 | finish 释放 ✓ | 注入 lastBuild | 尽力补写（重新 open + 映射，失败则 0 回执，注释声明） | 行 1759-1786 |
| 7 | run_build_graph Err | finish 释放 ✓ | 注入 | 1 条 ok=false 回执（SAVEPOINT 原子） | 行 1728-1747 |
| 8 | 成功 | finish 释放 ✓ | 注入 | 1 条 ok=true 回执 | 同上 |
| 9 | 审计写失败 | finish 已释放（先 remove 后回调） | — | fail-closed E_WRITE_AUDIT_UNAVAILABLE，不伪造成功（E7） | build_flight.rs 行 110-131 + fs_handlers 行 1748-1755 |
| 10 | 15s→accepted 超时转后台（f595dac）/ 零超时（HEAD） | 后台持单飞直至 finish | 注入 | 后台真正跑完时落（U-02） | 行 1789-1810 |

- 单飞原语（build_flight.rs）：begin 仅在成功登记时耗 seq（行 88）；finish 先 remove（唯一释放点）→
  注入 build_seq/completed_at → 发布 lastBuild → 仅在真实移除时触发回执回调（E6 幂等）→ 回调 Err 上抛（fail-closed）；
  回调执行时不持任何锁（last 锁已释放）→ 无死锁面。7 个原语单测全绿。
- AC-02 对照（父卡 .design/receipts-audit-T-1795466935294-3433ca6c/ac-map.md 行 15）：AC-02 明文
  "审计库物理不可用的出口降级为 0 回执 + 源码注释说明…方案②下该类失败发生在 begin 前、无可审计构建，天然适用"
  ——出口 1/2/3/5/6 与偏差口径逐条吻合。
- 并入项 a：E5 分支 finish 仍调用 + 跳过审计回执 + 降级口径注释 ✓（行 1708-1712）。
- 并入项 b：同步版 handle_build_graph 保留，行 1172-1174 注明保留理由（CLI 直连/测试复用）与清理条件
  （"若后续版本仍无调用方，随 build_graph 面整体重构一并删除"）；git grep 实测 f595dac 与 HEAD 均零调用方。
- 图证据：`cw.py callers handle_build_graph_async` → 唯一调用方
  rust_ext/src/daemon/snapshot_state.rs handle_convergence_rpc（跨文件），与人工读码一致；
  snapshot_state.rs 路由（f595dac 行 3540-3550）传入 build_flights Arc。

## 4. Step1（e5ae0b9）并发风险核验

- Duration::ZERO 非阻塞探测消除 15s 持锁队头阻塞；badpath 出口显式声明留给本卡（已闭环）。
- build_flight.rs Map 锁粒度：std Mutex<HashMap>，临界区仅 get/insert/remove，无 await、无嵌套锁
  （inner 与 last 两把锁不重叠持有）；finish 的 DB 写回调在锁外执行 → 无死锁/长持锁。
- dispatch.rs 仅加 build_flights 字段与装配（+17）；snapshot_state.rs 路由切换 + 安全取证#5
  resolve_instance_workspace_id 覆写（与本卡无耦合，registry 命中回落 capture/ws- 约定，授权面不放大）；
  http_server.rs 仅测试构造补字段（+2）。未发现新竞态：begin→spawn→finish 窗口内并发请求正确收到
  build_in_progress（瞬时，语义正确）。

## 5. 测试真实性

- 行为级断言质量高：test_async_open_failure_no_flight_leak 用"同名文件占位父目录"使 create_dir_all
  真实失败（注释并解释了为何不能用"父目录不存在"——initialize_or_migrate 会自动补建），断言
  codegraph_schema_init_failed 结构化错误 + is_running=false + last 为 none + begin 冲突语义仍可触发（可再次构建）；
  test_async_db_unconfigured_no_flight_leak 同构。原语测试覆盖幂等（重复 finish 只 1 回执）、
  无 begin 的 ghost finish 不触发回执（E6）、审计失败上抛（fail-closed）、progress/last 未知 workspace。
- 独立重跑（canonical 根，HEAD=84fc7a1）：build_flight 7/7、test_async 3/3、build_receipt 4/4，
  全绿（test-output-r1.txt）。

## 6. 覆盖矩阵

| 改动点 | 调用方 | 测试覆盖 | 缺口 |
|---|---|---|---|
| open/db 未配置前置（begin 前） | snapshot_state handle_convergence_rpc（唯一） | test_async_open_failure/db_unconfigured ✓ | 无 |
| begin/finish 单飞原语 | fs_handlers 后台闭包 + spawn 失败出口 | build_flight 7 测试 ✓ | 锁持有时长无专项断言（静态核验） |
| E5 映射失败（后台） | 后台闭包 | ✗ 无专项单测（行 1712-1725） | 难注入：需破坏 workspaces 表；原语 finish+注释已覆盖降级语义 |
| spawn 失败出口 | dispatch 线程 | ✗ 无专项单测 | thread spawn 失败难注入；人工核读 ✓ |
| run_build_graph 失败/成功回执 | 后台闭包 | build_receipt 4 测试 + build_flight 幂等 ✓ | 端到端 timeout→后台收敛集成路径未在本轮重跑 |
| 审计失败 fail-closed | finish 回调 | finish_propagates_audit_error + test_build_receipt_audit_failure_no_partial ✓ | 无 |
| ZERO 等待移出锁 | http_server dispatch | ✗ 无锁持有时长断言 | HEAD 行为实测（recv_timeout(ZERO)）；<2s 验收线无自动化 |
| 15s 等待（f595dac 树） | 同上 | — | 属 Step1 卡范围，master 已由 21a8e10 修复 |

## 7. Findings（全量）

- 🟡 [governance/owner_route=executor] **台账 0 登记 + evidence 目录缺失**（cw_task_commit_ledger.json
  实测 T-1795513761767 匹配 0 条；评审前无本卡 evidence 目录）。执行链可信度判定：**可信**——
  f595dac commit message 内嵌精确 task_id、diff 内容与本卡方案②/E5/并入项逐项对应、测试声明与实测一致；
  缺的是 VCS provenance 流程收尾而非实现。修好条件：按 role-protocol §7 顺序把 f595dac 以
  {task_id, commit_id, status, scope, note} 追加进 cw_task_commit_ledger.json 并单独提交；
  e5ae0b9 归 T-1795507699058-41d9fcbc 卡登记。本卡 evidence 目录由评审侧补建（本清单）。
- 🟡 [adjacent_defect/introduced_by_change=true/owner_route=executor] **后台闭包无 panic 防护 →
  panic 单飞泄漏**（fs_handlers.rs 后台闭包 f595dac 行 1702-1758、HEAD 行 ~2839 同样无 catch_unwind）：
  run_build_graph/ensure_workspace_row_by_root 一旦 panic，线程 unwind 先于 flights_bg.finish，
  单飞登记永不释放（与所修 blocker 同类影响：该 workspace 永久 build_in_progress 直至重启）。
  触发前提是构建路径存在潜在 panic bug，故不阻塞。修好条件：闭包体包 catch_unwind(AssertUnwindSafe)，
  panic 分支 finish(ok=false) + tx.send(Err)，加 panic 注入测试证明 finish 被调用。
- 💭 [adjacent_defect/introduced_by_change=false] f595dac 树上 15s 等待仍持全局锁（行 1789
  build_wait_bound() 且 dispatch 于 app.state.lock() 内执行）——属 Step1 卡 T-1795507699058 范围，
  master 经 21a8e10 重放已修复（HEAD 实测 Duration::ZERO）。留档，无需本卡动作。
- 💭 [in_scope] spawn 失败出口 `let _ = flights.finish(...)`（行 1763）吞掉回执补写失败的 Err 且无日志
  痕迹；E4 口径（0 回执 + 注释说明）已满足，原始错误照常返回调用方，不属静默丢失。建议补一行
  journal/日志便于事后对账。
- 💭 [in_scope] 测试夹具 blocker 路径未带原子序号（行 4469-4473 用 pid+秒；commit message 声称
  "夹具加原子序号防并行同秒撞名"仅落实在夹具 root 的 FIXTURE_SEQ 上）。同进程内 blocker 唯一使用者，
  撞名窗口极低，nit。

## 8. 未覆盖路径（明确列出）

1. E5 workspace 行映射失败（后台）与 spawn 失败两出口无行为级单测（人工核读 + 原语级测试间接覆盖）。
2. timeout→后台完成→dry_run 收敛→回执落库 的端到端集成路径未在本轮重跑（父卡 receipts 4 测试在
   HEAD 全绿覆盖落库语义；CALLWARDEN_BUILD_WAIT_MS=0 集成采集属父卡 step 证据）。
3. Windows named-pipe / HTTP 层并发 build_in_progress 行为（测试为函数级直调，未覆盖传输层并发）。
4. 锁持有时长（<2s 验收线）无自动化断言。
5. Python 工具层 dry_run 轮询收敛逻辑（e5ae0b9 提交注明未纳入本 diff 面）。
6. 调用图 `impact handle_build_graph_async` 未命中（符号未被图索引），替代证据：callers 唯一调用方 +
   人工上溯（snapshot_state 路由 → http_server dispatch 三路径）。

## 9. 台账/治理动作留痕

- 只读预检、lease acquire（L-26b4ee0f8f43b5a1 / fencing=1）、verdict 提交、handoff 提交、lease release
  的 request_id 与事件 id 见 verdict/handoff 回执（命令原文存 dispatch 回传）。
- 本目录清单 sha256 见 reviewer-view-manifest-r1.txt；manifest 自身 sha256 作 --view-manifest-hash。
- 评审声明：未 apply/close/supersede；未改任何源码；未动他人 WIP（工作树中 AGENTS.md 等既有修改未触碰）；
  结论基于固定版本 e5ae0b9+f595dac，未因 HEAD 漂移弱化（漂移核验反而强化：修复语义在 HEAD 存活）。
