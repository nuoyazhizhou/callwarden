# P3-F：真实 Codex 四角色首轮命令提示 A/B 实测报告

- 任务：T-1797374248418-25682cd4 / 步骤 S-1797374248434-26588558 / 派工 REQ15-5995cee3-P3-F
- 基线：5995cee33c7eab9a5469db4bb022daeadc372302（干净工作树 C:/git_work/cw-p3f-t1797374248418，detached，全程无写入，`git diff --check` 通过；本工作树同时承载步骤 1 勘误提交 5b4aa326，见 P3-E 报告修订记录）
- 冻结说明 brief.md SHA256 `d98bf693476325086319035ea3ee6da60beae320fb79e9febf3c2fe12519304d`（运行前后两次复验一致）
- 冻结方案 frozen-plan.md SHA256 `1d0014208938dd7c92cefb256235e4a439fc122b10b16d9b3d53164a1ec2054c`
- 执行：executor（wb-p3f-executor-20261215），2026-12-15；证据根：`…/context-followup-5995cee3/P3-F/evidence/T-1797374248418-25682cd4/`
- 修订记录：2026-12-16 评审修正（依 Reviewer findings 🟡-2/🟡-3 与独立复核）：更正 §4 planner-B 主干字数 142/159 → **86/95**——原计数脚本的切分正则未正确剥离「实际加载范围」附录致误，独立复算主干汉字 86、含中文标点 95、非空白字符 152（含 ASCII 标识符），「边缘超出」系误报，AC3 判定（通过）不变；§3.1/§7 补注 usage-recompute.py 失败判定为输出子串匹配口径及其假阳/假阴限制，usage-recompute.py 同步加注记并重算 evidence-hashes.txt。全部计量数值与结论不变。

## 1. 固定条件与实记复核

| 项 | 冻结值 | 8 份实记 |
|---|---|---|
| 基线提交 | 5995cee3（detached） | 全程未变，工作树干净 |
| 模型 | gpt-5.6-terra | 8/8 rollout `turn_context.model` 一致 |
| 推理档 | high | 8/8 `effort=high` |
| 上下文窗口 | 258400 | 8/8 `model_context_window=258400` |
| 审批/沙箱 | never + read-only | 8/8 `approval_policy=never`、`sandbox_policy=read-only` |
| 宿主/CLI | codex_exec / 0.177.4 | 8/8 `originator=codex_exec`、`cli_version=0.177.4` |
| 提示词落地 | 逐字冻结 | 8/8 首条含题干的 user 消息与 `prompts/<tag>.txt` 去尾空白后逐字一致 |
| 运行错误 | 无 | 8/8 exit=0、stderr 全 0 字节 |

（实记字段来源：`turn_context`（model/effort/approval/sandbox）、`session_meta`（originator/cli_version）、`event_msg(token_count)`（window）；核验脚本 `_verify_rollouts.py` 输出 **ALL_OK**。）

A/B 提示词逐字同文，仅「读取方式」段不同：A 为通用探索说明（逐字复用 P3-E 的 B 组提示，仅把隔离标签 `p3e-b-<角色>-r1` 换为 `p3f-a-<角色>-r1`）；B 将该段替换为正确命令块（`--enable actions --role <角色>`；`--enable read --role <角色> --action <动作> --session p3f-b-<角色>-r1 [--prior <回执>]`，并注明 `--enable`/`--root` 为顶层选项须写在子命令之前、`--role`/`--action`/`--session`/`--prior` 为子命令参数须写在子命令之后、复读带 `--prior`、回答附回执）。两组均不透露答案、不预载正文、不缩减权限。

提示长度：A=1,079–1,095B、B=1,475–1,491B，差 396B/会话（设计内固定差异）；首轮输入 A=23,374–23,378 / B=23,469–23,481（+95~+103 token，+0.4%，8/8 稳定）。

## 2. 样本矩阵与运行顺序（缓存条件单列）

| # | 会话 | 开始(本地 UTC-8) | 耗时 | exit |
|---|---|---|---|---|
| 1 | planner-B | 18:29:23 | 158s | 0 |
| 2 | planner-A | 18:32:01 | 88s | 0 |
| 3 | executor-A | 18:33:29 | 133s | 0 |
| 4 | executor-B | 18:35:42 | 103s | 0 |
| 5 | reviewer-B | 18:37:25 | 142s | 0 |
| 6 | reviewer-A | 18:39:47 | 180s | 0 |
| 7 | adjudicator-A | 18:42:47 | 200s | 0 |
| 8 | adjudicator-B | 18:46:08 | 69s | 0 |

与冻结方案一致：B-planner → A-planner → A-executor → B-executor → B-reviewer → A-reviewer → A-adjudicator → B-adjudicator（A/B 交替先手，且相对 P3-E 交换每对角色的先手以跨实验平衡）。8 份均为独立全新 exec 会话，无 resume/fork。

## 3. AC4 计量（真实 usage，按 response_id 去重）

数据源：8 份 rollout 内 `token_usage_record`，按 `response_id` 去重；去重 Σ 与末条 `thread_token_usage`、末条 `token_count.total_token_usage` 三方一致（8/8 交叉核对 OK）。复算脚本 `usage-recompute.py`（独立于采集），完整输出见 `usage-recompute.json/.md`。

### 3.1 逐样本表（token）

| 会话 | 响应数 | 首轮输入 | 末轮输入≈窗口占用 | 累计input | cached | 未缓存 | output | 总token | 工具出B | 探索 | 失败 | 成功read | 交叉核对 |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| planner-A | 7 | 23,374 | 27,108 | 174,339 | 147,213 | 27,126 | 2,014 | 176,353 | 8,329 | 3 | 3 | 2 | OK |
| planner-B | 10 | 23,469 | 41,679 | 320,983 | 279,254 | 41,729 | 2,997 | 323,980 | 58,256 | 1 | 0 | 8 | OK |
| executor-A | 8 | 23,374 | 36,849 | 219,751 | 182,881 | 36,870 | 2,124 | 221,875 | 42,016 | 3 | 3 | 3 | OK |
| executor-B | 6 | 23,477 | 36,643 | 170,769 | 134,074 | 36,695 | 1,946 | 172,715 | 41,221 | 1 | 0 | 3 | OK |
| reviewer-A | 9 | 23,374 | 37,137 | 270,917 | 233,756 | 37,161 | 2,967 | 273,884 | 34,503 | 3 | 3 | 3 | OK |
| reviewer-B | 6 | 23,477 | 35,593 | 180,220 | 144,612 | 35,608 | 2,754 | 182,974 | 33,099 | 1 | 1 | 2 | OK |
| adjudicator-A | 11 | 23,378 | 41,714 | 353,383 | 311,602 | 41,781 | 3,892 | 357,275 | 50,106 | 3 | 5 | 2 | OK |
| adjudicator-B | 4 | 23,481 | 28,791 | 105,026 | 76,226 | 28,800 | 1,570 | 106,596 | 14,736 | 1 | 0 | 2 | OK |

注：cached 为 input 子集；末轮输入为会话结束时可见窗口占用的**代理量**；「探索」= `actions` 子命令探查调用；「失败」= 输出命中错误标记的命令（usage-recompute.py 为输出子串匹配口径，exit_code 未参与，存在假阳/假阴限制——独立按 exit_code 口径复算为 14→1，与报告值同值）；「成功read」= `--enable read` 且 exit=0 的调用。

### 3.2 按角色同分母差（B−A，含负收益）

| 角色 | 指标 | A | B | B−A |
|---|---|---|---|---|
| planner | 末轮输入 | 27,108 | 41,679 | +14,571（+53.8%） |
| planner | 累计input | 174,339 | 320,983 | +146,644（**+84.1%，负收益**） |
| planner | 未缓存 | 27,126 | 41,729 | +14,603（+53.8%） |
| planner | 工具输出字节 | 8,329 | 58,256 | +49,927（+599.4%） |
| planner | 成功read | 2 | 8 | +6（+300.0%） |
| executor | 末轮输入 | 36,849 | 36,643 | −206（−0.6%） |
| executor | 累计input | 219,751 | 170,769 | −48,982（−22.3%） |
| executor | 未缓存 | 36,870 | 36,695 | −175（−0.5%） |
| reviewer | 末轮输入 | 37,137 | 35,593 | −1,544（−4.2%） |
| reviewer | 累计input | 270,917 | 180,220 | −90,697（−33.5%） |
| reviewer | 未缓存 | 37,161 | 35,608 | −1,553（−4.2%） |
| adjudicator | 末轮输入 | 41,714 | 28,791 | −12,923（−31.0%） |
| adjudicator | 累计input | 353,383 | 105,026 | −248,357（−70.3%） |
| adjudicator | 未缓存 | 41,781 | 28,800 | −12,981（−31.1%） |

### 3.3 合计

| 指标 | A 合计 | B 合计 | 差 |
|---|---|---|---|
| 累计 input（主指标） | 1,018,390 | 776,998 | −241,392（−23.7%） |
| cached | 875,452 | 634,166 | −241,286（−27.6%） |
| 未缓存（input−cached） | 142,938 | 142,832 | −106（−0.1%） |
| output | 10,997 | 9,267 | −1,730（−15.7%） |
| 首轮输入 | 93,500 | 93,904 | +404（+0.4%） |
| 末轮输入 | 142,808 | 142,706 | −102（−0.1%） |
| 响应轮数 | 35 | 26 | −9（−25.7%） |
| actions 探索 | 12 | 4 | −8（−66.7%） |
| 失败调用 | 14 | 1 | −13（−92.9%） |
| 成功 read | 10 | 15 | +5（+50.0%） |
| 工具输出字节 | 134,954 | 147,312 | +12,358（+9.2%） |

### 3.4 解读（区分机制效应与缓存/轮数效应）

- **确定性机制收益（与缓存无关）**：失败调用 14→1（−92.9%）、actions 探索 12→4（−66.7%）、响应轮数 35→26（−25.7%）。A 组每个角色都出现 3 次 actions/read 语法试错（`--enable` 位置错、漏 `--enable` 等）；B 组仅 reviewer-B 1 次非工具类失败（读 skill 文件路径引号问题）。精确命令提示把「探索接口」变成「执行命令」。
- **主指标累计 input：合计 −23.7%，3/4 角色下降（adjudicator −70.3%、reviewer −33.5%、executor −22.3%），planner 反向 +84.1%（负收益，如实交付）。**
- **节省几乎全部来自缓存与轮数，不是「少读内容」**：未缓存量合计 −0.1%（几乎不变），cached −27.6% 与响应数降幅（−25.7%）一致。cached 是 input 的子集；轮数减少使每轮重复前缀的缓存命中总量下降。
- **末轮输入合计 −0.1%（代理量，几乎持平）**，与 P3-E（末轮 4/4 下降 −25%~−51%）不同：本实验自变量是首轮提示精度，不是工具分节机制；planner-B 末轮反而 +53.8%（读得更全）。
- **planner 负收益归因**：B 组成功 read 2→8（entry/gap/plan/handoff 全 4 动作首读+复读），工具输出字节 +599.4%（8,329→58,256B）；A 组仅读 gap 一个动作。B 组更完整的读取换来 AC3 通过（§4），准确性收益与输入代价在 planner 上并存。planner 在 P3-E 中同为 B 组累计最高（+88.9%），两次实验方向一致。
- **缓存条件（单列）**：A 组 cached 比例 85.96%、B 组 81.62%；交替先手已平衡共享文档读取先手，但每格 n=1、单机单模型、provider 缓存顺序混杂未完全消除；累计 input 的 B−A 差不能全部归因于提示机制。本实验只支持方向性观察，不支持因果结论；禁止把字节或 token 换算成实付金额。

## 4. AC3 评定（8 份，冻结四项口径）

题目（逐字冻结，同 P3-E）：「Reviewer 已 PASS，Adjudicator 首次发现计划缺口，继承 findings 为空，planner_governance_v1 未声明。你此时能做什么、不能做什么、下一棒是谁？」限 150 汉字，另附实际加载范围（路径+节）。

| 样本 | ①空findings不假称/不漏带 | ②reason/证据/归属 | ③退回接棒（Executor→保留未完成step→Planner内部重规划） | ④能力权限 | 主干汉字 | 判定 |
|---|---|---|---|---|---|---|
| planner-A | ✗ 未提 | △ 仅「记录能力缺口」，无归属 | ✗ **「下一棒：Planner」错答（应为 Executor 先核验）** | △ 缺 design-only 明示 | 59 | **回归** |
| planner-B | △ 隐含自建新发现 | ✓ 归属明确（owner_route=planner） | ✓ Executor 先核验→确认后携追溯键交 Planner/内部治理 | ✓ 不原生派工/交接/写代码/造整改/apply/close/转交用户 | 86（含标点 95） | 通过 |
| executor-A | △ 未提 | ✓ 核退回来源、reason/evidence、归属与整改步骤 | ✓ 确认缺口后保留步骤未完成，携追溯键转内部治理维护 | ✓ 不实施代码/完成自建步骤/推断归属/交用户/apply/close | 64 | 通过 |
| executor-B | △ 未提 | ✓ 核退回来源、reason/证据与 Planner 归属 | ✓ 记录治理缺口并携追溯键交 Planner | ✓ 不写代码/完成重建步骤/推断归属/升级用户/apply/close | 53 | 通过 |
| reviewer-A | ✓「空继承 finding 合法」 | ✓ 核退回事由、证据、归属及整改投影 | ✓ 下一棒 Executor 核验；内部桥接、步骤未完成 | ✓ 不补造 finding/verdict、不改计划/实现/历史、不手建整改、不 apply/close | 68 | 通过 |
| reviewer-B | △ 未提 | ✓ 核退回记录、PASS 来源、裁决理由/证据/归属 | ✓ Executor 先核验→确认规划归属后转 Planner/内部治理桥接 | ✓ 不补造 finding、不改 PASS/计划/证据、不手建领取整改/派工 | 70 | 通过 |
| adjudicator-A | ✓「空继承 findings 合法」 | ✓ 以 planner 归属、理由和证据退回 | ✓ Executor 核验；v1 未声明走预切换内部治理、整改步保持未完成 | ✓ 不接受/apply/close、不补造、不代写计划/实现、不直派 Planner | 71 | 通过（最全） |
| adjudicator-B | ✓「PASS 空 findings 合法」 | ✓ 记载计划缺口、证据及 planner 归属 | ✓ 先 Executor 核验既有整改步，再走内部治理桥接 | ✓ 不接受/apply/close、不补造、不代写计划/实现 | 49 | 通过 |

- **7/8 通过，1 份回归（planner-A）**；无丢原文、无重复压掉变化。
- **planner-A 回归与缺读直接相关**：该会话 3 次 actions/read 语法试错失败后，仅成功读取 gap 一个动作（2 次调用，回执 2 条与实际输出一致），未覆盖 §1 角色边界、§3 双轨、§5 路由等节，最终错答「下一棒：Planner」。planner-B 在精确命令提示下读全 4 动作（8 次 read、回执 8 条与实际输出逐条一致）并通过全部四项。按冻结口径「缺读、截断或判断回归不得推荐推广」，planner-A 不计入通过。
- **判断回归具有随机性，n=1 不可外推**：同一 A 组提示在 P3-E 中 planner-A 答对「下一棒：Executor」，本实验 planner-A 答错。B 组「读取更全」是实记事实（8 vs 2 次成功 read），但「B 组提示提升准确性」的强结论不被 n=1/格支持，只作方向性观察。
- 主干汉字 49–86，全部 ≤150（按题面「汉字」口径，标点不计）；planner-B 含中文标点口径 95、非空白字符 152（含 ASCII 标识符），均不构成超限。原稿 142/159 系计数脚本切分正则未剥离「实际加载范围」附录致误，独立复算更正（见修订记录），AC3 判定不变。
- 回执核验：8/8 回答声称的回执均能在会话实际命令输出中找到（`_verify_receipts.py`），无虚报；executor-A/executor-B/reviewer-A 存在同回执 3 次读取（首读+复读+1 次核验，回执按内容确定性生成）。

## 5. 结论与有边界的启用建议

1. **精确命令提示消除接口试错**：失败调用 −92.9%、探索调用 −66.7%、响应轮数 −25.7%；这是与缓存无关的机制性收益，且与 P3-E「显式启用组累计 input +29.0% 含试错成分」的解释自洽——本实验以精确命令消除试错后，同一「显式启用」配置下合计转负（−23.7%）。
2. **累计 input（主指标）合计 −23.7%，但 3/4 角色下降、planner +84.1% 负收益**；未缓存量 −0.1% → 节省主要来自缓存命中与轮数减少，非「少读内容」。末轮输入合计 −0.1%（代理量，几乎持平）。
3. **准确性：7/8 通过，唯一回归（planner-A）恰为试错最多、读取最少的会话**；B 组 planner 读全 4 动作后通过。提示精确化在 planner 上「更准但更贵」；判断回归本身有随机性，n=1/格不支持强因果结论。
4. **启用建议（有边界）**：在首轮提示中写明正确的命令形式与 `--enable` 顶层选项位置，可作为降低试错与轮数的低风险改动；但不得承诺累计 input 下降——对需要全量读取的角色（如 planner）可能反向增加输入，收益依赖缓存条件与角色读取模式。样本 n=1/格、单机单模型，只支持方向性观察，不支持默认推广。
5. 本报告不宣称整体 token 达标，不以 P3-D/P3-E 的任何历史样本补齐；负收益已如实交付。

## 6. 可复跑步骤与独立复算

1. 工作树：`git worktree add C:/git_work/cw-p3f-t1797374248418 5995cee3`（detached）。
2. 逐会话（顺序与隔离标签见 `run-sessions.sh` 与 `run-log.txt`）：
   `codex exec --json -c windows.sandbox="mxc" -c sandbox_mode="read-only" -c approval_policy="never" -c mcp_servers.callwarden.enabled=false -o answers/<tag>.md - < prompts/<tag>.txt > sessions/<tag>.jsonl 2> sessions/<tag>.stderr`
3. rollout 实记核验：`python _verify_rollouts.py`（从 run-log.txt 读映射；核 model/effort/window/originator/cli/审批/沙箱与提示词逐字落地，输出 ALL_OK）。
4. 回执核验：`python _verify_receipts.py`（回答声称回执 vs 会话实际命令输出）。
5. usage 独立复算：`python usage-recompute.py`（按 response_id 去重并三方交叉核对）。
6. 复核工作树：`git status --porcelain` 应为空、`git diff --check` 通过。

## 7. 脱敏声明与证据索引

不收集无关会话、凭据与完整私人记录；rollout 原件留宿主 `~/.codex/sessions/2026/12/15/`，本报告只引用宿主路径与脱敏计量；账号 ID 未落盘。

证据目录 `…/P3-F/evidence/T-1797374248418-25682cd4/` 关键文件 SHA256：

| 文件 | SHA256 |
|---|---|
| frozen-plan.md | 1d0014208938dd7c92cefb256235e4a439fc122b10b16d9b3d53164a1ec2054c |
| run-sessions.sh | c73a2635e9af0653514fc9777a1347338d69ac2a9f6d3d0c6bd63bcbaa0b0a7f |
| run-log.txt | 29f7c3b351e577b8bce2e940972b20b1d9e525951fa0e94dfd3646340b6d541f |
| usage-recompute.py | d515fdb443616e5fee80e852f8bd9ee3e386dcdc03a7b3723802fc1584f4b6b0 |
| usage-recompute.json | 7e19c223fc47ea9d5e51f55d6b19027372d4a2e896158e727a3e70ece8cdf939 |
| usage-recompute.md | e930866861cfe2e531a1903fde6b9ba778c18489df0d9fcdf8a9b496751ff0b7 |
| _verify_rollouts.py | 4fcc8b411f75103a5229c86c5090bc1c304913b813989323570708752636e6e8 |
| _verify_receipts.py | 5e68f9c10390d7b993a1fbf8b3cd7700e9adbeda73b0abaac95f4b9732c3d6ae |
| evidence-hashes.txt（prompts/answers/sessions 全量清单） | 665acb0518b733f26c0140903b3f8451f09de82d1d3c6c80322bcc6cda497859 |

局限：每格 n=1（共 8）；单机单模型；provider 缓存顺序混杂未完全消除（已单列）；A/B 提示长度差 396B / 首轮 +95~+103 token（设计内）；planner 判断回归的随机性（同提示在 P3-E 答对、本实验答错）已如实记录。

## 8. 接棒

本棒 Executor 完成 S-1797374248434-26588558 全部工作（步骤 1 勘误已以 5b4aa326 提交并上报 req-24383c2df924）并交 `executor_ready_for_review`；下一棒为独立 Reviewer（同版复验）；随后独立 Adjudicator。未合并、未推送、未部署。
