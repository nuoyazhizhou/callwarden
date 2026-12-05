# 独立评审报告 R1 — T-1795665512729-1da61188

- dispatch_id: DSP-REV-T1795665512729-R1-20261201
- 评审对象（唯一 diff 面）：commit `b663011460ea0833beeb42b1de27af26e082013a`（cli/main.py +11/-10，2026-11-28 15:08 +0800）
- 任务合同：`TC-T-1795665512729-1da61188` rev=1 hash=`sha256:4e39640f9c9745fb077a01d4b9be129019f9d60e934d74362f48977687d4ed44`
- 角色合同：`rcl-T-1795665512729-1da61188-reviewer` rev=1 hash=`sha256:3e8debc9adca99d95e5e7cb25b53ff50e41fdf18a89a3f943dd353bcfef34f0b`（取自 `task next-action --json` 实时投影）
- 评审身份：`callwarden-alm-reviewer-t1795665512729-r1` / `inst-reviewer-t1795665512729-r1-w4q9x2` / `sess-reviewer-t1795665512729-r1-m8v3k7` / hunyuan-hy / reviewer（全新注册，与 implementer 零重叠）
- snapshot：投影为 null，按派工约定以评审代码版本派生：`git-b663011460ea0833beeb42b1de27af26e082013a`
- 评审时间：2026-12-01（daemon 投影 evaluated_at≈1796104518）

## 结论：PASS（无 🔴；2 条非阻塞 findings 列全）

## 覆盖矩阵

| 改动点 | 调用方 / 影响面 | 覆盖 | 缺口 |
| --- | --- | --- | --- |
| 删除客户端字符串匹配 registry 行（旧 1264-1267） | `_run_subcommand_mode()` 启动注册块，全部非只读 CLI 子命令入口 | b663011 diff 全量核读；HEAD 区域现状复核（sed 1245-1305）确认修复注释与直调仍在 | 无 |
| `db.register_workspace(ws_name, workspace_root)` 直调 | cli/main.py `register_workspace` → `route_rpc("workspace.register", …, "PROTECTED_MUTATION")`（daemon 权威面） | 源码核读（cli/main.py），确认客户端只传 root/name，无本地派生 | daemon 侧 workspace.register 全分支未逐一审计（超本次 scope） |
| 新增守卫 `if not ws_id: raise RuntimeError("workspace.register 未返回 workspace_id")` | 同上异常链 | 核读：RuntimeError 消息含 "workspace" → 被 except 分支捕获 → 友好输出 + sys.exit(2)，不裸抛 traceback | 无 |
| 保留异常处理（db_locked / path_not_found 等） | except Exception 分支 | 核读 HEAD 现状：`locked` → db_locked + exit(1)；path_not_found/workspace_not_found/workspace → exit(2)；else raise。语义完整保留 | 无 |
| `skip_workspace_write` 语义 | 只读命令 / enterprise/auto task / write 命令跳过注册 | 核读 HEAD 现状（1250-1259）：三条件 skip 判定原样保留，未被本修复破坏 | 无 |
| daemon 侧 CR7 归一化 + find_adoptable_instance 收编（含 archived） | `rust_ext/src/daemon/workspace.rs`：`normalize_identity_root`(:436)、`find_adoptable_instance`(:914 @b663011)、注册路径接线(:768-773) | **b663011 时点树内核读**：SELECT 无 status 过滤 → archived 行参与收编；normalize_identity_root 存在 | b663011 时点 daemon 未编译验证（源码证据为准） |
| HEAD 漂移（b663011..HEAD 触碰 cli/main.py） | 8c78c08 / 67a66d6 / 2e8d991 | `git log` + HEAD 区域现状复核：三提交改动均在合同展示/门禁区域，未触碰启动注册块，修复语义完好 | 无 |
| 验收① cw refresh config.py | CLI 实跑 | `Refreshed: config.py`，RC=0（acceptance-refresh-config-r1.txt） | 未在修复前状态复现原故障（E_PRINCIPAL_WORKSPACE_FORBIDDEN 不可重现，现状已修复） |
| 验收② workspace list 1193/1194 | CLI 实跑 | 1193 `[active]`（c:/git_work/callwarden）、1194 无 active 标记（archived），符合验收标准（acceptance-workspace-list-r1.txt） | 无 |
| 孪生提交 747ab9a | 侧分支 | 自测 `git merge-base --is-ancestor 747ab9a HEAD` = NO；diff 与 b663011 逐字节一致（twin）。不在 master 血统，不计入评审 | 无 |

## Findings

### 🟡 F1（adjacent_defect，不阻塞）：台账登记错误 commit 指针
- 位置：`cw_task_commit_ledger.json`，台账提交 `2628ab19301aabc89ad9cb9a3ecb5cc5ddd02c82` 与 `b463184`
- 问题：两条台账为 `T-1795665512729-1da61188` 登记 `commit_id=747ab9a70c2433ddfbace5d69dd6c55d3c54134b` 且 `status=new_in_master`。实测 747ab9a **不在 master 血统**（侧分支孪生提交），master 实际实现是 b663011。台账 status 与 commit 指针双双失真，追溯链断裂：从台账无法到达 master 上的真实修复。
- owner_route: executor（记录修正）；blocking: false（代码修复本体在 master 正确且验收可复现，台账是记录面缺陷）
- 修好条件：追加台账修正条目（不改写历史），将 task_id=T-1795665512729-1da61188 的 commit_id 更正为 `b663011460ea0833beeb42b1de27af26e082013a` 并注明 747ab9a 为侧分支孪生、747ab9a 原条目标记 superseded_by/erratum。

### 💭 F2（governance，不阻塞）：executor 证据目录缺失
- 位置：`evidence/T-1795665512729-1da61188/`（评审前不存在）
- 定性：老卡（2026-11-26）走 legacy 直修流程——台账条目 `source=direct_fix_20261126`、assignment source_request_id=`daemon-report-T-1795665512729-1da61188-1786265412221`（daemon report 来源真实落库）、孪生提交与台账提交同窗（11-26 12:01/12:04）。执行链可信度由 daemon provenance + git 证据替代补强；修复本体在 b663011 与 HEAD 双重核读通过，验收命令实跑通过。
- owner_route: governance 记录；blocking: false。修好条件（如需补齐）：按现行规范补交 executor evidence 目录（commit/验收输出/manifest），或在任务元数据中显式标记 legacy 流程豁免。

### 💭 F3（info，不阻塞）：时序说明
- daemon 侧消歧精化提交 `ddd5c3e`（2026-11-30）晚于 b663011（2026-11-28）且非其祖先；但 b663011 时点树内 `find_adoptable_instance`（自约 09-14 的 0bea95e 起存在）SELECT 已无 status 过滤（archived 行参与收编）、`normalize_identity_root` 已存在、注册路径已接线（workspace.rs:768-773）。**不构成时序缺口**，ddd5c3e 仅为后续消歧行为精化（active 优先、last_active 排序）。

## 未覆盖路径

1. daemon `workspace.register` RPC 全部分支（含 owner_uid 冲突、git_remote 缺失、daemon_workspaces 与本地 workspaces 双表同步路径）未逐一审计——超出本卡 diff 面，按相邻范围交主理人核对后续 scope。
2. b663011 时点 daemon 二进制未编译运行验证；以源码树证据（git show b663011:rust_ext/...）为准，标"未验证运行时行为"。
3. 修复前故障态（E_PRINCIPAL_WORKSPACE_FORBIDDEN / sys.exit(2) 命中 1194）未复现——现状已修复，无法回滚验证，采纳提交信息与 daemon provenance 作为替代证据。
4. `set_active_workspace` 每次启动必调（旧逻辑对已 active 行跳过）的增量写开销未量化——set_active 内部有 is_active 短路注释，标"未实测"。
5. 251 个 workspace 中其余同 root 历史行（917/930/982/986/990/1017/1064 等 C:\git_work\callwarden 形态）的收编状态未逐一核验——验收仅锚定 1193/1194。

### 🟡 F4（governance，不阻塞代码结论，但阻塞治理闭环）：无步骤任务的 verdict/handoff 入口结构性缺失
- 位置：`rust_ext/src/daemon/task_collab_verdict.rs:21,206-218`（`step_id` required 非空 + `E_VERDICT_STEP_MISMATCH` 要求命中 `task_steps` 行）；`task_collab_lifecycle.rs:1297`（handoff 仅 reviewer_blocked 允许 step_id=null）；`cli/main.py:3635-3637` 同语义
- 问题：本任务 `Steps (0)`、assignment `step_id=null`、投影 `review_pending / READY / REVIEW` 邀请 reviewer verdict，但 verdict.submit 与 reviewer_pass handoff 都无法为无步骤任务落库：
  - verdict 提交尝试（request-id=`rev-verdict-T1795665512729-r1-20261201-a1`）：省略 --step-id 被 CLI 必填拒绝；传字面量 `null` → daemon 错误原文：`E_VERDICT_STEP_MISMATCH: step_id 不属于目标 task`（E_RPC_FAILED / verdict.submit）
  - handoff 尝试（request-id=`rev-handoff-T1795665512729-r1-20261201-h1`）：错误原文：`E_HANDOFF_STEP_REQUIRED: only reviewer_blocked task-level handoff may use null step_id`
- 定性：daemon 能力缺口（stepless task 无 verdict 路径），非本次代码变更引入；校验自 4b1380a（2026-08-20）即存在。owner_route: planner（治理维护路径，按 role-protocol §3 capability gap 处理）；blocking: false（对本卡代码结论），true（对治理流程闭环——PASS 无法持久化，任务卡在 review_pending）
- 修好条件：daemon 侧为 stepless task 增加 task-level verdict 路径（step_id=null 且任务 task_steps 为空时放行 reviewer verdict，并在 handoff reviewer_pass 同语义放行），或为存量无步骤 review 任务补建占位 review step 后重走 verdict。
- 结论处理：按"入口或回执缺失时保留实际结论"纪律，专业结论 **PASS** 保留在本报告，治理缺口按派工 ID 回传主理人。

## 声明

- 未 apply、未 close、未 supersede；未改任何生产代码；未动他人工作树与 git 历史。
- lease token 仅内存使用，未写入本报告。
- 结论依据合同 rev=1（hash 4e39640f…）与代码 b663011 固定版本作出。
- 治理写入：verdict 与 handoff 均被 daemon fail-closed 拒绝（错误原文见 F4），lease 将按规程释放，无治理回执可引用。
