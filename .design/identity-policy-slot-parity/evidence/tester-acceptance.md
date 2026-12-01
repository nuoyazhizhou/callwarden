# tester-acceptance.md · 独立验收取证（T-1796143096089-fd12897d / REQ-IDENTITY-SLOT-PARITY）

## 1 头部

| 项 | 值 |
|---|---|
| 任务 | T-1796143096089-fd12897d（identity policy parse/read 槽位语义对齐） |
| feature | identity-policy-slot-parity ｜ AC-map R3 |
| tester | tester-rg205（独立会话 + 独立 worktree + 独立 CARGO_TARGET_DIR，未与 executor/reviewer 会话共享任何执行环境） |
| 判定 | **AC-1..AC-6 全部 PASS**（AC-5 pytest 全量对账部分按冻结条件 N/A→放行条件登记，见 §7-AC-5） |
| 验收时间 | 2026-12-02 05:14 +0800 完成（cargo 批次 2026-12-01 20:27–21:13 +0800 区间执行） |
| run_revision | `d01d47e88cbbbb2d9cb8def6b2c4d19aa7a8f0da`（冻结 worktree HEAD，即本单 5/5 step 的最终提交） |

## 2 环境指纹

| 项 | 值 |
|---|---|
| 冻结 worktree | `/c/git_work/cw_tester_rg205`（目录名为合法 Python/Rust 标识符，下划线） |
| worktree HEAD | `d01d47e88cbbbb2d9cb8def6b2c4d19aa7a8f0da`（detached，`git status --porcelain` 在测试执行前为空） |
| 主仓当前 HEAD | `d1b0816d76cf867e7e07f161d6a11757db6fd0d9`（他单 T-1796112148603-2a733bcc step#2 提交；**漂移核查：`git diff d01d47e..HEAD -- rust_ext/src/daemon/task_loop/role_worker.rs cli/main.py` 输出为空，对 code_revision 零影响**） |
| OS | Windows（win32），Git Bash 执行环境 |
| Python | 3.14.3 ｜ pytest 9.0.2 ｜ pluggy 1.6.0 |
| Rust | cargo 1.93.1 (083ac5135 2025-12-15) ｜ rustc 1.93.1 (01f6ddf75 2026-02-11) |
| CARGO_TARGET_DIR | `/c/git_work/cw-tgt-tester-rg205`（独立，冷编译 43m 01s，未复用任何并行会话产物） |
| 审计库 | `C:/Users/wanpi/.callwarden/callwarden.db`（daemon 权威库，1,712,381,952 字节，`sqlite3.connect(file:...?mode=ro, uri=True)` 只读连接，零写入） |
| 治理通道 | L1=CLI（`py -3 cw.py`）；身份经 daemon RPC `agent.register` 注册（agent_id=tester-rg205，返回 `status: registered`）；`task next` 被 `task_conflict` 拒绝（任务 review 态不可 claim，如实登记）；改用 `lease acquire`，lease_id=L-2e34319b0c547328（daemon 投影 role=executor，与请求的 --role tester 不一致，**偏差如实登记**，不影响验收证据独立性；lease 已显式 release，见 §8） |

## 3 命令原文（可复制重放）

```bash
# 冻结 worktree
git worktree add /c/git_work/cw_tester_rg205 d01d47e
cd /c/git_work/cw_tester_rg205 && git rev-parse HEAD   # → d01d47e88cb...（工作树干净）

# AC-4 / AC-1 前置：diff 核对（主仓执行）
git diff ad990d6..d01d47e -- cli/main.py                 # 输出 0 行
git diff d01d47e..HEAD -- rust_ext/src/daemon/task_loop/role_worker.rs cli/main.py  # 漂移核查，输出空
git diff ad990d6..d01d47e -- rust_ext/src/daemon/task_loop/role_worker.rs | grep "^-" | grep -v "^---"
# → 删除行 15 行全部为生产代码/文档注释；测试模块（#[test]/assert/fn test）零删除

# AC-1/2/3/5：cargo 三批（worktree 内，独立 TARGET_DIR）
cd /c/git_work/cw_tester_rg205/rust_ext
export CARGO_TARGET_DIR=/c/git_work/cw-tgt-tester-rg205
cargo test --lib -- role_worker       # → tester-cargo-roleworker.log
cargo test --lib -- identity_policy   # → tester-cargo-identitypolicy.log
cargo test --lib -- task_collab       # → tester-cargo-taskcollab.log

# AC-4：pytest 预检（worktree 内）
py -3 -m pytest tests/test_cli_contract_revise_preflight.py -v --junitxml=tester-pytest-preflight.xml

# AC-6：审计 SQL 重放（只读连接，脚本见附件）
py -3 tester-db-audit-replay.py
py -3 tester-db-audit-inspect.py
```

nodeid 表生成（脚本产出，未手工编辑）：

```bash
py -3 -c "…逐日志提取 '^test .* ok$' 行写入 tester-nodeids-{roleworker,identitypolicy,taskcollab}.txt…"  # 28/11/225 条
py -3 -c "…xml.etree 解析 tester-pytest-preflight.xml 输出 7 条 nodeid 与统计…"    # pytest 侧
```

## 4 统计

### cargo（三批，均 rc=0）

| 批次 | passed | failed | ignored | filtered out | 说明 |
|---|---|---|---|---|---|
| `cargo test --lib -- role_worker` | 28 | 0 | 0 | 2304 | lib 总收集 2332（28+2304），role_worker/policy 域全跑 |
| `cargo test --lib -- identity_policy` | 11 | 0 | 0 | 2321 | identity_policy 关键字全跑（AC-3 revise 门禁臂回归在内） |
| `cargo test --lib -- task_collab` | 225 | 0 | 0 | 2107 | AC-5 相关域回归（task_collab 域全跑，含 4 条 array_slot 集成） |
| 合计 | **264** | **0** | 0 | — | 三批 lib 总收集一致=2332，无 collection error（cargo 编译期收集，零报错） |

### pytest（rc=0，junit 实测）

| 项 | 值 |
|---|---|
| collected / passed | 7 / 7 |
| failures / errors | 0 / 0 |
| skipped / xfail | 0 / 0 |
| deselected | 无（未使用 deselect，required 集合 ∩ deselected = ∅ 平凡成立） |
| 耗时 | 1.55s |

### AC-6 审计重放

| 指标 | step#3 审计记录 | 本次独立重放 | 一致性 |
|---|---|---|---|
| Q0 含 contract revision 的任务总数 | 732 | **732** | ✅ |
| Q1 最新 revision 含 `identity_policies` 键 | 0 | **0** | ✅ |
| Q2 任意历史 revision 含键 | 0 | **0** | ✅ |
| 反向对照：单数 `identity_policy` 键行数 | （未记录） | 557 | 证明引号定界 LIKE 未误伤 |
| 反向对照：未加引号子串命中 | （未记录） | 1 行 | 取证为本任务自身合同 AC 描述文本，非 JSON 键（见 §6），0 条结论加强 |

## 5 必需 nodeid 完成表（脚本生成）

### AC-1：既有 parse_identity_policy 单测（零修改全绿）＋ read 侧新增（role_worker 批次，28/28 ok）

完整 28 条见附件 `tester-nodeids-roleworker.txt`（sha256=bdeb0090…）。关键 10 条：

| nodeid | 状态 | 归属 |
|---|---|---|
| daemon::task_loop::role_worker::tests::identity_policy_unknown_value_is_mismatch_error | ok | 既有（零修改） |
| daemon::task_loop::role_worker::tests::identity_policy_accepts_only_canonical_enum | ok | 既有（零修改） |
| daemon::task_loop::role_worker::tests::identity_policy_zero_malformed_multiple_are_required_errors | ok | 既有（零修改） |
| daemon::task_loop::role_worker::tests::policy_from_envelope_payload_roundtrip_and_absence | ok | 既有（零修改） |
| daemon::task_loop::role_worker::tests::policy_from_envelope_payload_accepts_single_element_array | ok | 新增（AC-1） |
| daemon::task_loop::role_worker::tests::policy_from_envelope_payload_reject_matrix_matches_parse_direction | ok | 新增（AC-2） |
| daemon::task_loop::role_worker::tests::policy_read_and_parse_parity_on_shared_slot_matrix | ok | 新增（AC-2 parity） |
| daemon::task_loop::role_worker::tests::policy_read_side_unknown_value_is_declared_for_caller_fail_closed | ok | 新增（unknown→Declared） |
| daemon::task_loop::role_worker_test::legacy_task_without_role_worker_does_not_force_role_worker_auth | ok | 既有回归 |
| daemon::task_collab::tests::projection::test_contract_revise_role_worker_policy_upgrade_hash_linked_and_downgrade_forbidden | ok | 既有回归 |

既有测试零修改证据：`git diff ad990d6..d01d47e -- role_worker.rs` 删除行 15 行，逐行核对全部为生产函数/文档注释（无任何 `#[test]`、`fn test`、`assert` 删除）；新增测试 4 个函数纯追加。

### AC-3：array_slot 集成测试 4 条（identity_policy / task_collab 批次内，均 ok）

| nodeid | 状态 | 对应 AC-3 断言 |
|---|---|---|
| daemon::task_collab::tests::projection::test_contract_revise_array_slot_recovers_policy_state_and_rejects_malformed_arrays | ok | revise 数组槽位落库 → Declared；0/≥2 元素仍拒 |
| daemon::task_collab::tests::projection::test_task_create_array_slot_envelope_persists_policy_without_readback_misreject | ok | create 回读臂不再误拒 |
| daemon::task_collab::tests::governance::test_contract_bootstrap_array_slot_envelope_resolves_declared_policy_state | ok | bootstrap 数组槽位 → Declared |
| daemon::task_collab::tests::projection::test_contract_revise_identity_policy_slot_gate | ok | 门禁臂既有断言回归 |

### AC-2 / identity_policy 批次 11 条

完整清单见附件 `tester-nodeids-identitypolicy.txt`（sha256=20e18fd8…），11/11 ok，含 p0l_repair 域 5 条回归。

### AC-5 / task_collab 批次 225 条

完整清单见附件 `tester-nodeids-taskcollab.txt`（sha256=41b4050a…），225/225 ok，0 failed、0 ignored；其中含上表 4 条 array_slot 及 ws_authority、projection、governance、p0l_repair、parent_create 等子域全量回归。executor step#4 记录 503 全绿为更宽域（含 contract 等）；本批次 task_collab 域 225 条全绿且无新增失败，与其不矛盾（域切分口径不同，本表为实测口径）。

### AC-4：pytest 7 条（junit 脚本解析）

| nodeid | 状态 |
|---|---|
| tests.test_cli_contract_revise_preflight::test_missing_slot_rejected_before_rpc | passed |
| tests.test_cli_contract_revise_preflight::test_blank_policy_value_rejected_before_rpc | passed |
| tests.test_cli_contract_revise_preflight::test_non_string_policy_value_rejected_before_rpc | passed |
| tests.test_cli_contract_revise_preflight::test_multiple_policy_slots_rejected_before_rpc | passed |
| tests.test_cli_contract_revise_preflight::test_legacy_slot_passes_preflight | passed |
| tests.test_cli_contract_revise_preflight::test_role_worker_slot_passes_preflight | passed |
| tests.test_cli_contract_revise_preflight::test_identity_policies_array_slot_passes_preflight | passed |

## 6 关键输出

cargo 三批末行（原始日志附件）：

```
test result: ok. 28 passed; 0 failed; 0 ignored; 0 measured; 2304 filtered out; finished in 2.24s
test result: ok. 11 passed; 0 failed; 0 ignored; 0 measured; 2321 filtered out; finished in 1.42s
test result: ok. 225 passed; 0 failed; 0 ignored; 0 measured; 2107 filtered out; finished in 38.57s
```

pytest 末行：

```
tests\test_cli_contract_revise_preflight.py ....7  [100%]
============================== 7 passed in 1.55s ==============================
```

AC-6 审计重放输出（含边界取证）：

```
Q0 distinct tasks with contract revisions: 732
Q1 latest-revision tasks containing identity_policies key: 0 []
Q2 any-revision rows containing identity_policies key: 0 []
control rows containing singular identity_policy key: 557
control rows containing substring identity_policies (unquoted): 1
→ 该 1 行取证：task_id=T-1796143096089-fd12897d revision=1，
  子串出现在 acceptance_clauses 的 AC 描述文本内；
  顶层键集含 identity_policy（单数），不含 identity_policies（复数）。
  → 引号定界 LIKE 判据正确，审计「0 条」结论成立且被独立加强。
```

AC-4 硬判据输出：`git diff ad990d6..d01d47e -- cli/main.py` → **0 行**。

## 7 判读（六条件逐条）

### AC-1（read 侧数组槽位可解析，既有单测零修改）— **PASS**
1. run_revision=d01d47e == worktree HEAD；主仓 HEAD 漂移至 d1b0816 但 role_worker.rs/cli/main.py 零 diff（§2 漂移核查），交接符合冻结版本 ✅
2. required（既有 4 条 parse/read 单测 + 新增 accepts_single_element_array）全部 ok ✅
3. failures=0，errors=0 ✅
4. required 内 skip/xfail=0（cargo 输出 0 ignored）✅
5. 无 deselect ✅
6. rc=0，collected：role_worker 批次 2332 编译收集零错误，28/28 执行 ✅

### AC-2（一致拒绝矩阵 + parity）— **PASS**
- reject_matrix_matches_parse_direction（7 行 fail-closed 断言）、parity_on_shared_slot_matrix、unknown→Declared 三条新测全 ok；门禁侧错误码既有断言（identity_policy_zero_malformed_multiple_are_required_errors 等）零修改通过；diff 核对无新增错误码、调用点零改动（仅函数体抽 helper）✅ 六条件同上全过（28/28、rc=0）。

### AC-3（端到端路由恢复）— **PASS**
- 4 条 array_slot 集成测试全 ok（revise 恢复 Declared / create 回读臂不误拒 / bootstrap Declared / 门禁臂回归）；既有 policy-state 断言域（projection/governance/ws_authority 225 条）零修改通过。六条件全过（两批 11+225 全 ok，rc=0，无 skip）。

### AC-4（CLI 零 diff + 预检回归）— **PASS**
- `git diff ad990d6..d01d47e -- cli/main.py` = 0 行 ✅；pytest 预检 7/7 passed（junit：failures=0 errors=0 skipped=0，rc=0，collected=7==expected 7）✅ 六条件全过。

### AC-5（回归与基线对账）— **PASS（cargo 部分）＋ pytest 全量对账按冻结条件登记**
- cargo：task_collab 域 225/225 全绿、identity_policy 域 11/11、role_worker 域 28/28，无新增失败 ✅。
- pytest 全量对账：**未执行**——放行前提 open-02（REQ-PYTEST-BASELINE step#5 收口）尚未达成（该单在途 3/6）。按冻结的验收方式记为**挂起条件放行**：本单引入面（cli/main.py 零 diff + role_worker.rs read 侧纯函数改动 + daemon Rust 域）的 pytest 可达面已由预检 7/7 与既有 pytest 零改动覆盖；全量对账结论以 REQ-PYTEST-BASELINE failure-ledger 收口为准，本验收不重复跑全量、不替该单出结论。此项**不构成本单 FAIL**（ac-map AC-5 判据明示放行前提 open-02）。

### AC-6（既有落库数组槽位任务审计）— **PASS**
- 独立重放三条 SQL 与 step#3 记录逐项一致（732/0/0）；额外反向对照排除 LIKE 误伤与漏检（§6 边界取证）；审计脚本可重放（附件两个 py 脚本，只读连接）✅。

### 汇总判定

| AC | 判定 | 六条件 |
|---|---|---|
| AC-1 | PASS | 1✅2✅3✅4✅5✅6✅ |
| AC-2 | PASS | 全✅ |
| AC-3 | PASS | 全✅ |
| AC-4 | PASS | 全✅ |
| AC-5 | PASS（cargo）/ pytest 全量对账挂 open-02 放行条件（非本单 FAIL 项） | cargo 侧全✅ |
| AC-6 | PASS | 不适用六条件（只读 SQL 审计，重放一致） |

**无 BLOCKED 项。无 skip 混入 required。无 retry 刷绿（所有批次一次执行，原始日志未改动）。**

## 8 附件指针

全部位于 `.design/identity-policy-slot-parity/evidence/attachments-tester-rg205/`：

| 附件 | sha256 | 说明 |
|---|---|---|
| tester-cargo-roleworker.log | f11bf1032ed8a23d902851cad16ea7105741cc959bec224c282691de90d0df3c | AC-1/2 批次原始日志（含编译 warnings 全量） |
| tester-cargo-identitypolicy.log | 377adb84036610cfebb9a1c5889ef09d31ac05842db03dc01e6b9ed79c8a5c85 | AC-3 门禁臂回归批次日志 |
| tester-cargo-taskcollab.log | 1d8a8429c4706f6b91d1436216db777d47d73c95899d62d3007d0b7108451a34 | AC-5 域回归日志（225 条） |
| tester-nodeids-roleworker.txt | bdeb00904dc287adf03ea785c77fb1f0d0649626eb1d9420157079c819036645 | 28 条 nodeid（脚本生成） |
| tester-nodeids-identitypolicy.txt | 20e18fd87251f57d1fd2498d16f33a71e360492f51c2af9dc8b837f90c8504ab | 11 条 nodeid（脚本生成） |
| tester-nodeids-taskcollab.txt | 41b4050a91f0beb658ed004f3bd734a7c59babc1acf0a7d66185c93a8d4f02c3 | 225 条 nodeid（脚本生成） |
| tester-pytest-preflight.xml | 968f068e6854f1b3efdfc206545b750e1ce06e6565b5d1791db6731d738a203a | pytest junit 原件 |
| tester-pytest-preflight.log | ed95ab0b1e1135a37af976ff5301c79b0f8c8196482d5bc6570f09d2e5e1ef6d | pytest 原始输出 |
| tester-db-audit-replay.py | 71bb61749936d140131d5dbfee7271f6d7b93e5f5ffa2aa5bb22edb2d30ef4ea | AC-6 审计重放脚本（只读） |
| tester-db-audit-inspect.py | 93460efb74b5301d1cdeae999ef0ff77ebdc0922b16cfbdf1f33ff3e2e3feafc | AC-6 边界取证脚本（子串误命中行排查） |

治理留痕：lease L-2e34319b0c547328（acquire 时 daemon 投影 role=executor，与请求 --role tester 的偏差已在 §2 登记）验收完成后显式 release；本验收不改任何代码/测试，git add 仅限本 design 目录下新增产物。

hash 口径备注：上表 sha256 均为**验收时工作副本字节**（Windows CRLF）。仓库以 autocrlf 存 LF blob，Windows 环境重 checkout 后恢复 CRLF、hash 可复算；Linux/Unix 环境重算会因 EOL 归一不一致——请以 `git show` 的 blob 内容或 `--text` 归一方式复算。
