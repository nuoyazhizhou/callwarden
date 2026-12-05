# 独立评审报告 R3 — T-1795665512729-1da61188

- dispatch：reviewer r3（独立评审官柯明察，全新身份，2026-12-02）
- 复评性质：R2（evidence/T-1795665512729-1da61188/reviewer-verdict-r2.md）的同版本复评 + 治理修复验证 + **stepless verdict 放行路径实战首验**。逐条核对 R1/R2 findings，无一条被抹除。
- 评审对象（唯一 diff 面）：commit `b663011460ea0833beeb42b1de27af26e082013a`（cli/main.py +11/-10，master 血统）
- 任务合同：`TC-T-1795665512729-1da61188` rev=1 hash=`sha256:4e39640f9c9745fb077a01d4b9be129019f9d60e934d74362f48977687d4ed44`
- 角色合同：`rcl-T-1795665512729-1da61188-reviewer` rev=1 hash=`sha256:3e8debc9adca99d95e5e7cb25b53ff50e41fdf18a89a3f943dd353bcfef34f0b`（daemon `task next-action --json` 实时投影）
- 评审身份：`clireg-reviewer-r3` / `clireg-reviewer-r3-i1` / `sess-clireg-r3-b7e4d2a91c5f4806` / `workbuddy-independent-reviewer-r3` / reviewer（daemon agent.register 全新注册回执实存，与 implementer/R1/R2 零重叠）
- 盲审视图：`get_role_view` stage=blind，view_manifest_hash=`bec7db95733effb8348d4e26851382a7ca89490756ca9812157c2097c0fb97a3`（与 R1/R2 一致，合同未漂移）
- snapshot：`collab publish` 实取 `b1e76e02e88d97c9`（workspace_instance 4baea3ff12c2ea5c）
- lease：`L-488909ae67c7de62`（reviewer，fencing=3），评审完成后已释放（released_at 1796190065.0，回执实存）
- daemon：pid=4528，daemon_binary_sha256=`4cebfa78a1d5ed6715e90f0c4f953521ebd1d68c5b29ac2af1c840a173247d7f`（manifest 实读，与派工给定一致）

## 结论：PASS（代码本体无 🔴；stepless verdict+handoff 实战提交成功；1 项相邻治理缺口如实留痕交主理人）

## R1/R2 findings 复核（复评不丢上轮）

| 上轮条目 | 本轮状态 |
| --- | --- |
| F1 🟡 台账 commit 指针失真（2628ab1/b463184 登记 747ab9a 为 new_in_master） | **仍未解决**：cw_task_commit_ledger.json 实读，该 task 条目 commit_id 仍为 747ab9a、无 b663011/erratum；孪生事实三轮重证（git diff b663011 747ab9a -- cli/main.py = 0 字节；747ab9a 仅在 preq/t7-orphan-archive）。owner_route: planner |
| F2 💭 executor 证据缺失 | **仍未解决**：evidence/ 目录 8 个文件均为 R1/R2 评审自产证据，executor 验收 manifest 未补。owner_route: executor/planner |
| F3 💭 时序说明（ddd5c3e 晚于 b663011 不构成缺口） | 仍准确，无需动作 |
| F4 🟡 stepless verdict/handoff 路径缺失 | **已核销（本轮实战验证）**：治理修复 b59cac6（verdict.submit stepless 双臂）+ 3863334（handoff reviewer_pass stepless）+ 3ca07c9（adjudicator outcome stepless）已在运行 daemon 中（sha256 4cebfa78… 实测）。stepless verdict 提交成功：**verdict_id=V-a9fad80eea34d9a91eb52513（event_id=1028，task-level step_id=null，replayed=false）**；stepless reviewer_pass handoff 成功：**event_id=20316，assignment_id=A-b5a71856cb33595efe274e12 → adjudicator（step_id=None，queued）** |
| R2-N1 💭 CLI 启动注册块无自动化回归测试 | 仍未解决（不阻塞），现靠 daemon CR7 单测 + 三轮手工验收实跑 |

## 版本核验

- HEAD=`f17c628`（≥ af30621）；`git merge-base --is-ancestor b663011 HEAD` 通过（master 血统保持）
- `git diff b663011 HEAD -- cli/main.py` hunks 全部位于 normalize_structured_handoff(3607/3632)/contract-show(4494)/contract-revise 预检(6343-6605)/migrate help(8860-8972)/collab(15230-15349)/governance gate(15988-16134)；**启动注册块(1255-1300)零 hunk，语义零漂移**
- 抽查1：HEAD cli/main.py:1255-1300 实读——`ws_id = db.register_workspace(ws_name, workspace_root)` 直调 + `if not ws_id: raise RuntimeError` 守卫 + set_active，异常链完整，无静默失败；与 b663011 语义一致
- 抽查2：`grep -c "root_path==" cli/main.py` = 0（无字符串匹配残留）

## 验收复现（第三次独立实跑，只读）

干净 worktree `C:/git_work/callwarden-worker/runs/clireg-r3-rev` @ f17c628，`cw workspace list`：
- `[1193] callwarden [active] Path: c:/git_work/callwarden` ✓
- `[1194] callwarden（无 active 标记）Path: c:/git_work/callwarden` ✓
- worktree 根未产生新注册行（clireg-r3-rev 计数=0，skip_workspace_write 生效）
- canonical 根同口径复核一致
- worktree 用后已清理（git worktree remove，实测 worktree list 无残留）

## stepless verdict 路径实战结论（核心使命）

| 入口 | 结果 | 回执 |
| --- | --- | --- |
| verdict.submit（step_id=null task-level） | ✅ 成功 | verdict_id=V-a9fad80eea34d9a91eb52513，event_id=1028，submitted_at=1796189957.0，replayed=false |
| task.handoff（reviewer_pass → adjudicator，step_id=null） | ✅ 成功 | event_id=20316，assignment_id=A-b5a71856cb33595efe274e12（adjudicator，step_id=None，queued），completed_assignment_ids 含评审 assignment |
| lease acquire/release（reviewer，fencing=3） | ✅ 成功 | L-488909ae67c7de62；released_at=1796190065.0 |

**治理死锁终局验证成立**：R1/R2 的 fail-closed（E_VERDICT_STEP_MISMATCH / E_HANDOFF_STEP_REQUIRED）已消除，task-level PASS verdict 与 reviewer_pass handoff 均通过 daemon 事务内权威校验（verdict provenance/identity/workspace 一致性）并持久化，durable assignment 已路由 adjudicator。

### ⚠️ 相邻治理缺口（R3-N2，不阻塞本卡交付，owner_route: planner）

**next_action 投影评估器未同步 stepless 放行**：lease 释放后 `task next-action` 投影 `governance_blocked / BLOCKED / UNVERIFIED`（"verdict 无法按持久化 normalization 规则验证"）。根因定位（源码实读）：`rust_ext/src/daemon/task_loop/next_action.rs:1455-1462` `review_verdict_provenance_ok` 终判 `Ok(!step_id.trim().is_empty() && step_exists == 1)`——stepless verdict（step_id=""）被拒。上游三修复（b59cac6/3863334/3ca07c9）均未触及 task_loop/next_action.rs（该文件最后改动为 7971fdb supersede 相关），即这是 stepless 放行的**第四个入口点**（verdict.submit / handoff reviewer_pass / handoff adjudicator 三入口已修，next_action 评估器遗漏）。影响：adjudicator 依投影派工会被误导（durable assignment 队列本身正确显示 queued adjudicator assignment）。修好条件：review_verdict_provenance_ok 对 task_steps 为空的任务放行空 step_id（事务内 COUNT(*) 权威判定，与非空 step_id 拒绝的防伪造语义对齐）。

## Findings（verdict ledger 所录 findings 摘要 + 本报告补充）

- 🟡 **R3-F1（承接 R1/R2-F1，未解决）** cw_task_commit_ledger.json 台账指针失真——修好条件：追加 erratum 条目更正为 b663011 并标注孪生关系（不改写历史）；owner_route: planner
- 💭 **R3-N1（承接 R1-F2/R2，未解决）** executor 验收 manifest 未入库；owner_route: executor/planner
- 💭 **R3-N2（本轮新发现，相邻治理缺口）** next_action 评估器 review_verdict_provenance_ok 缺 stepless 臂（见上）；owner_route: planner（REQ-GOV-STEPLESS-VERDICT 家族）
- 💭 **R3-N3（承接 R2-N1，未解决）** CLI 启动注册块无自动化回归测试

## 未覆盖路径

1. daemon `workspace.register` RPC 全分支（owner 冲突/git_remote 缺失/双表同步）——超本卡 diff 面，未逐一审计。
2. b663011 时点 daemon 二进制未编译验证；以源码树 + 运行时 daemon 证据为准。
3. 其余同 root 历史行（917/930/982/986/990/1017/1064 等）收编状态未逐一核验，验收仅锚定 1193/1194。
4. adjudicator 收口全链路（accepted/returned 两臂）未实测——超出 reviewer 职权，assignment 已入队待 adjudicator。

## 声明

- 未 apply、未 close、未 supersede；未改任何生产文件；未动他人工作树与 git 历史（验证 worktree 为派工授权的只读验证环境，用后已清理）。
- 治理写入全部为本人身份的真实 daemon 回执：verdict（V-a9fad80eea34d9a91eb52513/event 1028）、handoff（event 20316/assignment A-b5a71856cb33595efe274e12）、lease acquire/release（L-488909ae67c7de62）、publish snapshot（b1e76e02e88d97c9）、agent.register（clireg-reviewer-r3 全新身份）。
- 证据文件：evidence/T-1795665512729-1da61188/reviewer-verdict-r3-evidence.json，sha256=5504936bb4810001675ee2f61ef2f5bd7e953126b9bb49f47fd9128f83843a98。
