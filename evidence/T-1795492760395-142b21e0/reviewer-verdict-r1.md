# 独立评审记录 R1 —— T-1795492760395-142b21e0

- 评审官：柯明察（callwarden-alm-reviewer-t1795492760395-r1 / inst-reviewer-t1795492760395-r1-9ef2f2 / sess-reviewer-t1795492760395-r1-9ef2f2，model hunyuan-hy）
- 派工：DSP-REV-T1795492760395-R1-20261201
- 评审版本（代码 + 合同）：commit `58b75cb` + `db6ec28`（均已在 master 血统）；task contract `TC-T-1795492760395-142b21e0` rev=1 sha256:1b04852b…c40；reviewer role contract `rcl-…-reviewer` rev=1 sha256:3e8debc9…0b
- 快照：投影 snapshot=null → 按派工采用派生值 `db6ec28`（评审时四个涉改文件在 db6ec28..HEAD 间零漂移，git log 实测）
- phase：blind_first_pass；结论：**PASS**（无 🔴；🟡×2、💭×1 全量列于下）

## 1. 治理预检

- `task next-action`（canonical workspace C:/git_work/callwarden）：lifecycle=review，workflow_status=review_pending，decision=READY，action=REVIEW，required_role=reviewer，blocking_reasons=[]，blocking_conditions=[]。✅ 与派工一致。
- assignment `A-06c8d29829f12f2a61cdb41f` → step `S-1795492760411-15181d74`（write step#1），status=queued。✅
- identity_policy=legacy_identity_v1（与派工"老卡 legacy 流程"一致）；本评审使用全新注册身份（agent.register 实测 status=registered），与 executor 无既定身份不存在 instance/session 重叠。
- lease：`L-5d99ee5686dc18e0`（role=reviewer，fencing_counter=1，token 仅会话内使用）。

## 2. 改动面与 HEAD 漂移

- `58b75cb`：新增 docs/design/hermes-signals-usage-integration-notes.md（105 行，纯文档）。
- `db6ec28`：回填 3 个文档文件各 ±4 行（deepread-borrowings / located-files / testcode-11 报告），纯文档。
- HEAD 漂移：`git log db6ec28..HEAD -- <四个涉改文件>` 零命中；db6ec28..HEAD 中触及 docs/evidence/ 的 40+ 提交均属其他任务（T-1796049599272 等），与本卡四个文件无交集。✅
- 范围纪律：两个提交共 4 个文件全部为 .md，零代码改动；未建实现卡；笔记 §6 为"借鉴含义"的证据性分析（borrow 时不能把 usage/integration 当已有能力对标），属卡目标"补全借鉴点证据基础"的范围内记录，未夹带路线图决策或实现排期。✅

## 3. 出处真实性核对（核心）

参考仓：`testcode/hermes-agent`，实测 HEAD=`31a161a6d2b9169dddf6633c096fe038e6925d0f`（与深读证据文件头 pinned commit 一致，工作树干净）。逐条核对结果详见同目录 `hermes-source-verification-r1.md`（40+ 锚点全部在真实仓库逐行/逐 grep 复核）。要点：

- usage 证伪：`add_suggestion` 全仓调用方枚举 = 定义(suggestions.py:93) + catalog(suggestion_catalog.py:130→137-139) + blueprint(skill_blueprints.py:144) + 测试(test_suggestions.py:26,102,186,204)；`source="usage"` 全仓（排除 website）仅 tests/cron/test_suggestions.py:110；`source="integration"` 零命中。✅ 与笔记结论一致。
- 声明触发流隔离：agent/background_review.py 全文件 `suggestion` 字样零命中（唯一相似文案 :560 "put the suggested …" 属拒绝重名任务提示，与 cron suggestions 无关）；tools/connectors/ 的 "suggested/suggestions" 全部是"建议连接哪些 connector"的展示语义（display.py:23,27,46、managed.py:389、targets.py:109、tool.py:62、gateway/wire.py:126），无 cron.suggestions 引用。✅
- 消费端与 store：MAX_PENDING=5@37、VALID_SOURCES@39、状态机@40-42、_current_suggestions_file@45-46、原子写 mode=0o600@76、docstring 四源语义@5-6，全部实测吻合。✅
- 生产端对照：seed_catalog_suggestions@118、add_fn 写入@137-139、CLI 触发 suggestions_cmd.py:69；register_blueprint_suggestion@133、add_suggestion@144-149、skills_hub.py:600 def/_announce_blueprint、614 调用、601-602 docstring "never auto-scheduled"。✅

发现一处锚点偏差（🟡 F1）：笔记对 website/docs/developer-guide/creating-skills.md 四源声明表引用为 :380-383，实测 :374 段落正确、表格行在 :384-387（:382=表头 `| Source | Trigger |`，:383=分隔行）。结论不受影响（四行内容实测存在且与笔记描述一致），属引用精度缺陷。

## 4. 与深读卡一致性

db6ec28 三处回填均与笔记结论一致：原"未在仓内定位（疑走插件/上游），不下结论"如实升级为"已由任务 T-1795492760395-142b21e0 于 2026-11-26 补查证伪：不适用（仓内无生产端）"，均指向 notes 文件，且保留了原声明痕迹（"原未在仓内定位"）未抹改历史。诚信声明"不杜撰"语义保持。✅

## 5. 台账核对

`cw_task_commit_ledger.json`（schema_version=1，task_commit_entries 共 218 条）实测：T-1795492760395 零命中、58b75cb/db6ec28 零命中；前置卡 T-1795466681089 亦零命中 → 属同一条 legacy 交付线的系统性缺口（该卡线先于现行台账纪律），非本卡独有。定性 🟡（不阻断本交付物，证据 provenance 另有 daemon provenance source_request_id=daemon-report-T-1795492760395-142b21e0-1786265412124 与 assignment 佐证）。修好条件见 findings F2。

## 6. 覆盖矩阵

| 改动点 | 核对方式 | 覆盖 | 缺口 |
| --- | --- | --- | --- |
| notes §1 总览表四源结论 | hermes 仓 40+ 锚点逐行/逐 grep 复核（31a161a6 pinned） | 全覆盖 | 行锚点 :380-383 偏差（F1） |
| notes §2 usage 证伪 | add_suggestion 全仓枚举 + source="usage" 全仓 grep + background_review 隔离扫描 | 全覆盖 | 无 |
| notes §3 integration 证伪 | source="integration" 全仓 grep 零命中 + connectors 全目录 suggest 扫描 + onboarding 段落 | 全覆盖 | 无 |
| notes §4 生产端对照 | catalog/blueprint 两链路 file:line 实测 | 全覆盖 | 无 |
| notes §5 消费端 | suggestions.py/suggestions_cmd.py/session_commands.py 锚点实测 | 全覆盖 | 无 |
| notes §6 借鉴含义 | 范围纪律审查（纯分析、无实现排期） | 全覆盖 | 无 |
| db6ec28 三处回填 | 与笔记结论逐条比对 | 全覆盖 | 无 |
| 台账登记 | ledger 实测 grep | 已核实缺失 | F2 |

## 7. 未覆盖路径

1. hermes-agent 上游（仓库外）是否存在 usage/integration 生产端（插件/其他分支）——本卡范围即仓内证伪，上游未验证，笔记亦如实限定"仓内无生产端"。
2. tests/cron/test_suggestions.py:110 测试未实际运行（本卡为文档情报卡，测试行为属参考仓自身，未执行 pytest）。
3. cron/quota_hold.py 的 usage 字样仅经目录级 grep 间接确认与 suggestion 无关，未逐行读取该文件。
4. 笔记引用的 hermes_cli/suggestions_cmd.py:69-70 触发行经上下文核对（def _catalog@66、import@68、seed@69），未独立追踪 /suggestions catalog 命令到该函数的完整分派链（handle_suggestions_command 分派表未逐行读取）。

## 8. Findings（全量）

- F1 🟡 citation-anchor（in_scope，owner_route=executor，blocking=false）：notes.md §1 表格（:12-17 行的声明出处列）与 §7 复核指引引用 creating-skills.md:380/381/382/383，实测四源表格行在 :384-387（:382 为表头、:383 为分隔行；:374 正确）。建议改法：将 4 处表格锚点更新为 384-387，§7 的 "374,383" 更新为 "374,387"。
- F2 🟡 ledger-gap（governance，owner_route=executor，blocking=false）：两提交未登记 cw_task_commit_ledger.json（task_commit_entries 218 条中零命中；前置卡同缺）。修好条件：按 .agents/skills/cw-task-loop/references/role-protocol.md §7 追加两条 {task_id, commit_id, status:"new_in_master", scope, note:"message 内嵌 task_id"} 条目并单独提交台账；或由主理人将"legacy 线补登记"立为治理缺口项统一处理。
- F3 💭 anchor-nit（in_scope，owner_route=executor，blocking=false）：notes §4 称测试注入/直写在 tests/cron/test_suggestions.py:186,205，实测 patch 上下文在 :204、调用在 :205（186 为 catalog 注入侧，正确）；且 tests/cron/test_suggestions.py:26 的 `_add` helper 亦为测试直写入口。可选补精确行号。

## 9. 结论

**PASS**——usage/integration 生产端证伪结论成立且出处真实可复核；回填与深读卡一致；零代码改动、范围纪律合规。无 🔴；F1/F2/F3 为非阻塞建议，已全量列明并附修好条件。
