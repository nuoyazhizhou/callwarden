# 1. 头部 · AC-B5a

- AC-id：`AC-B5a`；REQ-id：`REQ-02`；节点：`B5a`
- 标题：`rust_ext/src/daemon/task_collab_lifecycle.rs:handle_task_handoff` 修复有步骤任务的裁决交接校验
- 结论：**PASS**
- task_id：`T-1798334273140-ce92b12e`；step_id：`S-1798334370817-0fefa4a8`；dispatch_id：`DSP-B5A-20261226-03`
- 身份卡（首条工作记录）：`Role: tester（验收取证，独立只读）` / `Task: T-1798334273140-ce92b12e` / `Step: S-1798334370817-0fefa4a8` / `Skill: test-cw` / `Allowed: 只读复用候选树与冻结证据；仅在独立证据目录写验收证据` / `Forbidden: 改候选树、改测试、改生产代码、retry 刷绿、deselect、xfail、verdict、apply/close、合并、推送、部署、改共享数据、全量刷新` / `Handoff: 验收结论交主理人/Adjudicator（本棒不写治理状态）`
- 合同版本：`.design/p0-reconciliation-20261226/contracts.md`「CT-02 B5a · AC-B5a」5 条；`ac-map.md` L28、`symbol-anchor.md` L40、`task-map.md` L139；Task Contract `TC-T-1798334273140-ce92b12e` rev 1 `sha256:ab8a734b62c106519a8b62a93aaaae34e10643e6be943d11e8b7609f2b14e52f`
- `code_revision`：`aaaa673e33e80383813d67f85badda0cc9864914`；`run_revision`：`aaaa673e33e80383813d67f85badda0cc9864914`；基线 `020d8a49ca5f713ec5c204a9f9d7569d9194bd6c`
- 分支：`candidate/b5a-t1798334273140-ce92b12e`；证据时间：`2026-12-26 18:25:57 -0800`（`2026-12-27T02:25:57Z`）

# 2. 环境指纹与隔离

- OS+arch：`MINGW64_NT-10.0-26300 3.6.9-b4195d69.x86_64 x86_64`；Python：`C:/Python314/python.exe` 3.14.3；pytest：未使用（Rust libtest 批）
- Rust：`rustc 1.96.0 (ac68faa20 2026-05-25)` / `cargo 1.96.0 (30a34a682 2026-05-25)`；`tokenslim.exe 0.6.0 (04176c96-dirty)`
- `CW_TEST_MODE=1`；`PYTHONPATH` 未设置（Rust 批不涉及）；`CARGO_NET_OFFLINE=true`
- 独立环境：`HOME=../b5a-ce92b12e-20261226-r1/tester-env/home`；`CARGO_HOME=../b5a-ce92b12e-20261226-r1/tester-env/cargo-home`（从本机缓存复制 cache+index 共 344 MB，离线构建，无新增下载）；`CARGO_TARGET_DIR=../b5a-ce92b12e-20261226-r1/tester-target`
- 共享 daemon 6374、共享 DB/registry/端点：**未接触**；`CW_DAEMON_BIN`/`CALLWARDEN_HOME`/`CALLWARDEN_WORKSPACE`/`CALLWARDEN_DAEMON_ENDPOINT`/`CW_DAEMON_ENDPOINT` 已 unset
- 执行工作区（相对 run root）：`../b5a-ce92b12e-20261226-r1/callwarden`；工作区 HEAD：`aaaa673e33e80383813d67f85badda0cc9864914`
- 干净状态：`git status --porcelain` 为空；`git diff 020d8a49..HEAD --stat` 仅 `rust_ext/src/daemon/task_collab_lifecycle.rs`（+53/-15，diff SHA-256 `260d99c61cd74fa9d07e9f91e25493af49f617aeb91f8786c4ad171129c44425`）；canonical HEAD `73c29513b6997c79e41805945f3c398988536b7e`
- 依赖来源：`Cargo.lock` 未改动；测试二进制 `../b5a-ce92b12e-20261226-r1/tester-target/debug/deps/callwarden_core-d82d90e00d62cc76.exe`（SHA-256 `2a0109508cd632ffc6d84431b3081af25e61892d934fb51dea98fc8c6b6195d2`）
- 详细记录：`logs/10_environment_isolation.txt`；脱敏回执：`receipts/tester_receipt_sanitized.json`

# 3. 命令原文（cwd = 候选树根，均经 `tokenslim run`）

反向选集与收集（执行前）：

```text
tokenslim run cargo test --locked --manifest-path rust_ext/Cargo.toml --lib test_task_handoff_stepless -- --list
```

合同命令 1（exact）：

```text
tokenslim run cargo test --locked --manifest-path rust_ext/Cargo.toml --lib daemon::task_collab::tests::governance::test_task_handoff_stepless_adjudicator_arms_and_step_guard -- --exact
```

合同命令 2（filter）：

```text
tokenslim run cargo test --locked --manifest-path rust_ext/Cargo.toml --lib test_task_handoff_stepless
```

说明：`tokenslim run` 默认对 stdout 做脱水（`[TEST] N passed...`，保留逐名 `: test` 收集行）。为生成不可手写的 junit 原件与逐名完成表，对**同一次构建的同一测试二进制**（SHA-256 同上）追加原生 libtest 直调（不经 tokenslim 脱水）：`<test_binary> --list`、`--exact <name>`、`test_task_handoff_stepless`；原始输出见 `logs/05_raw_list.log`、`logs/06_raw_exact.log`、`logs/07_raw_filter.log`，junit 由 `scripts/cargo_test_evidence.py parse` 生成。无 retry、无 deselect、无 xfail、无改写命令语义。

# 4. 统计

| 批次 | rc | collected / executed | passed | failed | error | skipped(ignored) | xfail | filtered_out |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| `-- --list` 收集（filter 名） | 0 | 2（lib 全集 2937） | - | - | 0 | 0 | 0 | - |
| 命令 1 exact | 0 | 1 / 1 | 1 | 0 | 0 | 0 | 0 | 2936 |
| 命令 2 filter | 0 | 2 / 2 | 2 | 0 | 0 | 0 | 0 | 2935 |
| 两命令合并逐名 | 0 | collected=2, executed_union=2 | 2 | 0 | 0 | 0 | 0 | 备查 |

- `deselected ∩ required = ∅`（仅合同内精确过滤；required 无缺席）；`collection_errors=0`；首败：无。
- 脚本机检：`logs/08_skeleton_filter.md`（②–⑥ 全 PASS）、`logs/09_skeleton_exact.md`（以 exact 的 1 项 required 计，②–⑥ 全 PASS）。

# 5. 必需 nodeid 完成表

由 `scripts/gen_nodeid_table.py` 从 `junit/junit-AC-B5a-exact.xml` 与 `junit/junit-AC-B5a-filter.xml` 生成（原件见 `nodeids/completion_table.md`，`nodeids/collected.txt` 与 `nodeids/required.txt` 逐字节一致）：

| nodeid | outcome |
|---|---|
| `lib#daemon::task_collab::tests::governance::test_task_handoff_stepless_adjudicator_arms_and_step_guard` | passed |
| `lib#daemon::task_collab::tests::governance::test_task_handoff_stepless_task_level_pass_and_blocked_arms` | passed |

集合核对：`collected=2 executed_union=2 missing=[] extra=[] zero_hits=[] skipped_or_failed=[]`。

# 6. 关键输出（脱敏，≤20 行）

```text
$ tokenslim run cargo test ... -- --exact        -> RC=0；[TEST] 1 passed, 0 failed, 0 ignored
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2936 filtered out; finished in 0.60s
$ tokenslim run cargo test ... --lib test_task_handoff_stepless -> RC=0；[TEST] 2 passed, 0 failed, 0 ignored
test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 2935 filtered out; finished in 1.16s
raw filter:
test daemon::task_collab::tests::governance::test_task_handoff_stepless_task_level_pass_and_blocked_arms ... ok
test daemon::task_collab::tests::governance::test_task_handoff_stepless_adjudicator_arms_and_step_guard ... ok
test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 2935 filtered out; finished in 1.09s
```

# 7. 判读

**PASS · REQ-02 · AC-B5a**。六条件逐条：

| 条件 | 结论 | 实测依据 |
|---|---|---|
| ① `run_revision==HEAD` 且 `code_revision` 存在、目标零漂移 | PASS | HEAD=`run_revision=code_revision=aaaa673e...`；`status --porcelain` 空；diff 仅白名单文件，SHA `260d99c6...` |
| ② required ⊆ 执行结果且全 passed | PASS | collected=2，合并 executed=2，逐名全 `passed`（第 5 段） |
| ③ failures=0、errors=0、collection_errors=0 | PASS | 两命令 rc=0，junit failures=0 errors=0 |
| ④ required 集 skipped=0、xfail=0 | PASS | libtest `ignored=0`；libtest 无 xfail |
| ⑤ `deselected ∩ required = ∅` | PASS | 脚本机检 `missing=[]`，required 无缺席；exact 的 filtered_out=2936 为合同内过滤 |
| ⑥ rc=0 且 collected>0 且 collected==len(required) | PASS | 收集 2、required 2、filter 执行 2、rc=0；exact 批单独机检 1==1 |

AC-B5a 五条款复核（同版冻结合同 + 只读源码 + 同版证据交叉核对）：

1. **白名单/前后行数/拆分方案**：PASS。diff 仅 `task_collab_lifecycle.rs` 一处（+53/-15），`handle_task_handoff` 的 `adjudicator_accepted` 事务校验与 L1455–1469/L1499–1503/L1788–1796 陈旧注释；2512→2550 行（+38）；拆分方案（按职责拆 `task_collab_report/remediation/step_resolve/handoff.rs` + 共享 helper）载于冻结 executor manifest `fix.split_plan`，本卡按合同显式豁免同卡拆分。
2. **同一事务双向+真实步骤判定与拒绝零新增事件/无分配完成/无状态漂移**：PASS。同一 `tx` 内 `COUNT(*) FROM task_steps` 与 `step_id` 四臂判定（`(0,None)` 放行、`(0,Some)` 拒、`(_,None)` 拒、`(_,Some)` 查 `task_steps(task_id,id)` 存在性），全部早于账本/事件写入；同版冻结证据 `logs/42_zerodrift_probe.json` 证实拒绝路径 `task_events 11→11`、分配/租约行逐字段一致、status 去挂钟字段零漂移、DB 摘要前后相同；`logs/40_daemon_roundtrip_results_r2.json` 证实 `zero_db_delta=true`、成功重放 `P2 replayed=true` 且零增量、角色/租约/fencing 检查保留（N3/N4/N5）。
3. **两方向 `E_HANDOFF_STEP_REQUIRED`、`adjudicator_returned` 仍报 `E_REMEDIATION_VERDICT_STEP_MISMATCH`、未全局禁 null、未改测试**：PASS。源码 L1816/L1823/L1843 三拒绝臂统一 `E_HANDOFF_STEP_REQUIRED`，L2130/L2144 保留 `E_REMEDIATION_VERDICT_STEP_MISMATCH`；envelope 层 L1517 仍允许 `reviewer_blocked`/stepless 收口为 null；`git diff` 仅生产单文件，测试文件零改动；单测断言 `task_collab_tests_governance.rs:3277`（双向 `E_HANDOFF_STEP_REQUIRED`）与 `:3306`（`E_REMEDIATION_VERDICT_STEP_MISMATCH`）在同版二进制下全绿。
4. **必测集合与隔离**：PASS。先 `--list` 收集 2 项并生成 required，再同版运行两条合同命令，零命中/漏跑/失败/必测跳过均为 0；独立 HOME/CARGO_HOME/CARGO_TARGET_DIR，共享 daemon 6374 未触达。
5. **证据清单普通文件与哈希一致**：PASS。冻结 executor manifest 20/20 产物、reviewer manifest 18/18 产物哈希复算一致；两份 manifest 自身 SHA-256 与交棒值一致；本证据 manifest 见 `manifest.json`。

同版一致性：候选 HEAD `aaaa673e33e80383813d67f85badda0cc9864914` 与 Reviewer manifest 一致；executor manifest SHA-256 `6bb601e5405235b4a4e2783ae20a7cd57473b83a4359ba4fe5250ed9843d58ad`、reviewer manifest SHA-256 `00783f2cd7cbe918471906acea7fd3f5ba4978b3226f4d24ee90a8c55ed679f0`、verdict_id `V-9a0672fbe912b7f70e918d40`、handoff `he-d315b132cbdb3345042c8a57`、daemon 投影 `lifecycle=review / workflow=adjudication_pending / action=ADJUDICATE` 均一致。风险与漂移：**无**（Reviewer 非阻断 suggestion F1：新真实性分支缺常驻单测，本卡禁改测试，需另立补测卡）。

# 8. 附件指针（相对本证据目录，SHA-256 见 `manifest.json`）

- `manifest.json`（本轮证据清单，普通文件；自身 SHA 在回传中给出）
- `junit/junit-AC-B5a-exact.xml`、`junit/junit-AC-B5a-filter.xml`
- `logs/01_collect_list_tokenslim.stdout.log`、`logs/02_contract_exact_tokenslim.stdout.log`、`logs/03_contract_filter_tokenslim.stdout.log`（含对应 `.stderr.log`、`.rc`）
- `logs/05_raw_list.log`、`logs/06_raw_exact.log`、`logs/07_raw_filter.log`（同版二进制原生 libtest 原件）
- `logs/08_skeleton_filter.md`、`logs/09_skeleton_exact.md`、`logs/10_environment_isolation.txt`
- `nodeids/collected.txt`、`nodeids/required.txt`、`nodeids/required_exact.txt`、`nodeids/completion_table.md`
- `scripts/cargo_test_evidence.py`、`scripts/gen_nodeid_table.py`
- `receipts/tester_receipt_sanitized.json`（无 raw lease token）
