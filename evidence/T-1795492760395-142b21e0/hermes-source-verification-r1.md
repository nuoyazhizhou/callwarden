# 出处核对记录 —— hermes-agent 参考仓逐锚点实测（评审 R1）

- 参考仓：`C:/git_work/callwarden/testcode/hermes-agent`，实测 `git rev-parse HEAD` = `31a161a6d2b9169dddf6633c096fe038e6925d0f`（与深读证据 pinned 一致），`git status --porcelain` 干净。
- 方法：sed/grep 逐行取原文比对笔记（docs/design/hermes-signals-usage-integration-notes.md @ db6ec28）声明。✅=实测吻合；⚠️=偏差（见 F1/F3）。

## store 层（cron/suggestions.py）

| 笔记声明 | 实测 | 结果 |
| --- | --- | --- |
| docstring :5-6 声明 usage(self-improvement review)/integration(connected account) | L5-6 原文含 ``usage`` (self-improvement review), ``integration`` (connected account) | ✅ |
| VALID_SOURCES frozenset @ :39 | L39 = VALID_SOURCES = frozenset({"catalog","blueprint","usage","integration"}) | ✅ |
| MAX_PENDING=5 @ :37 | L37 = MAX_PENDING = 5 | ✅ |
| 状态机 pending/accepted/dismissed @ :40-42 | L40-42 = _STATUS_PENDING/_STATUS_ACCEPTED/_STATUS_DISMISSED | ✅ |
| _current_suggestions_file @ :45-46 | L45-46 def + return …/cron/suggestions.json | ✅ |
| 原子写 0o600 @ :73-76 | L73-76 _save_raw → atomic_json_write(…, mode=0o600) | ✅ |
| add_suggestion 定义 @ :93 | L93 def add_suggestion( | ✅ |

## 全仓枚举（grep --include='*.py' 排除 website/）

| 笔记声明 | 实测 | 结果 |
| --- | --- | --- |
| add_suggestion 调用方仅 catalog/blueprint 两处生产 | skill_blueprints.py:139(import),:144(call)；suggestion_catalog.py:124(docstring),:130(add_fn import)；tests: 26,102,186,204 | ✅ |
| source="usage" 排除 website 仅 tests/cron/test_suggestions.py:110 | 唯一命中 tests/cron/test_suggestions.py:110（其余为无关的 source="usage_api"） | ✅ |
| source="integration" 排除 website 零命中 | 零命中 | ✅ |
| tests 直写 :186,205 | :186 = seed_catalog_suggestions(add_fn=store.add_suggestion)；:204 patch / :205 register_blueprint_suggestion | ✅（F3：204 未标） |
| usage 测试函数 test_usage_source_is_consent_first_self_improvement @ :104-110 | L104 def test_usage_source_is_consent_first_self_improvement；L110 source="usage" | ✅ |

## usage 声明触发流隔离

| 笔记声明 | 实测 | 结果 |
| --- | --- | --- |
| background_review.py 对 suggestion 引用仅 :560 且无关 | 全文件 grep 'suggestion' 零命中；L558-562 上下文含 "put the suggested change in your summary"（L560，拒绝重名任务提示语） | ✅ |
| 该模块写入目标仅 memory+skill store（docstring :2-4） | L2-4 "Writes go straight to the memory + skill stores" | ✅ |
| cron/scheduler.py:1247-1268 usage_audit.jsonl | L1247 注释 + L1248-1250 _usage_audit_path → usage_audit.jsonl | ✅ |
| cron/scheduler_prompt.py:206 skill 使用计数 bump_use | L206 = from tools.skill_usage import bump_use（bump_use def 在 tools/skill_usage.py:506） | ✅ |
| cron/ 内 usage 字样均与 suggestion 无关 | 目录级 grep：jobs.py(quota window)/scheduler.py(audit)/store_health.py(disk_usage)/scheduler_prompt.py(bump)——无 suggestion 生产 | ✅ |

## integration 声明触发流隔离

| 笔记声明 | 实测 | 结果 |
| --- | --- | --- |
| connectors "suggested" 为另一语义（建议连接哪些 connector） | display.py:23 `suggested: list[str]`、:27 `"display": {"suggested": …}`、:46 `"suggested": operation.suggested`；managed.py:389 `_display_result(…, suggested: list[str], …)`；targets.py:109 "display takes connector slugs to suggest"；tool.py:62 "put slugs to suggest in 'connectors'"；gateway/wire.py:126 `suggestions: dict[str, list[str]]` | ✅ |
| connectors 全目录无 cron.suggestions 调用 | 目录 grep 'suggestion' 仅 wire.py:126（字段定义），零 cron 引用 | ✅ |
| agent/onboarding.py:183-194 connected accounts 仅 profile/隐私文案 | L183 "connected accounts." + L186-194 首次消息 profile 构建/外部查询需明示同意文案 | ✅ |

## 生产端对照（catalog/blueprint）

| 笔记声明 | 实测 | 结果 |
| --- | --- | --- |
| cron/suggestion_catalog.py:118 seed_catalog_suggestions | L118 def seed_catalog_suggestions( | ✅ |
| add_fn 写入 @ 137-139，source="catalog" | L137 rec = add_fn( / L138 title…source="catalog" | ✅ |
| hermes_cli/suggestions_cmd.py:69-70 触发 | L66 def _catalog / L68 import seed_catalog_suggestions / L69 created = seed_catalog_suggestions() | ✅ |
| cron/skill_blueprints.py:133 register_blueprint_suggestion | L133 def register_blueprint_suggestion(spec…) | ✅ |
| add_suggestion @ 144-149，source="blueprint" | L144 return add_suggestion( / L147 source="blueprint" | ✅ |
| hermes_cli/skills_hub.py:600 _announce_blueprint；614 调用；601-602 docstring | L600 def / L601-602 "never auto-scheduled … Never raises" / L614 if register_blueprint_suggestion(spec) | ✅ |

## 消费端

| 笔记声明 | 实测 | 结果 |
| --- | --- | --- |
| _fmt_pending @ :23 展示 source | L23 …({s.get('source', '?')}) | ✅ |
| accept @ :42-56 | L42 def _accept … store.accept_suggestion | ✅ |
| dismiss @ :59-64 | L59 def _dismiss … dismiss_suggestion | ✅ |
| handle_suggestions_command @ :100（CLI+gateway 共用） | L100 def handle_suggestions_command( | ✅ |
| gateway/session_commands.py:89-96 白名单（仅无参列表算读） | L89-96 _READ_ARGUMENTS 含 'suggestions': lambda arg: not arg.strip()；注释明示 accept|catalog 属写操作 | ✅ |

## 文档声明（website/docs/developer-guide/creating-skills.md）

| 笔记声明 | 实测 | 结果 |
| --- | --- | --- |
| :374 "(later) usage-pattern and integration suggestions appear" | L374 原文吻合 | ✅ |
| 四源声明出处 :380/:381/:382/:383 | grep -n 实测：表头 :382、分隔 :383、catalog :384、blueprint :385、usage :386、integration :387 | ⚠️ F1（偏差 +4） |
