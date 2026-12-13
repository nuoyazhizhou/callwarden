# Stage1 提取：B4-skillpkg-rustgap

处理文件数：25（.design/skillpkg-guard/ 19 个 + .design/rust-gap-write-audit-read/ 6 个）

## 已处理文件

- .design/skillpkg-guard/requirements-brief.md
- .design/skillpkg-guard/ac-map.md
- .design/skillpkg-guard/contracts.md
- .design/skillpkg-guard/design-gate.md
- .design/skillpkg-guard/symbol-anchor.md
- .design/skillpkg-guard/flowchart.md
- .design/skillpkg-guard/mindmap.md
- .design/skillpkg-guard/task-map.md
- .design/skillpkg-guard/change-log.md
- .design/skillpkg-guard/evidence/smoke.md
- .design/skillpkg-guard/evidence/AC-01.md
- .design/skillpkg-guard/evidence/AC-02.md
- .design/skillpkg-guard/evidence/AC-03.md
- .design/skillpkg-guard/evidence/AC-04.md
- .design/skillpkg-guard/evidence/AC-05.md
- .design/skillpkg-guard/evidence/AC-06.md
- .design/skillpkg-guard/evidence/AC-07.md
- .design/skillpkg-guard/evidence/AC-08.md
- .design/skillpkg-guard/evidence/scan-code-review.md
- .design/rust-gap-write-audit-read/requirements-brief.md
- .design/rust-gap-write-audit-read/contracts.md
- .design/rust-gap-write-audit-read/ac-map.md
- .design/rust-gap-write-audit-read/task-map.md
- .design/rust-gap-write-audit-read/symbol-anchor.md
- .design/rust-gap-write-audit-read/evidence/closure-evidence.md

## 功能点

| 功能点 | 状态 | 来源文档 | 备注/证据 |
|---|---|---|---|
| 技能包结构自检器 `skills/_shared/check_skill_packages.py`（五类检查 + 三态退出码 0/2/64，REQ-01 主功能） | 已实现 | .design/skillpkg-guard/requirements-brief.md；evidence/scan-code-review.md；evidence/AC-01.md | 覆盖矩阵 6 张合同卡全实现；AC-01 真实三包正例 passed（批 A 14 nodeid 全 passed） |
| SKILL.md frontmatter 检查（name 与目录名一致 / description 非空 / 必须有 frontmatter / 跨包 name 唯一，AC-02） | 已实现 | .design/skillpkg-guard/ac-map.md；evidence/AC-02.md | 3 个 required nodeid 全 passed |
| references 引用完整性检查 + 安装期注入文件 cw-gates.md 双向豁免（AC-03，F-A1 修正后成立） | 已实现 | .design/skillpkg-guard/ac-map.md；symbol-anchor.md；evidence/AC-03.md | 3 个 required nodeid 全 passed；豁免集为显式常量并配反向断言 |
| 单一源检查：包内禁止存在 references/cw-gates.md（AC-04） | 已实现 | .design/skillpkg-guard/ac-map.md；evidence/AC-04.md | required nodeid passed |
| smoke.txt 冒烟集非注释行路径真实性检查（AC-05） | 已实现 | .design/skillpkg-guard/ac-map.md；evidence/AC-05.md | required nodeid passed |
| install.ps1 存在性 + `_shared/cw-gates.md` 注入片段检查（AC-06） | 已实现 | .design/skillpkg-guard/ac-map.md；evidence/AC-06.md | 2 个 required nodeid passed |
| 未知 CLI 参数 → exit 64 用法错误（AC-07） | 已实现 | .design/skillpkg-guard/ac-map.md；evidence/AC-07.md | 规划期标 deferred 到下批，实测已实现且 passed（批 A 全量含此例） |
| 非 UTF-8 编码文件 → READ_FAILED + exit 2 无 traceback（AC-08，CL-02 P2 缺陷修复） | 已实现 | .design/skillpkg-guard/change-log.md；evidence/scan-code-review.md；evidence/AC-08.md | fix 单 T-1795313464539-82567a30 已修；新增 `_read_text` 归一 OSError + READ_FAILED 码；2 个 required nodeid passed |
| --json 机读输出（CI 解析用） | 已实现 | .design/skillpkg-guard/contracts.md（C-05）；evidence/scan-code-review.md | `test_json_report_parsable` 通过，ok 字段与退出码同源 |
| 冒烟集第 5 项注释名实修正 + purity 守卫入集（smoke.txt r2：6 项 / 167 例，CL-03） | 已实现 | .design/skillpkg-guard/change-log.md | 用户当场确认后已执行，提交 27f13ef；实跑 167 例全绿 rc=0 |
| 检查器接入 CI 强制运行（check_ci_gates 汇总或独立 job） | 未开发 | .design/skillpkg-guard/requirements-brief.md（§5.4 open 项、§4 停车场） | 明确「本轮不接 CI，先有命令与测试」，留待下一批 |
| install.ps1 `$localGates` 包内副本回退分支清理（F-A3，AC-04 生效后成不可达死代码） | 未开发 | .design/skillpkg-guard/symbol-anchor.md；design-gate.md | 记停车场；需三包同改 + 分发影响评估，超出本 REQ 边界 |
| `_shared/` 版本号并与包内副本比对 | 未开发 | .design/skillpkg-guard/requirements-brief.md（§4 停车场） | 本轮不做，仅登记 |
| 读臂 fail-soft：fresh 库缺表时 `query_write_audit_events` 返空集而非 internal_error（`is_missing_write_audit_events_table` + `handle_query_write_audit_events` 分支化，AC-1） | 已实现 | .design/rust-gap-write-audit-read/requirements-brief.md；contracts.md（C-1）；evidence/closure-evidence.md（§3） | S0 提交 f470662；`cargo test --lib` 2455 passed / 0 failed；注意运行时生效依赖 daemon 新 binary 部署（未部署前权威 daemon 仍为旧行为） |
| 负向单测 `test_query_write_audit_events_missing_table_returns_empty`（fresh 内存库不建表断言空集） | 已实现 | .design/rust-gap-write-audit-read/symbol-anchor.md；evidence/closure-evidence.md（§3） | 落于 query_compat_handlers.rs:10138；新增 1 + 既有 5 组单测全绿 |
| daemon binary 重建 + 重启 + T2 wire 全调用（245 工具）全绿（AC-2 收口验证） | 未开发 | .design/rust-gap-write-audit-read/ac-map.md；evidence/closure-evidence.md（§5） | 文档明确「状态：待放行，未执行」——部署窗口冻结，任务保持 in_progress，evidence/t2-green.txt 未产出，AC-2 不豁免 |
| 写路径语义零变化（fs_handlers.rs 零改动，写治理表懒建/触发器/审计链不动，AC-3） | 已实现 | .design/rust-gap-write-audit-read/ac-map.md；evidence/closure-evidence.md（§2） | `git diff -- fs_handlers.rs` = 0 字节；fs_handler 家族回归 64 passed |
| diff 触面对账（改动仅限 query_compat_handlers.rs + .design/**，AC-4） | 已实现 | .design/rust-gap-write-audit-read/ac-map.md；evidence/closure-evidence.md（§2） | diff --stat 仅 2 文件，符合 envelope allowed_edit_scope；双 HEAD 登记（0dbcd7e → 70e42d1） |
| rusqlite 缺表判别 API 选型（open-01） | 已实现 | .design/rust-gap-write-audit-read/symbol-anchor.md；contracts.md；evidence/closure-evidence.md（§3） | 实施期定案：错误码粗筛（SQLITE_ERROR/Unknown）+ 错误消息表名精确比对（rusqlite 0.31 / SQLite 3.45.0），不宽匹配 |
| （执行/验证记录，无独立功能点） | - | .design/skillpkg-guard/change-log.md | CL-01 预算口径重述为「代码行 ≤200/≤150」（非功能性变更单，实测 122/46 达标） |
| （执行/验证记录，无独立功能点） | - | .design/skillpkg-guard/flowchart.md | R1 设计图：主链路 + 四条异常分支（空目录/缺引用/违反单一源/坏路径） |
| （执行/验证记录，无独立功能点） | - | .design/skillpkg-guard/mindmap.md | R1 领域概念图：检查器管什么/不管什么（Out 四项声明） |
| （执行/验证记录，无独立功能点） | - | .design/skillpkg-guard/design-gate.md | R3 设计门禁记录：方案 A（单文件 6 函数）选中，7 条缺点对抗无阻塞，准予冻结基线 |
| （执行/验证记录，无独立功能点） | - | .design/skillpkg-guard/task-map.md | R4 建单回执与追溯链；记录该轮治理停在「verdict 前一步」（snapshot_id 依赖未满足），apply/close 未执行 |
| （执行/验证记录，无独立功能点） | - | .design/skillpkg-guard/evidence/smoke.md | feature 级冒烟：冻结集 5 文件 164 例全绿 rc=0（r1 时点） |
| （执行/验证记录，无独立功能点） | - | .design/skillpkg-guard/evidence/AC-01.md ～ AC-08.md（8 个文件） | 各 AC 验收执行记录（批 A 14 nodeid 全 passed），全部判读 PASS |
| （执行/验证记录，无独立功能点） | - | .design/skillpkg-guard/evidence/scan-code-review.md | 代码审查记录：P1/P0=0，P2×1（F-01）已修，P3/P4×3 不修有据；自述为同会话程序性独立审查 |
| （执行/验证记录，无独立功能点） | - | .design/rust-gap-write-audit-read/task-map.md | 建单回执：T-1796201799946-e2c41a07，3 steps 串行 S0→S1→S2，daemon 实测回填（status=open / workflow=queued 时点） |
