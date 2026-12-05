# Reviewer Verdict R1 — T-1795466936132-6626d8c0

- dispatch_id: DSP-REV-T1795466936132-R1-20261201
- reviewer: callwarden-alm-reviewer-t1795466936132-r1 / inst-reviewer-t1795466936132-r1-29764f7d / sess-reviewer-t1795466936132-r1-29764f7d / hunyuan-hy / reviewer
- 评审日期: 2026-12-01
- 评审代码版本: snapshot 1782b51（4 提交血统全部为 master 祖先，无一剔除）；评审窗口内 master HEAD 由 3788feb 推进至 4dec942（rustfmt 卫生提交，rust_ext/src/daemon/task_collab_contract.rs，与本卡 4 个涉改文件零交集，1782b51..HEAD 涉改文件漂移复核为零）
- 合同: TC-T-1795466936132-6626d8c0 rev=1 sha256:62c913ba…4af6b5e；role contract rcl-…-reviewer rev=1 sha256:3e8debc9…ef34f0b（与实时投影一致）
- 治理预检: task next-action → review_pending / READY / REVIEW / reviewer / blocking_reasons=[]，assignment A-9ceb11eef34bccb022634132 → step S-1795466936135-664b0164

## 评审 diff 面（git show --name-only 实测）

| commit | 主题 | 涉改文件 | 血统 | 备注 |
| --- | --- | --- | --- | --- |
| d249cc4 | feat(db) FTS5 索引与检索查询面（主体） | db/db_base.py, db/db_sessions.py, db/schema.py, tests/test_db_risk.py | master 祖先 | commit message 任务号为兄弟卡 T-1795451994831-9b38450c |
| 73461df | fix(db) 中文子串检索失效 | db/db_sessions.py, tests/test_db_risk.py | master 祖先 | 本卡 |
| ec08583 | test(db) 高亮与 limit 查询面契约 | db/db_sessions.py, tests/test_db_risk.py | master 祖先 | 本卡 |
| 1782b51 | test(db) 幂等迁移与旧库回填单测 | tests/test_db_risk.py | master 祖先 | 本卡 |

派工预估的 tests/test_fts5_search.py / tests/test_p29_fts_rebuild.py 不在本卡 4 提交涉改清单（归属 e7af810 性能线 / 1e86dbd P1 线的更早提交）；本卡真实测试面为 tests/test_db_risk.py。

## AC 核销表

| AC | 结论 | 证据 |
| --- | --- | --- |
| AC1 FTS5 虚拟表（unicode61，中英文） | ✅ 满足（含 🟡 残留） | sessions_fts/messages_fts 外部内容表（content=tasks/task_events），tokenize='unicode61'（schema.py d249cc4）。英文走 FTS MATCH+bm25；连续 CJK 由 73461df 分流 LIKE 子串路径（unicode61 不切分 CJK，子串匹配必须走 LIKE——修法带 ESCAPE '\\' 转义 %/_/\，有回归测试）。中文命中依赖主表 LIKE 扫描，代价与限制见 F2/F5 |
| AC2 触发器同步（插入/更新/删除） | ✅ 满足 | 6 触发器齐全（两表 × ai/ad/au，schema.py）。UPDATE 采用 delete+insert 对（外部内容表标准做法，无重复索引）。test_session_fts_triggers_sync_insert_update_delete 覆盖 tasks 的 insert/update/delete + task_events 的 insert/delete |
| AC3 搜索 RPC 复用既有查询面，不新增 MCP 工具，limit/高亮 | ✅ 验收条款满足（含 🟡 相邻缺口） | 查询面为 db/db_sessions.py 三入口（search_sessions/search_messages/search_sessions_and_messages）；limit 收敛 [1,100]（_clamp_limit）；高亮 FTS 路径 snippet()、LIKE 路径 _manual_snippet，均有契约测试（ec08583）。4 提交未触及任何 MCP/server/CLI 注册面——"不新增 MCP 工具"满足。🟡：全仓生产代码对 search_* 零调用方（见 F1） |
| AC4 迁移幂等 + 旧库升级可检索 | ✅ 满足（含 💭 措辞偏差） | ensure_session_fts_schema：CREATE IF NOT EXISTS + 仅首次新建时 rebuild 回填；1782b51 强化单测：三次执行幂等、历史行（含中文）回填可检索、幂等后新行触发器仍同步。💭：AC 括号"schema 版本号递增"未字面满足，实现沿用 ensure_pki_schema 辅助 schema 策略不 bump SCHEMA_VERSION（bump 单侧会破坏 Rust RUST_SCHEMA_VERSION ABI 契约），幂等验收本身达成，见 F4 |

## 测试复跑（canonical 根，C:/Python314/python.exe）

1. `python -m pytest -q tests/test_db_risk.py -k fts` → **7 passed**（100%）
2. `python -m pytest -q tests/test_fts5_search.py tests/test_p29_fts_rebuild.py` → **15 passed**（派工点名文件，归属更早提交，与本卡相关但不属本卡 diff，一并复跑确认回归面无破坏）
3. `python -m pytest -q tests/test_db_risk.py`（全量） → **37 passed**

行为级手工轮回（插入→搜索→更新→搜索→删除→搜索）原计划以内联脚本对 temp 库执行，**被会话沙箱拦截（临时目录写入），未以独立脚本执行**；替代证据为独立复跑的 `test_session_fts_triggers_sync_insert_update_delete`（同一触发器链路：insert 命中 → update 后旧词失效新词命中 → delete 后不再命中），并如实声明该替代与本局限。

## 覆盖矩阵

| 改动点 | 调用方 | 覆盖 | 缺口 |
| --- | --- | --- | --- |
| SESSION_FTS_DDL + ensure_session_fts_schema | db/db_base._init_schema（d249cc4 挂接，Rust 路径与兼容路径两处） | 幂等/回填/降级单测（1782b51、d249cc4） | 首建 rebuild 失败的恢复路径无测试（F2）；CodeGraphDB._init_schema 全链路（Rust storage 分支）未运行验证，仅静态确认挂接点 |
| sessions_fts 触发器 ×3 | tasks 全部写入路径 | insert/update/delete 单测 | 无（tasks 三向均有直接断言） |
| messages_fts 触发器 ×3 | task_events 写入路径 | insert/delete 单测 + LIKE 转义回归 | **task_events 的 UPDATE 触发器（messages_fts_au）无任何直接测试**（grep UPDATE task_events 零命中） |
| search_sessions / search_messages / 合并入口 | 生产调用方：零（仅 tests） | 契约测试：中英文命中、limit、高亮定位、合并双段独立 limit、CJK 子串、LIKE 转义、无索引降级、操作符剔除 | 生产 RPC/CLI 接线缺失（F1，相邻） |
| build_match_query | search_* 两入口 | 操作符剔除单测 | 空 query → 返回 [] 的搜索层级行为未被直接断言（代码路径平凡） |

## Findings（无 🔴）

- 🟡 F1 [db/db_sessions.py:search_* | scope=adjacent_defect | introduced_by_change=false | owner_route=planner | blocking=false] AC3 字面"提供搜索 RPC"在仓库中不存在主语：search_sessions/search_messages/search_sessions_and_messages 在非测试代码中零调用方（grep 全仓验证），4 提交未触及任何 RPC/CLI/MCP 注册文件，合同 allowed_edit_scope（db/db_sessions.py、db/schema.py、tests/）本身不含 RPC 层文件——planner 冻结 scope 与 objective 措辞存在内在张力。查询面当前仅测试可达。证据：Grep search_sessions 非测试零命中；git show --name-only 四提交文件清单。建议：主理人核对后续接线范围（哪个 RPC/CLI 面消费 db_sessions 三入口），或在后续计划修订中明确"查询面先行、接线另卡"的口径。
- 🟡 F2 [db/schema.py:ensure_session_fts_schema | scope=in_scope | introduced_by_change=true | owner_route=executor | blocking=false] 部分失败状态可致索引永久空：executescript 建 FTS 表成功后若 rebuild 抛 OperationalError，函数吞错返回 False；下次调用 fts_before 已含表名 → 跳过 rebuild → 索引永久空，而 fts_available() 返回 True → 英文查询静默 0 命中（中文走 LIKE 不受影响）。证据：schema.py 尾段 try/except 逻辑（fts_before 先于 executescript 采集）。触发条件：首建时磁盘/锁异常。修好条件：rebuild 失败时 DROP 本次新建的 FTS 表（或持久化 rebuild 完成标记），保证下次调用重试 rebuild。
- 🟡 F3 [治理 | scope=governance | owner_route=executor | blocking=false] 台账缺口：cw_task_commit_ledger.json 中 4 提交 grep 零登记；本卡 3 提交（73461df/ec08583/1782b51）无台账行，d249cc4 的任务号写在兄弟卡 T-1795451994831-9b38450c 下。本卡无 evidence 目录（本轮由 reviewer 新建）。延续 legacy 线系统性缺登记口径，建议统一补登记项（4 commit_id → task_id 映射行 + evidence 目录回填）。
- 💭 F4 [db/schema.py | scope=in_scope | owner_route=planner | blocking=false] AC1 括号"迁移幂等（schema 版本号递增）"未字面满足：实现不 bump SCHEMA_VERSION，理由是与 Rust RUST_SCHEMA_VERSION/abi_contract 的 ABI 契约（单侧 bump 会破坏校验），且 Rust 侧 canonical_schema_sql 为编译期内嵌。幂等验收（重复执行不报错、不清数据）已达成并测试。属以更强约束替代字面条款，建议主理人核对合同措辞口径，非实现缺陷。
- 💭 F5 [db/db_sessions.py:_manual_snippet | scope=in_scope | owner_route=executor | blocking=false] LIKE 路径手工高亮在"同一片段窗口内存在重复子串且更早出现"时会高亮错误位置（fragment.replace 取首个出现）；CJK 查询无 bm25 排序（退化为 updated_at 排序）。均为低危体验问题，不影响正确性验收。
- 💭 F6 [scope=governance | owner_route=planner | blocking=false] d249cc4 触碰 db/db_base.py：不在本卡 allowed_edit_scope，但该提交归属兄弟卡且为 _init_schema 挂接所必需；记录供主理人对账，非本卡缺陷。

## 未覆盖路径

1. task_events 的 UPDATE 触发器（messages_fts_au）——无任何直接测试。
2. ensure_session_fts_schema 首建 rebuild 失败后的恢复路径（F2 描述的状态）。
3. CodeGraphDB._init_schema → ensure_session_fts_schema 的端到端链路（单测用裸 DDL temp 库；Rust storage 分支挂接仅静态确认，未运行验证）。
4. 生产 RPC/CLI 层对 search_* 的调用——不存在，属 F1 相邻缺口。
5. 行为级手工轮回独立脚本——沙箱拦截未执行，以复跑的触发器轮回单测为替代证据。
6. daemon 侧（Rust）对 sessions_fts 的任何消费——零引用（预期：索引纯 Python 侧消费）。

## 结论

无 🔴 blocker；🟡 F1（相邻接线缺口，owner=planner）、F2（低概率健壮性，owner=executor）、F3（治理台账，延续 legacy 口径）不阻止本卡交付。**PASS**，findings 全量随 verdict 提交。
