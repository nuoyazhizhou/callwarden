# T-1796102750284-57abfb81 · REQ-GATE-OBS-2A · 验收取证（tester）

- 取证人：tester-gate-tests（callwarden-alm-tester，独立验收身份）
- 取证时间：2026-12-01（HEAD 3788feb 会话内）
- 验收对象：AC-1..AC-4（.design/cli-gate-direct-tests/ac-map.md）
- 判定：**AC-1 PASS ｜ AC-2 PASS ｜ AC-3 PASS ｜ AC-4 PASS**（无 FAIL / N/A / BLOCKED）

---

## 1. 环境指纹

- 仓库：`C:/git_work/callwarden`（canonical）
- `git rev-parse HEAD`（取证执行时）= `3788febbd2beed5055847ef7e98066527ea8d880`（3788feb）
- 提交链：2e8d991（基线）→ 84fc7a1（实施，tests +90）→ 3788feb（证据落盘）
- OS：Windows（pytest platform win32）｜ Python 3.14.3 ｜ pytest 9.0.2（pluggy-1.6.0, timeout-2.4.0, xdist-3.8.0）
- 工作树在途改动：3 个 M 文件（`rust_ext/src/daemon/task_collab_contract.rs`、`deliverables/software-company/server_authority_residue_audit.json`、`AGENTS.md`）——派工已登记的历史遗留，均不属于本单改动文件集（`tests/test_cli_governance_gate.py`、`.design/cli-gate-direct-tests/`），对相关改动文件零漂移。

## 2. 命令原文（可直接复制复现）

```
cd /c/git_work/callwarden
py -3 -m pytest tests/test_cli_governance_gate.py -v   # 独立复跑 1（输出：tester-pytest-standalone.txt）
py -3 -m pytest tests/test_cli_governance_gate.py -q --junitxml=tester-junit.xml   # 独立复跑 2（junit 解析源）
sha256sum .design/cli-gate-direct-tests/evidence/end-to-end-evidence.md
git show 84fc7a1 --stat
git diff 2e8d991..HEAD --stat
grep -c "^FAILED\|^ERROR" .design/cli-gate-direct-tests/evidence/pytest-full-run1.txt
grep -n "test_cli_governance_gate" .design/cli-gate-direct-tests/evidence/pytest-full-run1.txt
# task.events 权威在案（daemon RPC，只读）：
py -3 -c "... HttpDaemonRpcClient.get_instance().call('task.events', {'task_id': 'T-1796102750284-57abfb81'}) ..."  # → tester-task-events.json
git show HEAD:.design/cli-gate-direct-tests/evidence/end-to-end-evidence.md | sha256sum
```

## 3. AC-1 判定：PASS

- 陈述：superseded 投影 + executor 语义（role=None / role="executor"）× `"lease acquire"` / `"task report"` 调 `cli_main._governance_gate` → reason 非 None、`code=E_TASK_SUPERSEDED_WRITE_FORBIDDEN`、`workflow_status=superseded`，直接 import 无 daemon 端到端。
- 覆盖用例（junit 脚本解析，非手写）：
  - `tests.test_cli_governance_gate::test_gate_blocks_executor_on_superseded_task[lease acquire]` — passed
  - `tests.test_cli_governance_gate::test_gate_blocks_executor_on_superseded_task[task report]` — passed
  - `tests.test_cli_governance_gate::test_gate_superseded_rejection_reads_blocking_reasons_list` — passed（blocking_reasons 复数变体透传）
  - 注：parametrize 两项各自内部循环 role∈{None,"executor"}，共 4 组合，符合 ac-map「2 通道标签 × 2 role 组合」人工判据。
- 结论：required nodeid 全 passed，断言覆盖 code / workflow_status / message 通道标签 / blocking_reason 透传。✓

## 4. AC-2 判定：PASS

- 陈述：superseded + 内置哨兵，`role="reviewer"` / `role="independent_reviewer"` → 返回 None 且哨兵未触发（本地短路先于投影查询）。
- 覆盖用例：`tests.test_cli_governance_gate::test_gate_allows_reviewer_on_superseded_before_projection_query` — passed。
- 断言实质：哨兵替身 `call()` 一旦被调用即 append 方法名；4 组合（2 role × 2 通道）全部返回 None 且 `queried == []` 双重断言通过 → :16055-16057 role 本地短路先于 `task.governance_projection.get`。哨兵挂载点与生产 import 位置一致（reviewer info finding 已确认当前实现下有效）。✓

## 5. AC-3 判定：PASS

- 既有 11 用例零修改：`git show 84fc7a1 --stat` = `tests/test_cli_governance_gate.py | 90 +++...`，**1 file changed, 90 insertions(+), 0 deletions(-)**——纯新增插入，既有行零改动（0 删除即不存在对既有用例的修改/重写）。
- 单文件复跑：15 collected / 15 passed / rc=0（含既有 11 项全绿）。
- 全量回归（83 项历史红）采信口径（复述 reviewer 裁决 V-049e09fd1d02970c0db59162，major finding 附条件采纳）：
  1. **结构性论证**：本单 diff 零生产代码改动（见 AC-4），生产代码与基线 2e8d991 完全一致；新增仅测试函数，monkeypatch 为 function-scoped 自动还原，不影响其他文件收集与执行。
  2. **抽样独立复跑**：`pytest-standalone-repro.txt` 在独立进程中复现 `test_task_close_gate.py` 等同批失败。
  3. **日志对账（本轮 tester 独立复核）**：`grep -c "^FAILED\|^ERROR"`（pytest-full-run1.txt）= **83**，与 executor 计数及 reviewer 裁决口径一致；`grep "test_cli_governance_gate"` 在失败行中**零命中**——目标测试文件在全量跑中零失败。
  4. 结论：83 项红均为历史基线红（E_REPORT_EVIDENCE_REQUIRED / E_WORKSPACE_ROOT_REQUIRED 等 daemon 策略漂移），与本单改动无关；本单 contract 禁止修改他人用例。按该口径 AC-3 PASS，未重跑 76 分钟全量（reviewer 已裁决采信）。✓

## 6. AC-4 判定：PASS

- `git rev-parse HEAD` = 3788feb（实施基于 2e8d991，链路完整）。
- `git diff 2e8d991..HEAD --stat`：
  ```
  .design/cli-gate-direct-tests/evidence/end-to-end-evidence.md   |  55 +
  .design/cli-gate-direct-tests/evidence/pytest-full-run1.txt     | 4247 +
  .design/cli-gate-direct-tests/evidence/pytest-standalone-repro.txt |  37 +
  tests/test_cli_governance_gate.py                               |  90 +
  4 files changed, 4429 insertions(+)
  ```
  仅触及目标测试文件 + contract 声明允许的 `.design/cli-gate-direct-tests/evidence/` 目录，**生产代码零改动**。✓

## 7. audit 步 evidence_hash 更正链核验

- daemon `task.events`（T-1796102750284-57abfb81，8 events，dump 见 tester-task-events.json）：
  - **event 19465**（step#1 audit report）：`evidence_hash = "HASH_PLACEHOLDER"`（误传占位符；其更正事件 reason 中引用前次请求号 req-ba22ea994ee3）。
  - **event 19467**（权威更正）：`evidence_hash = "d53bd79f22552e79883fa003dc837ca1bd9856c5c511a1ca349200c778185f5d"`，`evidence_path = .design/cli-gate-direct-tests/evidence/end-to-end-evidence.md`。
- 独立复算三重一致：
  1. `sha256sum end-to-end-evidence.md`（工作树）= `d53bd79f2255…185f5d` ✓
  2. `git show HEAD:.design/…/end-to-end-evidence.md | sha256sum` = `d53bd79f2255…185f5d` ✓（工作树与提交 3788feb 内容一致）
  3. 与 event 19467 权威哈希逐字符一致 ✓
- 备注：派工所述更正请求号 req-f80a32cb75b8 在本地 journal（`cw journal list --task-id`）与 .design 目录检索零命中，未能在可用 CLI/ledger 面上独立取证该请求号本身；但更正链**实质内容**（HASH_PLACEHOLDER → 权威 sha256 → 独立复算一致）已通过 event 19465→19467 + 双路 sha256sum 完整闭环，不影响验收结论。

## 8. 六条件判据逐条结论（单文件批次）

| # | 条件 | 结论 |
|---|---|---|
| 1 | run_revision == 执行 HEAD == 3788feb；code_revision=84fc7a1 经 `git show` 可验证；相关改动文件（tests/test_cli_governance_gate.py、evidence 目录）工作树零漂移（3 个 M 文件均在文件集之外，历史遗留） | ✓ |
| 2 | required nodeid 全部 passed（15/15，junit 脚本解析，清单见 §9） | ✓ |
| 3 | junit `failures=0 errors=0`，collection_errors=0 | ✓ |
| 4 | required 集 `skipped=0`，xfail=0（junit skipped=0，未使用 xfail marker） | ✓ |
| 5 | 无 deselect（命令未用 -k/-m/--deselect；`...............` 15 点 = collected==executed） | ✓ |
| 6 | `rc=0` 且 `collected=15 == len(required)=15`（11 既有测试函数 + parametrize 展开 2 项 + 新增 2 项 = 15） | ✓ |

六条件全部满足，无降级项。

## 9. 必需 nodeid 完成表（junit XML 脚本生成，tester-junit.xml）

```
testsuite: tests=15 failures=0 errors=0 skipped=0 time=0.562
passed tests.test_cli_governance_gate::test_gate_passes_on_non_blocked_task
passed tests.test_cli_governance_gate::test_gate_blocks_on_governance_blocked
passed tests.test_cli_governance_gate::test_gate_is_noop_in_local_mode
passed tests.test_cli_governance_gate::test_gate_fails_open_on_daemon_unreachable
passed tests.test_cli_governance_gate::test_gate_tolerates_non_dict_projection
passed tests.test_cli_governance_gate::test_gate_reads_blocking_reasons_list
passed tests.test_cli_governance_gate::test_gate_allows_reviewer_role_on_blocked_task
passed tests.test_cli_governance_gate::test_gate_allows_legacy_independent_reviewer_alias
passed tests.test_cli_governance_gate::test_gate_still_blocks_executor_on_blocked_task
passed tests.test_cli_governance_gate::test_gate_reviewer_exemption_does_not_need_daemon
passed tests.test_cli_governance_gate::test_supersede_parser_exposes_agent_instance_id
passed tests.test_cli_governance_gate::test_gate_blocks_executor_on_superseded_task[lease acquire]      (AC-1)
passed tests.test_cli_governance_gate::test_gate_blocks_executor_on_superseded_task[task report]        (AC-1)
passed tests.test_cli_governance_gate::test_gate_superseded_rejection_reads_blocking_reasons_list       (AC-1)
passed tests.test_cli_governance_gate::test_gate_allows_reviewer_on_superseded_before_projection_query  (AC-2)
```

## 10. 附件指针

- `tester-pytest-standalone.txt`：独立复跑 1 完整输出（-v，15 passed，rc=0）
- `tester-pytest-q.txt` + `tester-junit.xml`：独立复跑 2 junit 原件（nodeid 表解析源）
- `tester-task-events.json`：daemon task.events 权威 dump（8 events，含 19465/19467 更正链）
- `tester-task-show.txt`：task 详情（status=review，verdict V-049e09fd1d02970c0db59162 findings=4）
- `tester-journal.json`：journal 检索输出（req 号零命中，见 §7 备注）
- executor 侧原件：`end-to-end-evidence.md` / `pytest-full-run1.txt` / `pytest-standalone-repro.txt`（同目录）

## 11. 环境与漂移风险

- 相关改动文件零漂移：**无**。工作树 3 个 M 文件均在派工登记的历史遗留清单内、不在本单文件集，不影响判据。
- 请求号 req-f80a32cb75b8 本身未能独立取证（见 §7 备注），实质链已闭环，不构成验收风险。
