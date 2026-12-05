# 独立评审报告 R2 — T-1795665512729-1da61188

- dispatch：reviewer r2（team clireg-reviewer-r1，2026-12-02）
- 复评性质：R1（evidence/T-1795665512729-1da61188/reviewer-verdict-r1.md，2026-12-01）的同版本复评 + 治理语义修复验证。逐条核对 R1 findings，无一条被抹除。
- 评审对象（唯一 diff 面）：commit `b663011460ea0833beeb42b1de27af26e082013a`（cli/main.py +11/-10）
- 任务合同：`TC-T-1795665512729-1da61188` rev=1 hash=`sha256:4e39640f9c9745fb077a01d4b9be129019f9d60e934d74362f48977687d4ed44`
- 角色合同：`rcl-T-1795665512729-1da61188-reviewer` rev=1 hash=`sha256:3e8debc9adca99d95e5e7cb25b53ff50e41fdf18a89a3f943dd353bcfef34f0b`（daemon `task next-action --json` 实时投影，与派工一致）
- 评审身份：`clireg-reviewer-r1` / `clireg-reviewer-r1-i1` / `sess-clireg-r1-c8e4c8074d8243c6` / `workbuddy-independent-reviewer-r1` / reviewer（全新注册，与 implementer 零重叠，无本任务 implementer 类 lease 历史）
- 盲审视图：`role_view.get` stage=blind，view_manifest_hash=`bec7db95733effb8348d4e26851382a7ca89490756ca9812157c2097c0fb97a3`
- snapshot：`collab publish` 实取 `74f35d24ac8b8efb`（generation 36，workspace_instance 4baea3ff12c2ea5c）
- lease：`L-a2aeb9719663acda`（reviewer，fencing=2），评审完成后已释放（released_at 1796169473.0）

## 结论：PASS（代码本体，无 🔴；治理闭环路径仍 fail-closed，见 F4 复验）

## R1 findings 复核（复评不丢上轮）

| R1 条目 | 本轮状态 |
| --- | --- |
| F1 🟡 台账 commit 指针失真（747ab9a 误标 new_in_master） | **仍未解决**：台账无 erratum 条目；本轮实测再次确认 747ab9a 仅在侧分支 preq/t7-orphan-archive，master 实现为 b663011（两者 cli/main.py diff 逐字节一致，孪生） |
| F2 💭 executor 证据目录缺失 | **仍未解决**：evidence/ 目录现有文件均为 R1 评审自产证据；executor 侧 commit/验收 manifest 未补 |
| F3 💭 时序说明（ddd5c3e 晚于 b663011 不构成缺口） | 仍准确，无需动作 |
| F4 🟡 0 步骤任务无 verdict/handoff 合法路径 | **仍未解决（本轮实测复现，见下）**；派工所称"治理侧已补 TC r1 合同"未改变 verdict 校验语义——TC/role contract hash 与 R1 所用完全相同（均 r1），daemon 源码 task_collab_verdict.rs:206-218 的 step 命中校验无 stepless 分支 |

## 覆盖矩阵

| 改动点 | 调用方 / 影响面 | 覆盖 | 缺口 |
| --- | --- | --- | --- |
| 删除客户端字符串匹配 registry 行（旧 1264-1267） | `_run_subcommand_mode()` 启动注册块 | b663011 diff 全量核读；HEAD 现状 sed 1250-1300 复核；`grep root_path==` 零残留 | 无 |
| `db.register_workspace` 直调（daemon 权威解析） | cli/main.py:1141-1150 → route_rpc("workspace.register", PROTECTED_MUTATION) | 源码核读：客户端仅传 name/client_view_root/description | daemon workspace.register 全分支（owner 冲突、remote 缺失等）超本卡 diff 面，未逐一审计 |
| 新增 `if not ws_id: raise RuntimeError` 守卫 | 启动块异常链 | 核读：RuntimeError 消息含 "workspace" → except 分支 → 友好输出 + sys.exit(2)，无静默失败 | 无 |
| daemon CR7 归一化 + find_adoptable_instance 收编（含 archived） | workspace.rs:745-800 / :922（HEAD 树内核读） | SELECT 无 status 过滤 → archived 行参与收编（active 仅作排序优先）；收编行 UPDATE status='active'；C10 archive_alias_rows 保持单一 active 不变式 | 运行时行为以源码树证据为准（未编译 b663011 时点二进制） |
| CR7 单元测试 | workspace.rs:5136-5228 | test_register_same_root_different_spelling_converges / test_register_self_heals_legacy_raw_root_row 在树 | CLI 侧启动注册块无自动化回归测试（💭） |
| 验收：workspace list 1193/1194 | canonical 根 + 干净 worktree（callwarden-worker/runs/clireg-r1-rev，HEAD=beef355）双实跑 | 两处均 `[1193] callwarden [active]`、`[1194]` 无 active 标记；worktree 只读命令走 skip_workspace_write 分支未新增注册行 | 修复前故障态（E_PRINCIPAL_WORKSPACE_FORBIDDEN）不可回滚复现，采纳提交信息 + daemon provenance |
| scope 无夹带 | `git show b663011 --stat` | 仅 cli/main.py 1 file +11/-10，全部围绕启动注册块 | 无 |
| HEAD 漂移 | `git diff b663011 HEAD -- cli/main.py` | 仅 4494 行区（_handle_task）一处 hunk；启动注册块零漂移 | 无 |

## Findings

- 🟡 **R2-F1（未解决，承接 R1-F1）** `cw_task_commit_ledger.json`（commits 2628ab1/b463184）：task 登记的 commit_id=747ab9a 且 status=new_in_master，实测 747ab9a 不在 master 血统；追溯链断裂。修好条件：追加 erratum 条目更正为 b663011 并标注孪生关系（不改写历史）。
- 🟡 **R2-F4（治理，阻塞闭环不阻塞代码结论）** 0 步骤任务 verdict/handoff 双入口 fail-closed，本轮实测错误原文：
  - `verdict.submit`（request-id `rev-verdict-T1795665512729-r2-20261202-a2`，blind_first_pass / overall=pass / snapshot 74f35d24ac8b8efb / view_manifest bec7db95…，step_id=null）：`E_VERDICT_STEP_MISMATCH: step_id 不属于目标 task`
  - `task.handoff`（reviewer_pass，request-id `rev-handoff-T1795665512729-r2-20261202-h1`，step_id=null）：`E_HANDOFF_STEP_REQUIRED: only reviewer_blocked task-level handoff may use null step_id`
  - 修好条件：daemon 为 stepless review 任务放行 task-level verdict（step_id=null 且 task_steps 为空）与同语义 reviewer_pass handoff；或为存量任务补建占位 review step。owner_route: planner（治理维护路径）。
- 💭 R2-N1：CLI 启动注册块无自动化回归测试锚定"不得字符串匹配 archived 行"，现靠 daemon CR7 单测 + 手工验收；建议后续补一条 CLI 侧回归。
- 💭 R2-N2：`--findings` 必须传裸 JSON 数组（包一层对象被拒："findings 必须是 JSON array"）；request_id 重放换参会报 E_REQUEST_ID_REUSE_MISMATCH——实测坑位留痕。

## 未覆盖路径

1. daemon `workspace.register` RPC 全分支（owner 冲突 / git_remote 缺失 / 双表同步）未逐一审计——超出本卡 diff 面。
2. b663011 时点 daemon 二进制未编译验证；以源码树证据为准，标"未验证运行时行为"。
3. 修复前故障态不可复现（现状已修复），采纳提交信息与 daemon provenance 作替代证据。
4. 其余同 root 历史行（917/930/982/986/990/1017/1064 等）收编状态未逐一核验，验收仅锚定 1193/1194。

## 声明

- 未 apply、未 close、未 supersede；未改任何生产代码；未动他人工作树与 git 历史（本人 worktree clireg-r1-rev 为派工授权的验证环境）。
- 治理写入：verdict 与 handoff 均被 daemon fail-closed 拒绝（错误原文见 R2-F4），**无 verdict ID / handoff 回执可引用**；publish snapshot_id=74f35d24ac8b8efb、lease acquire/release 回执真实有效。
- 按角色纪律"入口或回执缺失时保留实际结论"：专业结论 **PASS** 保留于本报告；治理缺口按派工 ID 回传主理人。
