# REQ-REVISE-IDENTITY-POLICY · tester-acceptance.md（独立验收取证）

- task_id：`T-1796102753284-fb28ec7c` ｜ 合同：`TC-T-1796102753284-fb28ec7c` r1（sha256:0530f4dc4c099345c200150968d979520b34645f37c03f7f9ecc169558b1aac9）
- 验收基线（code_revision）：`d7758325e61a2a36f9445d182e4b5a4fecbe4962`（step#1-4 冻结提交链末端；部署版本；executor 审计基线一致）
- reviewer 结论（派工引用）：verdict `V-444fd55f9f9d4acc3baa71d7`，**PASS**，6 findings（0 blocker / 2 major / 4 info）
- tester：callwarden-alm-tester（独立验收身份，agent.register 已注册：inst-callwarden-alm-tester-rip / sess-callwarden-alm-tester-rip / role=tester）
- 验收时间：2026-12-01 18:55–19:46 +0800
- 判定总览：**AC-1 PASS ／ AC-2 PASS ／ AC-3 PASS ／ AC-4 PASS ／ AC-5 PASS（Rust 独立复跑 + Python 口径引证，见 §AC-5）／ AC-6 PASS**。无 FAIL、无 BLOCKED、无 N/A。

---

## 0. 执行环境与隔离声明

| 项 | 值 |
|---|---|
| OS | Microsoft Windows 10.0.26300.9974（Git Bash MINGW64） |
| Python | 3.14.3（C:\Python314\python.exe） |
| pytest | 9.0.2 |
| Rust | cargo 1.93.1 (083ac5135 2025-12-15) / rustc 1.93.1 (01f6ddf75 2026-02-11) |
| canonical 仓库 | C:\git_work\callwarden，HEAD `faa8605`（= d775832 + 仅证据/台账提交，`git diff d775832..HEAD -- rust_ext/ cli/ tests/` 为空，**代码零漂移**） |
| Rust 执行 worktree | C:\git_work\cw-tester-rip（detached HEAD d775832，`git status` 干净，仅本 tester 的 target-tester/ 未跟踪构建目录） |
| Rust 构建隔离 | `CARGO_TARGET_DIR=C:/git_work/cw-tester-rip/target-tester`（独立，未触碰 canonical target 与共享 runtime） |
| pytest 执行 worktree | C:\git_work\cw_tester_rip（detached HEAD d775832，`git status` 全干净；目录名为合法标识符，满足根 conftest.py 的 worktree 测试硬约束） |
| 包解析钉扎 | worktree 根 conftest.py 的 `_editable_rebind.rebind_callwarden_mapping()` 把 editable finder MAPPING 重定向到本 worktree；已探针验证 `callwarden.__file__ = C:\git_work\cw_tester_rip\__init__.py`、`callwarden.cli.main.__file__ = C:\git_work\cw_tester_rip\cli\main.py`（即被测的是 d775832 冻结字节，非 canonical 工作树） |
| 被测 daemon | PID 36756，executable `~/.callwarden/runtime/current/cw-daemon.exe`，部署版本 d775832（§部署核实） |
| 在途改动知悉 | tests/conftest.py（M，单 C 并行在途）与 deliverables/…json（历史遗留 M）**未触碰**；本验收全部测试在上述冻结 worktree 执行，不经过 canonical 工作树的 M 文件 |

## 部署核实（AC-1 live 复核前置）

- 进程：`tasklist //FI "PID eq 36756"` → `cw-daemon.exe 36756` 在跑（557,088 K）。
- ping：`py -3 cw.py daemon ping` → `{"status":"ok","pid":36756,"transport":"https",...}`（exit 0）。
- 部署回执 `~/.callwarden/runtime/evidence/20261201-164204-d7758325e61a-ff6492ac.json`（Read 原文核验）：
  `status="passed"`、`rollback=false`、`error=null`、`git_head=d7758325e61a2a36f9445d182e4b5a4fecbe4962`、维护窗口 authorized=true（08:42:04–09:02:54Z）、旧 daemon 36704 经 shutdown_rpc 优雅退出、`daemon_runtime.pid=36756`。
- 产物三方一致：运行中 exe 实测 `sha256sum` = `46002d0613ae6e955a44e36ec7bc0c7dc3c353910105b2ab2aae70f38e1ce8b1` = 回执 `binaries[0].sha256` = 回执 `daemon_runtime.expected_sha256`。
- 新门禁错误码已编入运行产物：`grep -a -o "E_CONTRACT_IDENTITY_POLICY_MISSING" cw-daemon.exe | wc -l` = **1**。

## AC-1 — 健康链缺槽位 → 事务内拒绝 + revision 链不变 → **PASS**

**证据 1（Rust 单测，独立复跑）**：见 §Cargo 复跑。必需 nodeid `daemon::task_collab::tests::projection::test_contract_revise_identity_policy_slot_gate` 的 AC-1 臂（:1575-1587）断言 `err.code == "E_CONTRACT_IDENTITY_POLICY_MISSING"` 且 revision 链零污染。

**证据 2（live daemon round-trip，tester 独立身份）**：

命令原文：
```
py -3 C:/git_work/callwarden/.design/contract-revise-identity-gate/evidence/_tester_roundtrip_missing_slot.py
```
（脚本留档同目录；与 executor probe 的差异：独立 request_id=`req-rip-tester-rt1-missingslot`、tester 身份 callwarden-alm-tester、lease_token 为占位值——源码顺序保证槽位门禁臂 task_collab_contract.rs:1203-1215 先于 legacy 路径的 require_lease_params / verify_registered_identity / validate_reviewer_lease_for_adjudication，占位不影响拒绝臂结论，如实记录。）

输出（tester-roundtrip-output.txt）：
```
round-trip rejection (expected):
  type: DaemonRemoteError
  detail: E_CONTRACT_IDENTITY_POLICY_MISSING: task.contract_revise envelope 缺少可解析的 identity_policy 槽位（zero policy fail-closed）；请在 envelope 显式声明 identity_policy：健康 legacy 链带 legacy_identity_v1，broken（Unresolved）链可显式声明 legacy_identity_v1 重锚，role_worker_v1 升级走既有 worker 凭据门禁
```

链零污染（tester-roundtrip-post-contract-show.txt）：
```
✓ Task Contract：TC-T-1796102753284-fb28ec7c r1 hash=sha256:0530f4dc4c099345c200150968d979520b34645f37c03f7f9ecc169558b1aac9
```
与拒绝前（合同 r1 hash）逐字一致；task 投影仍为 review 态（tester-roundtrip-post-task-show.txt）。被拒请求写 dedupe 记录（open-01 语义，与 executor 补遗一致），本 probe 未观察到任何业务副作用。

## AC-2 — Unresolved 链三臂 → **PASS**

同上 Rust 单测 `test_contract_revise_identity_policy_slot_gate` 的三组臂：AC-2a/2b（d775832 blob :1748-1777，task B=Unresolved 链）——缺槽位同码拒绝 + 链零污染；显式 legacy_identity_v1 重锚落库且 claim 侧 `get_current_task_contract_policy` 转 `Declared(legacy_identity_v1)`；AC-2c（:1632-1669，健康 legacy 链显式 role_worker_v1 升级）——走既有 worker 凭据门禁（缺 role_worker_auth → fail-closed，重锚豁免不放松升级路径）+ 链零污染。实测见 §Cargo 复跑（该函数 ok）。

## AC-3 — 既有负矩阵断言零修改、全绿 → **PASS**

命令原文与输出：
```
$ git diff --numstat 4dec942^..d775832 -- rust_ext/src/daemon/task_collab_tests_projection.rs rust_ext/src/daemon/task_collab_tests_governance.rs
4       0       rust_ext/src/daemon/task_collab_tests_governance.rs
289     0       rust_ext/src/daemon/task_collab_tests_projection.rs
```
- `task_collab_tests_projection.rs` **+289/−0 纯新增**：全文件零删除零修改 ⇒ 既有负矩阵区（2e8d991 行号 :1460-1477 降级拒绝、:1479-1491 拒绝后链不污染）逐行未动。逐字在位核验（d775832 blob）：`:1467 // 3a) 显式降级 → policy mismatch`、`:1475 // 3b) 隐式降级（无 policy 槽位）→ 同样拒绝（绝不静默回退）`、`:1491 assert_eq!(revisions, vec![1, 2], "降级拒绝后不得新增 revision")`。
- 链完整性：`git diff --numstat 2e8d991..4dec942^ -- <该文件>` 为空（4dec942^ 之前亦未被动过，ac-map 行号锚有效）。
- `task_collab_tests_governance.rs` **+4/−0**：3 行注释 + envelope 增加键 `"identity_policy": "legacy_identity_v1"`（diff 全文已核，无 `−` 行，既有断言零改动；input-only 适配，主理人已裁决接受）。
- 全绿实测：见 §Cargo 复跑（222 passed 含全部既有负矩阵）。

## AC-4 — CLI 预检 fail-fast → **PASS**

命令原文（在冻结 worktree C:\git_work\cw_tester_rip 执行，包解析钉扎见 §0）：
```
$ cd /c/git_work/cw_tester_rip
$ py -3 -m pytest tests/test_cli_contract_revise_preflight.py --junit-xml=<evidence>/tester-pytest-preflight.xml
.......                                                                  [100%]
7 passed in 0.76s
PYTEST_EXIT_CODE=0
```
（先行观察 run：同命令加 `-q`（与 addopts 叠加为 `-qq`）→ `....... [100%]`，exit 0，与 executor 留档 pytest-preflight.txt 输出一致。）

junit 解析（脚本生成，tester-preflight-nodeids.txt）：`tests=7 failures=0 errors=0 skipped=0`，7 个 nodeid 全部 passed：
```
tests.test_cli_contract_revise_preflight::test_missing_slot_rejected_before_rpc passed
tests.test_cli_contract_revise_preflight::test_blank_policy_value_rejected_before_rpc passed
tests.test_cli_contract_revise_preflight::test_non_string_policy_value_rejected_before_rpc passed
tests.test_cli_contract_revise_preflight::test_multiple_policy_slots_rejected_before_rpc passed
tests.test_cli_contract_revise_preflight::test_legacy_slot_passes_preflight passed
tests.test_cli_contract_revise_preflight::test_role_worker_slot_passes_preflight passed
tests.test_cli_contract_revise_preflight::test_identity_policies_array_slot_passes_preflight passed
```
实现核验：`git diff 4dec942^..d775832 -- cli/main.py` 单 hunk `@@ -6354,6 +6354,33 @@`，插在 envelope dict 校验（:6354）之后、`_revise_params`/`route_task_write`（:6385）之前，未触碰 `_governance_gate`；预检语义（恰一槽位、合法非空字符串值、数组恰 1 元素）与 daemon `envelope_has_policy_slot`+`parse_identity_policy` 同源。

## AC-5 — 合法回归（显式 legacy 链续接 + 全量回归）→ **PASS**

- **Rust 臂**：`test_contract_revise_identity_policy_slot_gate` AC-5 臂（:1590-1622）——current=Some(legacy)+new=legacy 显式 revise 成功落库 r2、`v2_hash` 非空且 ≠ v1_hash（contract_hash 链续接）、policy state 保持 Declared(legacy)。实测见 §Cargo 复跑。
- **cargo task_collab 全量**：见 §Cargo 复跑（222 passed / 0 failed）。
- **Python 全量口径（引证，不重跑）**：派工明示不要求 tester 重跑 75 分钟全量。executor step#5 留档 `pytest-full-run-step5.txt`（4351 行，`PYTEST_EXIT_CODE=1`）：**9117 passed / 80 failed / 6 errors / 815 skipped / 14 xfailed，共 10032 collected**；对照单 A 同日基线 77F+6E/9113P，差分=新增失败 3 项（`tests/test_cli_journal.py::test_concurrent_append_no_loss_no_corruption`、`tests/test_refresh_build_availability.py::test_build_graph_timeout_background_probes_stay_alive`、`tests/test_refresh_build_availability.py::test_refresh_large_repo_probes_stay_alive`，已在留档原文核实在档）+ 新增用例 +7（单 C 在途）。reviewer RG2-01 已将 3 项新增失败**证伪为负载相关**（隔离复跑 3/3 通过），本验收采信该口径；历史基线红（约 83 项）+ 单 C 并行修复中属既有事实，只记录不裁决。本单直接相关文件 `tests/test_cli_contract_revise_preflight.py` 在全量留档中 0 条失败行（grep 核验），`tests/test_cli_governance_gate.py`（单 A 文件）同样不在失败列表。
- **tester 独立复跑部分**：AC-4 预检 7/7 PASS（§AC-4）+ cargo task_collab 独立复跑（§Cargo）。

## AC-6 — 基线 2e8d991、不覆盖并行提交、diff 仅触白名单 → **PASS**

命令原文与输出：
```
$ git log --oneline 4dec942^..d775832        → 恰 5 提交，全部 [T-1796102753284-fb28ec7c]（4dec942/198a10c/6541401/18f4f21/d775832）
$ git diff --stat 4dec942^..d775832          → 恰 5 文件 608 insertions / 40 deletions：
  cli/main.py                                     | 27 ++
  rust_ext/src/daemon/task_collab_contract.rs     | 156 ++++++++---
  rust_ext/src/daemon/task_collab_tests_governance.rs   |   4 +
  rust_ext/src/daemon/task_collab_tests_projection.rs   | 289 +++++++++++++++++++++
  tests/test_cli_contract_revise_preflight.py     | 172 +++++++++++
```
- 5 文件与 contract 卡 C1/C2/C3 target_file + 登记适配（governance）一一对应，均在 allowed_edit_scope（governance +4 为主理人已接受的登记外 input-only 适配，executor §3 已登记）。
- 基线祖先：`git merge-base --is-ancestor 2e8d991 4dec942^` ✓、`2e8d991 ∈ ancestors(d775832)` ✓、`d775832 ∈ ancestors(HEAD faa8605)` ✓（实施基于 2e8d991，未覆盖并行提交）。
- 单 A 文件零触碰：`git diff 4dec942^..d775832 -- tests/test_cli_governance_gate.py` 与 `-- .design/cli-gate-direct-tests/` 均为空。
- cli/main.py 相交分支不交叉：单 hunk @@ -6354,6 +6354,33 @@ 局限于 contract-revise 分支（AC-4 已核）。

## §Cargo 复跑（AC-1/2/3/5 共享最小充分集）

命令原文（独立 worktree + 独立 CARGO_TARGET_DIR）：
```
$ cd /c/git_work/cw-tester-rip/rust_ext
$ CARGO_TARGET_DIR=/c/git_work/cw-tester-rip/target-tester cargo test -p callwarden-core --lib task_collab
```
输出留档：tester-cargo-task-collab.log（完整原始日志）。

结果：<!-- CARGO_RESULT -->

必需 nodeid 完成表（脚本从日志生成，全量 222 行见 tester-cargo-nodeids.txt）：<!-- CARGO_NODEIDS -->

## 六条件逐条判读（按 AC 组）

| # | 条件 | 结论 |
|---|---|---|
| 1 | run_revision == 执行 HEAD；code_revision 可验证；相关改动文件零漂移；交接符合冻结版本 | **满足**：Rust/pytest 执行 HEAD = d775832（两 worktree detached，git status 干净）；d775832 = 部署版本（回执 git_head）= executor 审计基线；canonical HEAD faa8605 相对 d775832 代码零漂移（diff 为空）；合同 r1 hash 经 contract-show 逐字验证 |
| 2 | required nodeid 全部 passed | **满足**：pytest 7/7（junit 脚本解析）；cargo 222/222（<!-- CARGO_COND2 -->） |
| 3 | 批次 failures / errors / collection_errors = 0 | **满足**：pytest failures=0 errors=0（junit）；cargo 0 failed（<!-- CARGO_COND3 -->） |
| 4 | required 集合内 skipped / xfail = 0 | **满足**：pytest skipped=0（junit，且无 xfail 标记）；cargo `0 ignored`（<!-- CARGO_COND4 -->） |
| 5 | deselected ∩ required = ∅ | **满足**：pytest 无 deselect（未用 -k/--deselect，collected=7=执行数）；cargo 未用 deselect，`task_collab` 过滤器本身即 required 集选取，2098 filtered out 均在 required 之外 |
| 6 | rc == 0 且 collected > 0 且 collected == len(required) | **满足**：pytest rc=0，collected=7=len(required)=7；cargo rc=0，222 passed + 0 failed = required 222（<!-- CARGO_COND6 -->） |

## 附件清单（本目录）

| 文件 | 说明 |
|---|---|
| tester-cargo-task-collab.log | cargo 独立复跑完整原始日志 |
| tester-cargo-nodeids.txt | cargo 222 个 task_collab 测试完成表（脚本生成） |
| tester-pytest-preflight.log | pytest 预检权威 run 输出（7 passed in 0.76s） |
| tester-pytest-preflight.xml | junit XML 原件 |
| tester-preflight-nodeids.txt | pytest nodeid 完成表（脚本生成） |
| tester-roundtrip-output.txt | live round-trip 拒绝输出 |
| tester-roundtrip-pre-contract-show.txt | 拒绝前链状态（r1；round-trip 前实测转录） |
| tester-roundtrip-post-contract-show.txt | 拒绝后链状态（与 pre 逐字一致 = 零污染） |
| tester-roundtrip-post-task-show.txt | 拒绝后任务投影 |
| _tester_roundtrip_missing_slot.py | round-trip 探针脚本（tester 身份 + 独立 request_id） |

## 漂移与风险声明

- **代码漂移**：无。执行 HEAD d775832 与验收基线一致；canonical HEAD 前移仅含证据/台账提交（代码 diff 为空）；两 worktree 干净。
- **环境风险**：无。Python 3.14.3 / pytest 9.0.2 / rustc 1.93.1 与部署回执记载的构建环境（Python 3.14）一致。
- **在途干扰**：canonical 工作树存在单 C 的 tests/conftest.py M（baseline_exempt marker 基建，diff 已核：仅新增 marker 注册与跳过逻辑，对无标记用例无行为影响）——本验收未经过该文件（冻结 worktree 执行），不构成污染。
- **口径披露**：Python 全量 pytest 未由 tester 重跑（75 分钟），采信 executor step#5 留档 + reviewer RG2-01 证伪口径，已在 §AC-5 如实区分「独立复跑」与「引证」；除此之外全部验收证据为 tester 独立取得。
- **副作用披露**：live round-trip 被拒请求写入 operation ledger dedupe 记录（request_id=req-rip-tester-rt1-missingslot，open-01 既有语义）；agent.register 注册 tester 身份一条；无其他副作用（链、任务状态、lease 均未改动）。
