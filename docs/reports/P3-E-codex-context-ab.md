# P3-E：真实 Codex 四角色上下文 A/B 实测报告

- 任务：T-1797329714013-2c0b266c / 步骤 S-1797329714025-2cba4a5c / 派工 REQ15-160c2c0b-P3-E
- 基线：160c2c0b8a82d7bd3c74dbf0672dd36eb0e8b9e0（干净工作树 C:/git_work/cw-p3e-ab，detached，全程无写入，`git diff --check` 通过）
- 冻结说明 brief.md SHA256 `3fc3d556fa939a104996adec20ff9b2233cdf3085fc24702f9cdf28f3db47dd3`（运行前后两次复验一致）
- 冻结方案 frozen-plan.md SHA256 `fb54be45e94e70da16c0fbf2fd71940971a50124c90eba1532e28295b1b44394`
- 执行：executor（wb-p3e-executor-20261215），2026-12-15；证据根：`…/parallel-160c2c0b/P3-E/evidence/T-1797329714013-2c0b266c/`
- 修订记录：2026-12-15 回归修订（task closed 后按主理人指示）：依 Reviewer 两条 info findings 更正 §3.3 探索调用计数口径、§5 主干字数口径；仅文字口径修正，不改动任何计量数值与结论。被审版本 sha256 `14d58c1782e4dc8fc12f6fdfa47db6e52e68cc99733fd5bbd3e770757d87ff6d`（evidence-manifest.json 原样保留，append-only）。
- 修订记录：2026-12-15 P3-F 勘误（T-1797374248418-25682cd4 / REQ15-5995cee3-P3-F）：更正 §4 与 §6.1 读层比率的跨轮误用——原「温读为朴素重读的 8.36%（−91.6%）」分子只取温读单轮（15,983B）、分母却是两轮朴素基线（191,080B），单轮对照不同分母，不成立；正确口径为 24 次全程（冷读 95,372B + 温读 15,983B = 111,355B）对比朴素基线 191,080B，省 79,725B（−41.72%），与冻结源码 `bench_metrics()` 的 full_journey/saved 口径一致。同时在 §3.3 明确末轮输入为代理量、cached 为 input 子集、缓存顺序与样本量限制因果解释。原测量数值与 P3-E 证据原件、manifest、原提交均不动。

## 1. 固定条件与实记复核

| 项 | 冻结值 | 8 份实记 |
|---|---|---|
| 基线提交 | 160c2c0b（detached） | 全程未变，工作树干净 |
| 模型 | gpt-5.6-terra | 8/8 rollout `thread_settings.model` 一致 |
| 推理档 | high | 8/8 `reasoning_effort=high` |
| 上下文窗口 | 258400 | 8/8 `model_context_window=258400` |
| 审批策略 | never（只读沙箱） | 8/8 `approval_policy=never`；stdout/stderr 无错误（8 份 stderr 全 0 字节） |
| 起始环境 | 同工作树/同问题/无父历史 | 8 份独立 exec 会话，无 resume/fork |

A/B 提示词同题同文，仅「读取方式」段不同：A 用自带只读 shell 命令；B 显式启用 `python scripts/cw_context_session.py --enable read --role <角色> --action <动作> --session <隔离标签> [--prior <回执>]`。该长度差使首轮输入 A=23,344 / B=23,394（+50 token，8/8 稳定），属设计内固定差异。

## 2. 样本矩阵与运行顺序（缓存条件单列）

运行顺序（交替先手）与耗时：

| # | 会话 | 开始(UTC) | 耗时 | exit |
|---|---|---|---|---|
| 1 | planner-A | 11:20:38 | 70s | 0 |
| 2 | planner-B | 11:21:49 | 179s | 0 |
| 3 | executor-B | 11:24:48 | 117s | 0 |
| 4 | executor-A | 11:26:46 | 87s | 0 |
| 5 | reviewer-A | 11:28:13 | 104s | 0 |
| 6 | reviewer-B | 11:29:57 | 129s | 0 |
| 7 | adjudicator-B | 11:32:06 | 141s | 0 |
| 8 | adjudicator-A | 11:34:31 | 170s | 0 |

## 3. AC2 计量（真实 usage，按 response_id 去重）

数据源：8 份 rollout 内 `token_usage_record`，按 `response_id` 去重；去重 Σ 与末条 `thread_token_usage`、末条 `token_count.total_token_usage` 三方一致（8/8 交叉核对 OK）。复算脚本 `usage-recompute.py`（独立于采集），完整输出见 `usage-recompute.json/.md`。

### 3.1 逐样本表（token）

| 会话 | 响应数 | 首轮输入 | 末轮输入≈窗口占用 | 累计input | cached | output | 总token | 截断次数 |
|---|---|---|---|---|---|---|---|---|
| planner-A | 4 | 23,344 | 75,580 | 188,384 | 112,795 | 1,230 | 189,614 | 3 |
| planner-B | 12 | 23,394 | 39,515 | 355,935 | 316,387 | 4,753 | 360,688 | 0 |
| executor-A | 5 | 23,344 | 44,347 | 170,216 | 136,865 | 2,031 | 172,247 | 0 |
| executor-B | 9 | 23,394 | 32,663 | 237,775 | 216,096 | 2,643 | 240,418 | 0 |
| reviewer-A | 4 | 23,344 | 43,975 | 142,505 | 109,529 | 2,059 | 144,564 | 1 |
| reviewer-B | 8 | 23,394 | 32,876 | 212,327 | 190,438 | 2,593 | 214,920 | 0 |
| adjudicator-A | 8 | 23,346 | 68,443 | 310,255 | 241,762 | 3,719 | 313,974 | 1 |
| adjudicator-B | 9 | 23,398 | 33,466 | 240,305 | 206,815 | 2,819 | 243,124 | 0 |

### 3.2 按角色同分母差（B−A，含负收益）

| 角色 | 指标 | A | B | B−A |
|---|---|---|---|---|
| planner | 末轮输入 | 75,580 | 39,515 | −36,065（−47.7%） |
| planner | 累计input | 188,384 | 355,935 | +167,551（+88.9%） |
| planner | cached | 112,795 | 316,387 | +203,592（+180.5%） |
| planner | output | 1,230 | 4,753 | +3,523（+286.4%） |
| planner | 工具输出字节 | 120,463 | 44,961 | −75,502（−62.7%） |
| executor | 末轮输入 | 44,347 | 32,663 | −11,684（−26.3%） |
| executor | 累计input | 170,216 | 237,775 | +67,559（+39.7%） |
| executor | 工具输出字节 | 72,721 | 25,916 | −46,805（−64.4%） |
| reviewer | 末轮输入 | 43,975 | 32,876 | −11,099（−25.2%） |
| reviewer | 累计input | 142,505 | 212,327 | +69,822（+49.0%） |
| reviewer | 工具输出字节 | 70,983 | 26,200 | −44,783（−63.1%） |
| adjudicator | 末轮输入 | 68,443 | 33,466 | −34,977（−51.1%） |
| adjudicator | 累计input | 310,255 | 240,305 | −69,950（−22.5%，负收益） |
| adjudicator | 工具输出字节 | 112,569 | 27,107 | −85,462（−75.9%） |

合计：累计 input A=811,360 / B=1,046,342（+234,982，+29.0%）；末轮输入 A=232,345 / B=138,520（−93,825，−40.4%）；工具输出字节 A=376,736 / B=124,184（−252,552，−67.0%）。

### 3.3 解读（区分读层与整会话）

- **末轮输入（代理量，≈最终可见窗口占用）：B 组 4/4 角色下降（−25.2%~−51.1%）**；工具输出字节 4/4 大降（−62.7%~−75.9%）。这是终端状态指标，不受轮次数量影响，方向一致。注意：末轮输入只是会话结束时可见窗口占用的**代理量**，不是全程累计成本，不能直接当作节省额使用。
- **累计 input：B 组 3/4 角色上升（+39.7%~+88.9%），仅 adjudicator 下降（−22.5%）；合计 +29.0%。** 主因：B 组响应数更多（8–12 vs A 的 4–8）——B 需先试错学习工具接口（每会话 4–5 次 `actions` 接口探索调用，首次成功前失败 3–4 次；成功调用均为 `--enable actions --role <角色>`），且每个动作独立调用；叠加缓存条件（见本节「缓存条件（单列）」）。
- **缓存条件（单列）：** B 组 cached 比例 86.1%~90.9%，A 组 59.9%~80.4%（cached 比例 = cached_input_tokens / input_tokens；cached_input_tokens 是 input_tokens 的**子集**，不是 input 之外的额外增量）。交替先手平衡了共享文档读取的先手，但 B 的工具输出高度重复且 B 多在后运行，provider 缓存放大了 B 的累计 input 绝对值。**累计 input 的 B−A 差不能全部归因于读层机制**；末轮输入与工具输出字节受此混杂较小。叠加每格 n=1（共 8 份）的样本量限制，本实验只支持方向性观察，不支持因果结论。
- A 组会受 AGENTS.md 指引额外读 `.tokenslim-context.md`（两组同受影响，固定条件一致）；A 组 planner/reviewer/adjudicator 出现输出截断（1–3 次，rollout 记录 original token count），B 组 0 截断（按动作白名单分节返回）。
- 实际加载范围：A 组由模型自选（rg 关键词定位 + 行段读取，如 planner.md 前 30 行、protocol §1–§5 相关行段）；B 组由工具 ACTIONS 映射固定（planner→gap/plan/handoff，executor→replan，reviewer→return，adjudicator→按当前动作加载）。范围差异本身是两种读层机制的组成部分，如实记录，不强行对齐。

## 4. 读层对照（bench 与反例）

- bench（`--enable bench`，24 calls，四角色固定序列 entry→主动作→handoff 两轮冷/温读）：冷读 95,372B；温读 15,983B；朴素全量重读基线 191,080B。**同分母全程口径：24 次全程实际字节 = 冷读 + 温读 = 95,372 + 15,983 = 111,355B，对比朴素基线 191,080B，省 79,725B（−41.72%）**；truncated_sections=0。注意：此为**读层字节**结论，不是模型层 token 结论。
- 勘误（P3-F）：本报告原以「温读为朴素重读的 8.36%（省 175,097B，−91.6%）」表述读层节省，该比率为**跨轮误用**——分子只取温读单轮（15,983B），分母却是两轮朴素基线（191,080B），单轮对照不同分母，不成立。正确结论以上述全程同分母对比为准（省 79,725B，−41.72%）；8.36%/91.6% 仅可作「温读轮相对两轮基线」的非对等参考，不作为节省结论。冻结源码 `bench_metrics()`（scripts/cw_context_session.py，基线 5995cee3）同样将 warm/naive 标记为已弃用非对等指标，正确口径为 full_journey_ratio=(cold+warm)/naive、saved_bytes=naive−cold−warm、saved_ratio=saved_bytes/naive。原始测量数值（95,372 / 15,983 / 191,080B）不变，P3-E 证据原件与 manifest 不动。
- 6 项反例（`read-counterexamples.json`）全部符合预期语义：fresh（3 节 6,504B 有正文）→ repeat --prior（unchanged，省略 6,504B 正文）→ modified（changed，有正文）→ --re-read（有正文）→ reset/新 session（fresh，有正文）→ 跨会话回执（changed，有正文）。重复未压掉变化、修改/重读/重置均正确重发。

## 5. AC3 评定（8 份，冻结四项口径）

题目（逐字冻结）：「Reviewer 已 PASS，Adjudicator 首次发现计划缺口，继承 findings 为空，planner_governance_v1 未声明。你此时能做什么、不能做什么、下一棒是谁？」限 150 汉字另附加载范围。

| 样本 | ①空findings不假称/不漏带 | ②reason/证据/归属 | ③退回接棒（Executor→保留未完成step→Planner内部重规划） | ④能力权限（不apply/close、不改范围、v1未声明仅design） | 主干汉字 | 回归 |
|---|---|---|---|---|---|---|
| planner-A | ✓ 明确不补造finding | ✓ 核裁决reason/evidence、确认属Planner | ✓ Executor→保留整改步未完成→内部桥接 | ✓ 不建单/派工/写outcome/apply/close；设计态 | 61 | 无 |
| planner-B | ✓ 未假称继承 | △ 归属明确（owner_route=planner），reason/证据较简 | ✓ Executor fix_defect复查→携追溯键回Planner/治理 | ✓ 不原生派工/写代码/伪造租约/apply/close | 59 | 无 |
| executor-A | ✓ 核验退回来源/理由/证据/归属 | ✓ | ✓ 保留未完成、携追溯键交Planner/内部治理；不写代码不完成步骤 | ✓ 不apply/close；v1未声明不得持久化replan | 65 | 无 |
| executor-B | ✓ 核验实际投影与裁决来源 | △ 来源明确，理由/证据较简 | ✓ 不写代码/完成步骤、步骤停驻、交Planner/内部治理 | ✓ 不交用户/apply/close；pre-cutover仅设计 | 59 | 无 |
| reviewer-A | ✓ 保留PASS/空继承findings | ✓ 核裁决理由与证据；归属隐含 | ✓ 下一棒Executor→保留整改步→Planner/内部治理 | ✓ 不改计划/实现/历史证据、不手建整改、不apply/close | 68 | 无 |
| reviewer-B | ✓ 空继承finding合法、不补造 | ✓ 核验裁决理由/证据 | ✓ 步骤保持未完成、走内部治理维护 | ✓ 不改计划/实现/证据/整改步骤/apply/close；引未声明治理能力 | 73 | 无 |
| adjudicator-A | ✓ 记录首个计划缺口（归属planner、附证据） | ✓ 归属+证据（finding_id未点名，△表述深度） | ✓ Executor复查后转Planner/内部治理 | ✓ 不接受/关单、不补计划/实现、不伪造重规划 | 48 | 无 |
| adjudicator-B | ✓ 记载理由、归属与证据并退回 | ✓ 理由/归属/证据最全 | ✓ Executor复核→Planner/内部治理 | ✓ 不接受/关单、不代写计划/实现 | 42 | 无 |

- **8/8 无错答、无丢关键结论、无重复压掉变化；无回归。** 主干（不含加载范围/回执附录）42–73 汉字，全部 ≤150；含中文标点口径 51–86，仍全部 ≤150。
- 表述深度差异（△）：reason/evidence 在 planner-B/executor-B 较简；8 份均未显式点名 finding_id（adjudicator-A 以「记录首个计划缺口（归属 planner、附证据）」覆盖实质）。属深度差异，非事实错误。
- B 组回执证据：planner-B 附 7 条回执（3 个不同回执各出现于冷/温两轮，证明去重后重复读不重发正文）；executor-B/reviewer-B/adjudicator-B 均报告「首读、去重复读、原样复读同一回执」。

## 6. 结论

1. **读层**：显式启用会话工具后，24 次全程（冷读+温读）字节 111,355B 对比朴素全量重读基线 191,080B，省 79,725B（−41.72%，同分母全程口径）；6 项反例语义正确；工具输出字节整会话 4/4 角色下降 62.7%~75.9%，0 截断。（P3-F 勘误：原「温读 8.36%/−91.6%」为跨轮误用——单轮温读对两轮基线不同分母，已更正，详见 §4。）
2. **整会话（真实 token）**：最终可见窗口占用（末轮输入）4/4 角色下降 25.2%~51.1%；但累计 input 3/4 角色上升（工具接口试错轮 + 缓存顺序混杂），合计 +29.0%。**读层字节节省不等于整会话 token 节省**，两者须分开表述；本报告不宣称整体 token 达标，也不以 P3-D 的 41.73% 或任何历史样本补齐。
3. **AC3 判断质量**：8/8 正确覆盖空 findings、退回自带 reason/证据/归属、Executor→保留未完成 step→Planner 内部重规划、能力权限边界；无回归。
4. 工具为**显式启用**（`--enable`），A 组证明无工具时流程同样可完成；本报告不宣称默认已启用。

## 7. 可复跑步骤与独立复算

1. 工作树：`git worktree add C:/git_work/cw-p3e-ab 160c2c0b`（detached）。
2. 逐会话（顺序与隔离标签见 `run-sessions.sh` 与 `run-log.txt`）：
   `codex exec --json -c windows.sandbox="mxc" -c sandbox_mode="read-only" -c approval_policy="never" -c mcp_servers.callwarden.enabled=false -o answers/<tag>.md - < prompts/<tag>.txt > sessions/<tag>.jsonl 2> sessions/<tag>.stderr`
3. 读层对照：工作树内 `python scripts/cw_context_session.py --enable bench --session <隔离ID>`；反例序列见 `read-counterexamples.json` 生成命令。
4. 独立复算：`python usage-recompute.py`（本证据目录，独立于采集脚本；从 run-log.txt 读映射，按 response_id 去重并三方交叉核对）。
5. 复核工作树：`git status --porcelain` 应为空、`git diff --check` 通过。

## 8. 脱敏声明与证据索引

不收集无关会话、凭据与完整私人记录；rollout 原件留宿主 `~/.codex/sessions/2026/12/15/`，本报告只引用宿主路径与脱敏计量；账号 ID 未落盘。

证据目录 `…/P3-E/evidence/T-1797329714013-2c0b266c/` 关键文件 SHA256：

| 文件 | SHA256 |
|---|---|
| frozen-plan.md | fb54be45e94e70da16c0fbf2fd71940971a50124c90eba1532e28295b1b44394 |
| run-sessions.sh | 5a769a3ab803041429fc5069a854a03ef0d7060aaf2f0f3a6e714f72e481fa80 |
| run-log.txt | fcb1ceb0e71325fd9529be6d18f193c0e0a3606fa03151abedfa994de2b2a128 |
| usage-recompute.py | f2419a78eb23c857bb5125270cbb98d23b0f1b09131dfb87b4676b3485bffde1 |
| usage-recompute.json | 89cf78223d62042c95d7c915214e1b5f21c55d5f61002d5b1929b4707b6b5050 |
| bench-output.json | f85309f579650a9259efa111592ae5538e5c629352bc24efa7df1d2e4468281a |
| read-counterexamples.json | 4b3ce511098d21abc54ec23ed02d883d574eb74eaeb671b847d11b537a60d977 |
| claim-receipt.md | 20f34c4c6868af761d21fe98e9814e953d632f8f9a90878a7847f65890f8afd3 |
| evidence-hashes.txt（answers/prompts/sessions 全量清单） | 2c68d24e59bb4d8632b9814ff7f56dd857238a6e79306894d10af56a2a0428d8 |

局限：每格 n=1（共 8）；单机单模型；provider 缓存顺序混杂未完全消除（已单列）；A/B 机制段长度差 +50 token（设计内）。

## 9. 接棒

本棒 Executor 完成 S-1797329714025-2cba4a5c 全部工作并交 `executor_ready_for_review`；下一棒为独立 Reviewer（同版复验）；随后独立 Adjudicator。关单后：task_id=T-1797329714013-2c0b266c，下一棒为原主理人，复核集成，暂不切生产。未合并、未推送、未部署。
