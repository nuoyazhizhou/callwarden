# Reviewer Verdict R1 — T-1795492756996-4996aaf8

- dispatch_id: DSP-REV-T1795492756996-R1-20261201
- 评审版本：54284cb + 7c9e245 + 31614ae（三提交均经 `git merge-base --is-ancestor` 确认在 master 血统）
- 合同：TC-T-1795492756996-4996aaf8 rev=1 sha256:85454c6b…2b6a；reviewer role contract rcl-…-reviewer rev=1 sha256:3e8debc9…4f0b（与实时投影一致）
- snapshot：投影 null → 派生值 `31614ae`
- 评审身份：callwarden-alm-reviewer-t1795492756996-r1 / inst-reviewer-t1795492756996-r1-66694b3a / sess-reviewer-t1795492756996-r1-66694b3a / hunyuan-hy / reviewer（全新注册，与 executor 无共享）
- 结论：**PASS**（无 🔴；🟡×2、💭×2，列全如下）

## 1. 修复正确性核验（核心）

**report 提前校验**（7c9e245，task_collab_lifecycle.rs L490-502，评审版实测 L496）：
- 条件 `next_status == "review" && (evidence_path.is_empty() || evidence_hash.is_empty())` → `E_REPORT_EVIDENCE_REQUIRED`，message 含「补带 evidence_path/evidence_hash 的 task.report（生成新 request_id）后重试」恢复指引。
- 只在终态 report（任务将进 review）触发：failed report 创建 fix_defect → next_status=in_progress 跳过；中间步骤 report → in_progress 跳过。成功路径与过程性 report 语义未变，与「只在原本会死锁的路径提前拒绝」目标一致。
- guard 位于 `UPDATE tasks SET status` 与 `reported` event 写入之前；同事务内更早的 step UPDATE/change_audit 写入因 Err 返回触发 Transaction drop 回滚，无持久化。测试 1 断言任务保持 in_progress + 零 reported event 实证。
- 字段集与 handoff 必需集一致：handoff 侧 `text_field` 硬性要求 report_request_id/evidence_path/evidence_hash 非空（E_HANDOFF_STRUCTURED_REQUIRED）并对最近一条 `reported` event（ORDER BY event_id DESC LIMIT 1）做三元组相等校验；report 侧 guard 恰好覆盖其中可为空的两个字段，request_id 由 report 落库自证。无少校验（仍可死锁）也无多校验（误拒合法 report）。

**handoff 侧一致性**（L1383-1395，实测 L1388）：原 report 证据为空 → 新码 `E_HANDOFF_REPORT_EVIDENCE_MISSING`（message 指明根因 request_id 与恢复路径）；双方非空不一致 → 保留 `E_HANDOFF_REPORT_PROVENANCE_MISMATCH` 原语义。错误码契约仅新增、不改既有语义，与设计文档 §5.2 一致。

## 2. 测试真实性核验

- 通读 +299 行断言本体：测试 1（`test_report_requires_evidence_when_entering_review_and_recovers_via_rereport`）断言错误码、message 恢复指引子串、任务状态未推进、**零 reported event**、恢复路径（补证据重报新 request_id → review → handoff 成功）。测试 2（`test_handoff_missing_report_evidence_reports_recovery_path`）以 UPDATE task_events 模拟历史空证据落库，断言细分码 + 指引 + 恢复成功。既有 4 处进 review 的 report 调用补齐 evidence。
- **独立复跑**（本评审官执行，canonical 根）：`cargo test --manifest-path rust_ext/Cargo.toml --lib task_collab` → **221 passed / 0 failed**（HEAD，含两个新测试均 ok，原始输出见 test-output-r1.log）。executor 声称 187/0@7c9e245，HEAD 因后续合法提交（含 1a1c2b6 新增测试）增至 221；187@7c9e245 精确点未复跑（未验证项，见 §5）。

## 3. 文档一致性

54284cb 方案、7c9e245 实现、31614ae 最终记录三方一致：§6.1 改动点行号（L490-502/L1383-1395）、测试名、2 个负面测试与 4 处补齐逐条对上；§2 校验点行号对基线 e26f7fc（已确认存在）抽查 L142-149/L242-247 一致；§5.2 错误码语义与实现一致；§5.7 风险与回滚如实。§5.1「CLI 无需逻辑改动」抽查成立（cli/main.py L3940-3945 evidence-path/hash 参数透传，daemon 错误结构化返回）。

## 4. HEAD 漂移

`git log 31614ae..HEAD` 涉改两文件仅 1a1c2b6：target_file 白名单 split 集合加 `'+'`（L286），不触及 evidence guard（L490-502）与 handoff provenance（L1383-1395），语义无破坏。本结论对 HEAD（3788feb）适用。

## 5. 覆盖矩阵

| 改动点 | 调用方/影响 | 覆盖 | 缺口 |
|---|---|---|---|
| report guard E_REPORT_EVIDENCE_REQUIRED | executor 终态 report；CLI task report 透传 | 测试 1 全断言链；221/0 回归 | 过程性 report 不带 evidence 的显式接受断言缺失（F2）；CLI e2e 错误回显未实测 |
| handoff 细分 E_HANDOFF_REPORT_EVIDENCE_MISSING | executor handoff 撞历史空证据 | 测试 2 全断言链 + 恢复路径 | step_id 同时不匹配的组合下错误信息精度（F4/💭） |
| 既有 4 处 report 调用补 evidence | 测试基线适配 | 221/0 全绿 | — |
| 文档三方一致性 | — | 逐条核对（§2/§5/§6） | executor 187@7c9e245 未精确复跑 |
| HEAD 漂移 | guard/handoff 区域 | 1a1c2b6 diff 复核不相关 | — |

## 6. Findings（daemam 3 字段折叠，subject 含 owner_route 标记）

- 🟡 F1 [owner_route=executor][adjacent_defect][introduced_by_change=true] 台账登记缺失：cw_task_commit_ledger.json 的 task_commit_entries（218 条）与 known_commits 对本卡三提交零命中（短/长 hash 与 task_id 子串均无）。违反 role-protocol §7 交付纪律。**不阻塞**：git 血统 + commit message 内嵌 task_id 已提供追溯。修好条件：补登记 {task_id, commit_id, status:new_in_master, scope, note}×3 并单独提交台账 commit。
- 🟡 F2 [owner_route=executor][in_scope] 设计文档 §5.6 测试计划第 4 项（过程性 report 不带 evidence 仍被接受）无显式测试落地，§6 未声明该项未覆盖。guard 条件使行为结构性成立且回归全绿，属计划承诺与交付的未声明缺口。修好条件：补一条中间步骤 report 不带 evidence 被接受且任务保持 in_progress 的断言，或在 §6 如实标注该项由 guard 条件结构性覆盖。
- 💭 F3 [owner_route=executor][in_scope] E_HANDOFF_REPORT_EVIDENCE_MISSING 分支位于组合 mismatch 判断内部：step_id 同时不匹配且原 report 证据为空时，报错只谈证据缺失；恢复指引仍可达（重报+正确三元组），边缘组合下信息略欠精确，可选修。
- 💭 F4 [owner_route=executor][in_scope] 7c9e245 提交信息称「拒绝发生在任何状态写入之前」，实际 guard 位于同事务内 step UPDATE/change_audit 写入之后，靠事务回滚保证无持久化。行为正确（测试 1 实证），仅为措辞精度，可选修（订正 commit/文档表述）。

**相邻已知缺口（不阻塞、未越界）**：task_contract_bootstrap bridge 对带 Role Contract 任务 fail-closed 不可用——本卡未声称修复，文档 §4 如实定性为「非死锁恢复通道」，符合卡目标边界，留待后续卡处理。无 evidence 目录（legacy 卡，daemon provenance source_request_id=daemon-report-…-1786265412114）：验收证据由本轮本目录重建。

## 7. 未覆盖路径

1. 过程性 report（任务保持 in_progress）不带 evidence 的显式接受测试（F2）。
2. CLI/MCP 端到端对 E_REPORT_EVIDENCE_REQUIRED / E_HANDOFF_REPORT_EVIDENCE_MISSING 的实际回显呈现——仅代码面确认透传结构，未端到端实测。
3. 187 passed@7c9e245（executor 原始声称）未在 7c9e245 精确 commit 复跑；以 HEAD 221/0 独立复跑替代，drift 提交与 guard 无关。
4. bootstrap bridge fail-closed 行为本身未复测（超本卡范围，采信文档定性）。

## 8. 治理记录

- lease：L-f6cd11c0f786cae1（reviewer，fencing=1），verdict+handoff 后释放。
- verdict request_id：req-review-t1795492756996-r1-b7c2d4a1（以实际提交为准）。
- 本评审官未 apply/close/supersede；未改任何代码文件；未动 WIP。
