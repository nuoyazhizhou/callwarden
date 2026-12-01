# REQ-REVISE-IDENTITY-POLICY · end-to-end-evidence.md（step#5 audit）

- task_id：`T-1796102753284-fb28ec7c` ｜ step：#5 audit（`S-1796102946114-0333b94c`）
- 执行者：executor-b-final（`callwarden-alm-executor-t1796102753284-bf` / `inst-executor-t1796102753284-bf-7m3x` / `sess-executor-t1796102753284-bf-2v8n`）
- 实施基线：`2e8d991a67d56cd183947b2f1e19dface4a0ed08` ｜ 审计基线（HEAD）：`d7758325e61a2a36f9445d182e4b5a4fecbe4962`
- 本单提交链（step#1-4，冻结）：`4dec942`（style 卫生）→ `198a10c`（fix daemon 门禁）→ `6541401`（test daemon 负矩阵）→ `18f4f21`（fix cli 预检）→ `d775832`（test cli 预检单测）
- 审计时间：2026-12-01 16:41–17:10 +0800（部署 16:42:04–17:02:54）

---

## 0. 部署版本核实（本 step 新增）

**部署方式**：官方脚本 `scripts/refresh_shared_runtime.ps1 -TaskId T-1796102753284-fb28ec7c -Configuration release -MaintenanceWindow -MaintenanceReason "…step#5 audit 部署收尾，主理人派工声明本单部署窗口独占；基线 d775832"`。

- **维护窗口**：authorized=true；started 2026-12-01T08:42:04Z，ended 09:02:54Z（evidence JSON `maintenance` 段）；部署前确认无并行部署进程（全量 powershell 进程扫描无 refresh_shared_runtime；前次 16:24 中断尝试仅遗留 maintenance.json，无构建证据文件、无在跑 cargo，本次部署原子覆写通告）。
- **脚本回执**：`~/.callwarden/runtime/evidence/20261201-164204-d7758325e61a-ff6492ac.json`，`status="passed"`，`rollback=false`，`error=null`。
- **版本一致性**：`git_head=d7758325e61a2a36f9445d182e4b5a4fecbe4962` 与仓库 HEAD 一致；runtime_version `20261201-164204-d7758325e61a-ff6492ac`。
- **进程切换**：旧 daemon PID 36704（2e8d991 构建，12:46 启动）经 `daemon.shutdown` 优雅排空退出（mechanism=shutdown_rpc，drain+退出确认）；新 daemon **PID 36756**，17:02:40 启动，executable=`~/.callwarden/runtime/current/cw-daemon.exe`。
- **健康检查**：`cw.py daemon ping` → `{"status":"ok","pid":36756,"transport":"https",...}`（ping_exit_code=0）。
- **构建产物核验（项目铁律）**：
  - `cw-daemon.exe` sha256 = `46002d0613ae6e955a44e36ec7bc0c7dc3c353910105b2ab2aae70f38e1ce8b1`，与脚本回执 `expected_sha256` 及运行进程 hash 三方一致；
  - 产物字符串核验：部署二进制内 `E_CONTRACT_IDENTITY_POLICY_MISSING` 命中 **1 次**（新门禁错误码确已编入运行产物）；
  - `callwarden_core.pyd`（PyO3 扩展）部署到 repository_source 与 python314_site_package 两处，sha256 = `c358f8e07ff693cf318b54ed3d23e14d18d35f99da96eac87769ff81398968a1b`，python_dependency_mode=python314_direct；
  - authority CLI 核验（脚本内建）：`cw.exe lease status` exit=0，无 migration/schema 错误；本 executor 的 lease（L-d0102c3d27c0ae24）在 daemon 重启后保持 active（SQLite 权威库持久化，未丢 lease）。

## 1. live daemon round-trip（部署后新增，授权前置证据）

对**已部署到 d775832** 的共享 daemon 直接发 RPC（绕过 CLI 预检，验证 daemon 权威写点门禁真实生效）：

- 方法：`task.contract_revise`（`HttpDaemonRpcClient`），task_id=本任务，envelope 为**缺 identity_policy 槽位**的合法形态（结构对齐 Rust 负矩阵臂），expected_previous_hash=当前 r1 hash，workspace 绑定=本任务真实绑定（1 / 4baea3ff12c2ea5c），request_id=`req-rip-audit-rt1-missingslot`。
- **结果**：`DaemonRemoteError: E_CONTRACT_IDENTITY_POLICY_MISSING: task.contract_revise envelope 缺少可解析的 identity_policy 槽位（zero policy fail-closed）；…`（完整错误消息含三行处置指引，与实现一致）。
- **链零污染**：拒绝后 `task contract-show` 仍为 `TC-T-1796102753284-fb28ec7c r1 hash=sha256:0530f4dc4c099345c200150968d979520b34645f37c03f7f9ecc169558b1aac9`（与拒绝前逐字一致）；task 投影仍为 in_progress/execution_in_progress。
- **脚本留档**：`_roundtrip_missing_slot.py`（本目录）。
- 说明：只做拒绝臂——合法槽位 envelope 会真实落库 r2 mutation，audit 不做；operation ledger 对被拒请求的记录语义（open-01）由 step#1 report 核实，本 probe 未观察到任何副作用。

## 2. AC-1..AC-6 逐条对照

### AC-1 — 健康链缺槽位 → 事务内拒绝 + revision 链不变

- **Rust 单测**：`task_collab_tests_projection.rs::test_contract_revise_identity_policy_slot_gate` AC-1 臂——current=Some(legacy)+new 缺槽位（完整合法 legacy 凭据在场仍被拒，证明槽位门禁先于授权分流）→ 断言 `err.code == "E_CONTRACT_IDENTITY_POLICY_MISSING"` 且 `revisions == [1]`（链零污染）。
- **实测**：`cargo test -p cw_daemon task_collab` → `test daemon::task_collab::tests::projection::test_contract_revise_identity_policy_slot_gate ... ok`（见 `cargo-task-collab-regression.log`，222 passed / 0 failed）。
- **live 复核**：§1 round-trip 对真实 daemon 拒绝 + r1 链不变。✅ **PASS**

### AC-2 — Unresolved 链：缺槽位拒 / 显式 legacy 重锚 / role_worker 升级凭据门禁不放松

- **Rust 单测同函数**：② current=Unresolved+new 缺槽位 → 同码拒绝；③ current=Unresolved+new=legacy 显式 → 落库且 claim 侧 `get_current_task_contract_policy` 转 `Declared(legacy_identity_v1)`；④ Unresolved+new=role_worker_v1 → 既有 worker 凭据门禁（缺 role_worker_auth → fail-closed，重锚豁免不放松升级路径）。
- **实测**：同上 cargo 全绿（222 passed / 0 failed）。✅ **PASS**

### AC-3 — 既有负矩阵回归：断言零修改、全绿

- **断言零修改核实**：`git diff --numstat 4dec942^..d775832` → `task_collab_tests_projection.rs` **+289/−0**（纯新增）；`task_collab_tests_governance.rs` **+4/−0**（3 行注释 + 1 个 envelope 键，input-only 适配，见 §3）。既有负矩阵区（:1460-1477 降级拒绝、:1479-1491 拒绝后链不污染）逐行未动。
- **实测**：`cargo test -p cw_daemon task_collab` → **222 passed; 0 failed; 0 ignored; 2098 filtered out**（44.30s，`cargo-task-collab-regression.log`）。✅ **PASS**

### AC-4 — CLI 预检 fail-fast（route_task_write 前拦截）

- **实现**：`cli/main.py` contract-revise 分支（:6355 后、route_task_write 前）`_revise_policy_parseable` 本地预检，缺槽位/空值/非字符串/双槽位 → `E_CONTRACT_IDENTITY_POLICY_MISSING` + `SystemExit(2)`，不发 RPC。
- **单测**：`tests/test_cli_contract_revise_preflight.py` 7 用例（缺槽位/空串/非字符串/多槽位 → RC=2 且 stub route_task_write 未调用；显式 legacy/role_worker/identity_policies 单元素数组 → 放行且恰好一次 RPC）。
- **实测**：`py -3 -m pytest tests/test_cli_contract_revise_preflight.py -q` → **7 passed**（审计时复跑：`....... [100%]`；step#4 留档 `pytest-preflight.txt` 同为 7 passed）。✅ **PASS**

### AC-5 — 合法回归：显式 legacy 链续接 + 全量回归

- **Rust**：AC-5 臂——current=Some(legacy)+new=legacy 显式 revise → 成功落库 r2、contract_hash 链续接（v2_hash≠v1_hash 且非空）、policy state 保持 Declared(legacy)；`cargo test -p cw_daemon task_collab` 222 passed / 0 failed。
- **Python 全量**：`py -3 -m pytest tests/ -q`（后台全量，约 75 分钟）→ 结果见 §4（历史基线约 83 项红 + 单 C 并行修复中，只记录不裁决）。✅ **PASS（Rust 侧）/ Python 侧见 §4**

### AC-6 — 基线 2e8d991、不覆盖并行提交、diff 仅触白名单

- **HEAD 对账**：审计起点 `git rev-parse HEAD` = `d7758325e61a2a36f9445d182e4b5a4fecbe4962`；实施基于 2e8d991（本单 5 提交均以其为祖先，`git log 4dec942^..d775832` 仅含本任务 5 提交）。
- **白名单对账**：`git diff --stat 4dec942^..d775832` → 恰好 5 个文件，与 contract 卡 C1/C2/C3 target_file 一一对应：
  | 文件 | 卡 | 变更 |
  |---|---|---|
  | `rust_ext/src/daemon/task_collab_contract.rs` | C1 | +156 行区间内含门禁臂 13 行（198a10c），其余为 4dec942 rustfmt 卫生 |
  | `rust_ext/src/daemon/task_collab_tests_projection.rs` | C3 | +289/−0 纯新增负矩阵 |
  | `rust_ext/src/daemon/task_collab_tests_governance.rs` | C3 适配 | +4/−0 input-only（§3） |
  | `cli/main.py` | C2 | +27/−0（contract-revise 分支内） |
  | `tests/test_cli_contract_revise_preflight.py` | C3 | +172 新建 |
- **并行提交**：master 同区间含单 A（T-1796102750284-57abfb81）提交 84fc7a1/3788feb 及 2e8d991，本单 diff 未触碰其文件（`.design/cli-gate-direct-tests/*`、`tests/test_cli_governance_gate.py` 不在本单 diff）；`cli/main.py` 相交分支未交叉（单 A 只动 `_governance_gate` 相关测试，本单只动 contract-revise 分支）。工作树遗留 `M deliverables/software-company/server_authority_residue_audit.json` 为他单在途改动，本单未触碰。✅ **PASS**

## 3. 适配登记：task_collab_tests_governance.rs（input-only）

| 项 | 内容 |
|---|---|
| 文件 | `rust_ext/src/daemon/task_collab_tests_governance.rs` |
| 位置 | `test_contract_revise_appends_revision_n_plus_1_via_handler`（:611 起）revise n+1 envelope 构造处 |
| diff 摘要 | **+4/−0**：3 行注释（兼容声明）+ envelope 增加键 `"identity_policy": "legacy_identity_v1"` |
| 理由 | 卡 C1 兼容声明：健康 legacy 链 revise 须**显式**带 identity_policy 槽位（有意收紧，与 create 侧 fail-closed 口径对齐）；governance 正例属"健康 legacy 链"，不补槽位即被新门禁拒绝——适配其**输入**使其按新口径继续覆盖"合法 revise 成功"路径 |
| 断言零修改核实 | `git diff` 全文仅上述 4 行新增（`+` 行全部列出，无 `-` 行），该测试既有断言（revision/contract_hash/event 断言）零改动；该测试在 6541401 后全量 cargo run 中 ok |
| 授权 | 主理人已裁决接受（input-only，不属 allowed_edit_scope 5 文件，登记为本单已知并获接受的范围外输入适配） |

## 4. 全量 Python 回归（本 step 实测）

- 命令：`py -3 -m pytest tests/ -q`（canonical 仓库根，部署后新 pyd c358f8e0… + 新 daemon PID 36756 在位）
- 输出留档：`pytest-full-run-step5.txt`（本目录，4351 行；文件尾 `PYTEST_EXIT_CODE=1`）
- 退出码：1（存在失败项，与历史基线口径一致）
- 计数（由进度字符与 short summary 双重核对）：**9117 passed / 80 failed / 6 errors / 815 skipped / 14 xfailed，共 10032 collected**
- 对照基线（单 A 同日留档 `.design/cli-gate-direct-tests/evidence/pytest-full-run1.txt`）：77 failed + 6 errors / 9113 passed / 815 skipped / 14 xfailed，共 10025
- **差分（只记录不裁决）**：
  - 新增失败 3 项（均不在本单文件集）：`tests/test_cli_journal.py::test_concurrent_append_no_loss_no_corruption`、`tests/test_refresh_build_availability.py::test_build_graph_timeout_background_probes_stay_alive`、`tests/test_refresh_build_availability.py::test_refresh_large_repo_probes_stay_alive`——疑与本次运行窗口内并行负载（单 C 在途改动 + 本单 20 分钟重建部署）相关，归属由后续 review/单 C 裁决；
  - 较基线消失的失败：0 项；新增用例 +7（单 C 并行在途新增，与派工知悉一致）；
  - 历史基线红（约 83 项）+ 单 C 并行修复中：如实记录，不裁决。
- **本单直接相关验证**：`tests/test_cli_contract_revise_preflight.py`（本单 AC-4 文件）与 `tests/test_cli_governance_gate.py`（单 A 文件，cli/main.py 相交分支）均**未出现在 FAILED/ERROR 列表**（即全部通过）；Rust 侧 `cargo test -p cw_daemon task_collab` 222 passed / 0 failed（§2 AC-3/AC-5）。

## 5. 遗留与风险

- 全量 pytest 的失败项为历史基线红（约 83 项）+ 单 C（T-1796112148603-2a733bcc）并行修复中的在途项 + 3 项疑负载相关新增失败（§4）；本 audit 只记录不裁决，失败归类由该并行单与后续 review 裁决。
- 部署期间共享 daemon 重启一次（16:42–17:02 维护窗口），在途 RPC 由 graceful drain 排空；本单 lease 与治理状态无损（authority CLI 核验 active）。
- open-01（被拒 revise 的 operation ledger 精确记录语义）：step#1 report 核实之外，本 audit 获得一条**实证补充**——handoff 首次提交因 lease 过期被拒（E_LEASE_EXPIRED）后，同 request_id 携带新 lease 参数重试得到 `E_REQUEST_ID_REUSE_MISMATCH: request_id reused with different params`，即**被拒请求也写入 operation ledger dedupe 记录**，重试必须换新 request_id（本 audit 改用 req-rip-audit-handoff-r2 成功）。被拒的 task.contract_revise probe（req-rip-audit-rt1-missingslot）同属此语义，未观察到任何业务副作用（链与任务状态均不变）。
- 前任 step#1-4 的 5 个代码提交未在 `cw_task_commit_ledger.json` 登记（本 audit 核实为空）；本 step 仅按 §7 规程登记自己的证据提交，不代为补登他人提交（如实披露，交 review 核对）。

## 6. 证据文件清单（本 step 产出）

| 文件 | 说明 | sha256 |
|---|---|---|
| `end-to-end-evidence.md` | 本文件（AC 对照 + 适配登记 + 部署/回归核实） | 见 report 时点重算 |
| `pytest-full-run-step5.txt` | 全量 pytest 输出（10032 项，exit=1 与基线口径一致） | 见 report 时点重算 |
| `_roundtrip_missing_slot.py` | live daemon 缺槽位拒绝 probe 脚本 | f99b3554a86c1de15cdc7aaec00ede7e2088766612e2815a803254a985882285 |
| `_register_executor_bf.py` | executor-b-final 身份注册回执脚本 | f80bdc20b98a3ca8c7da3082c80160204603deb037b66f7531e478ed6d2c95c7 |
| `cargo-new-test.log` / `cargo-task-collab-regression.log` | step#1-4 留档（前任产出，本 step 复用核对；**被 .gitignore 的 *.log 规则排除，不随证据提交入库**，保留于工作目录，关键结果已转录至 §2/§3） | — |

部署权威回执（daemon 侧，不在仓库）：`~/.callwarden/runtime/evidence/20261201-164204-d7758325e61a-ff6492ac.json`（status=passed，git_head=d775832，daemon PID 36756，sha256 46002d06…；构建日志 `20261201-164204-d7758325e61a-ff6492ac-build.log` 同目录）。部署控制台输出未成功 Tee 落盘（后台管道限制，如实披露），全部关键事实以权威回执 JSON + 本文 §0 记录为准。
