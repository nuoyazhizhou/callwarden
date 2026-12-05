# AC-05 · 版本与消费方核对（git 对账 + 只读代码核对）

## 头部

- AC：`AC-5`（contract r3：实施基于 HEAD `03f068a` 锚点，未覆盖相邻单语义）
- REQ：`REQ-SUPERSEDE-TERMINAL`
- 承接任务：`T-1796090376982-888a4f2c`（Phase 4 tester）
- 核对时间：2026-12-01 04:33 +0800
- 当前 HEAD：`2e8d991a67d56cd183947b2f1e19dface4a0ed08`

## 命令原文

```bash
cd /c/git_work/callwarden
for c in 03f068a 1f3efd9e 9a3c79e 7971fdb 1e9c11d e513e5b 2e8d991; do
  git merge-base --is-ancestor $c HEAD && echo "$c ancestor-of-HEAD: OK"
done
git log --graph --oneline -10
git show --stat 2e8d991; git show --stat e513e5b
```

## 对账结果

| 提交 | 主题 | ancestor-of-HEAD |
|---|---|---|
| `03f068a` | REQ-LEASE-AMBIGUOUS-ACTIVE fail-closed（r3 AC-5 锚点） | OK |
| `1f3efd9e` | review WAIT 修复基点（r3 契约锚点） | OK |
| `9a3c79e` | 相邻单 review WAIT 映射 | OK |
| `7971fdb` | 本单 step#0 投影修复 | OK |
| `1e9c11d` | 本单 step#1 测试 | OK |
| `e513e5b` | 本单 AC-6 daemon claim 守卫 | OK |
| `2e8d991` | 本单 AC-6 CLI gate + 证据文档（HEAD） | OK |

提交链：`7971fdb → 1e9c11d → 6a08d60(R2 并行) → 5a047b5(R2 台账) → e513e5b → 2e8d991`。e513e5b 与 2e8d991 之间的两笔为并行单 T-1796091515334-939d4a7c（fix_defect + 台账），祖先关系成立、非本单覆盖。

本单提交范围核对：

- `7971fdb`：`next_action.rs`（投影修复）
- `1e9c11d`：`next_action_test.rs`（5 用例）
- `e513e5b`：`task_collab_lease.rs` +169（claim 守卫 + 守卫测试）
- `2e8d991`：`cli/main.py` +27、`end-to-end-evidence.md`（AC-6 附加防线 + 证据）

全部落在 contract r3 allowed_edit_scope（6 文件）内。

## 消费方只读核对

- CLI `_governance_gate`（`cli/main.py:16029` 起，2e8d991 增 superseded 拒绝臂 `E_TASK_SUPERSEDED_WRITE_FORBIDDEN`）：executor 的 `lease.acquire`/`task report` 对 workflow_status=superseded 拒绝（live 复验见 AC-06 证据 §7b'）。
- MCP 投影消费面：只读透传 `workflow_status` 标签，无第二处写门禁（沿用 r2 证据结论 + 本轮 live 投影复核）。
- `workflow_status_for` 新臂（`next_action.rs:972`）只匹配 `task_status=="superseded"`，与 `review + WAIT => review_pending` 臂互不干扰（AC-03 回归用例佐证）。

## 判读

**PASS** —— 全部锚点为 HEAD 祖先；相邻单语义未被覆盖；消费方按 r2/r3 规则判定。

## 附件

- 本文件即对账原文（命令输出全量见会话留痕）
