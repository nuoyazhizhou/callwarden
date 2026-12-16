# AC4 隔离核对证据：apply/close 门禁的旧 PASS 放行风险

- 任务卡：T-1797288387879-2e7ae880（step S-1797288387893-2f573434）
- 核对基线：`499d19cdcabf8f5929d6db39b62f2ed3e9376a8b`（隔离工作树 HEAD）
- 核对对象：`rust_ext/src/daemon/task_collab_lifecycle_apply.rs`（**不在本卡白名单，未做任何改动**）
- 核对日期：2026-12-14
- 结论：**风险确认存在**。按卡要求「保留证据、阻断并单独重规划」处理，本卡不越权修改。

## 1. 风险定位（精确行号，基线 499d19cd）

`require_verdict_or_waiver`（第 18-58 行）是 review 态 apply/close 的 verdict 门禁：

```rust
// task_collab_lifecycle_apply.rs:27-39
let pass_verdicts: i64 = tx
    .query_row(
        "SELECT COUNT(*) FROM task_verdict_events \
         WHERE task_id = ?1 AND overall = 'pass'",
        params![task_id],
        |r| r.get(0),
    )?;
if pass_verdicts > 0 {
    return Ok(None);   // ← 有任意历史 pass 即放行
}
```

调用点（两处，apply 与 close 共用同一门禁）：

- `task_collab_lifecycle_apply.rs:183`（apply 路径）
- `task_collab_lifecycle_apply.rs:388`（close 路径）

## 2. 风险机理

门禁只统计 `overall='pass'` 的**原始行数**，存在三个缺口：

1. **不区分已被裁决退回消费的旧 PASS**：REQ-15 事件链（24169 PASS → 24172
   adjudicator_returned → 24180 整改上报 → 24183 交回 reviewer）之后，旧 PASS
   仍留在 `task_verdict_events` 且 `overall='pass'`。任务因整改上报回到 review
   态时，`require_verdict_or_waiver` 依旧计数 >0 并放行 apply/close。
2. **不校验 verdict 是否为当前有效轮次**：未与 `next_action` 侧的
   `read_effective_verdicts`/`review_verdict_provenance_ok` 对齐（不校验
   snapshot/manifest/workspace/step provenance，也不看 verdict 是否为最新）。
3. **使用原始 overall 而非 normalization 投影**：与评估器的
   `normalized_overall` 语义存在偏差空间。

## 3. 可达路径（与 REQ-15 链条耦合）

1. Reviewer 提交 PASS（入账，`overall='pass'`）；
2. Adjudicator 裁决退回（任务 → in_progress，创建 fix_defect 整改 step）；
3. Executor 完成整改并 report（全部 step done → 任务回到 **review** 态）；
4. 此时旧 PASS 仍在账上。若直接发起 `task.apply`/`task.close`（跳过新一轮
   Reviewer verdict），`require_verdict_or_waiver` 计数旧 PASS >0 → 放行。

即：本卡修复的 next_action 投影（旧 PASS 消费后 → READY/REVIEW）与
apply/close 门禁（旧 PASS 计数 >0 → 放行）**不一致**，后者仍可能依据旧 PASS
放行 accept/close。

## 4. 处置（按卡要求）

- **不修改** `task_collab_lifecycle_apply.rs`（超出白名单
  `next_action.rs;next_action_test.rs`）。
- 本证据文件即为「保留证据」交付。
- **阻断并单独重规划**：建议另开治理卡，最小修复方向为
  `require_verdict_or_waiver` 在计数时排除已被 `adjudicator_returned` 整改
  闭环消费的 PASS（可复用本卡在 `next_action.rs` 新增的
  `pass_verdict_has_completed_remediation` 同型检测：done 的 fix_defect step
  metadata `source_outcome='adjudicator_returned'` 且 `source_verdict_id` 匹配
  + reported + handoff_structured 回 reviewer 三段持久化事件链），或改为只认
  `read_effective_verdicts` 的当前有效投影。
- 在上述重规划完成前，review 态 apply/close 不得依据已退回的旧 PASS 放行——
  该约束需在验收/裁决环节人工把关（本卡报告将以 BLOCKED finding 上报）。

## 5. 本卡修复与 AC4 的边界

- 本卡修复（`next_action.rs`）只保证**派工投影**不再被旧 PASS 遮蔽：
  消费后的旧 PASS → READY/REVIEW；新独立 PASS → READY/ADJUDICATE。
- 本卡**不**改动 apply/close 门禁；AC4 的「接受与 apply/close 不会依据旧 PASS
  放行」在当前基线**只能部分满足**（投影侧满足，门禁侧不满足），
  差异与证据如上，交独立 Reviewer/Adjudicator 裁定是否阻断验收或另行开卡。
