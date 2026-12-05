# Reviewer Verdict R1 — T-1796033483311-f180e2cc

- dispatch_id: `DSP-REV-T1796033483311-R1-20261201`
- 评审代码版本：`d358431e3b293f6c8285d68f2ba24fe95f8c55ee..7f8138e4f21ee64225b4f2fe91cb1925e549a984`（5 提交，5 文件，+303）
- Task Contract：`TC-T-1796033483311-f180e2cc` rev=1 `sha256:1aa0165f620e3976bc538ec6e82213548baa7f3c6ae79f4a8f2370af608a01aa`
- Reviewer Role Contract：`rcl-T-1796033483311-f180e2cc-reviewer` rev=1 `sha256:3e8debc9adca99d95e5e7cb25b53ff50e41fdf18a89a3f943dd353bcfef34f0b`
- 审查身份：agent_id=`callwarden-alm-reviewer-t1796033483311-r1` / inst=`inst-reviewer-t1796033483311-r1-4c72be` / sess=`sess-reviewer-t1796033483311-r1-8d19f3`（独立注册，与 executor callwarden-alm-executor 无任何字段重叠）
- 结论：**PASS**（0 🔴，4 🟡，2 💭）

## 审查方法与图证据

- 逐行审阅固定区间 diff（`reviewer-r1-diff.patch`，git diff 原文）。
- 影响半径上溯：`task.contract_body.get` 分发链 `dispatch.rs::dispatch_inner → DaemonStateExt::handle_task_contract_body_get → TaskCollabStore::handle_task_contract_body_get`；CLI 链 `cli/main.py::_handle_task → route_task_read（server/daemon_client，纯 HTTP）→ fallback DaemonUnavailableError`。调用图工具（build_full_graph 刷新）本轮未使用，影响面以源码调用链复核替代（已知缺口：codegraph 刷新通道对评审非必需，handler 为新符号、无既有调用方）。
- ACL 惯例对比（固定版本 blob 复核，避免 canonical 工作树 WIP 污染）：新 handler 的 `read_task_bound_workspace` + `verify_registry_owner_for_workspace_id(peer.uid, workspace_id)` 两步与 `task.governance_projection` 读入口（7f8138e task_collab_contract.rs:1493-1495）**逐字同构**；既有 `task.contract_get`（1373）完全忽略 peer（`_peer`），新 handler 严格更强。`verify_registry_owner_for_workspace_id` 对无 authority capture 的工作区放行（task_collab.rs:2101-2106），为全仓既有惯例，非本次引入。
- canonical 工作树 WIP（他人未提交的 task_collab_contract.rs 143 行改动等）经 hunk 定位确认不触及被评审 handler 区域（1388-1473 无 hunk），未计入评审。

## AC 核销表（卡描述四条边界）

| 边界 | 证据 | 结论 |
| --- | --- | --- |
| 1. 只读 daemon RPC task.contract_body.get | handler 全部为 SELECT（7f8138e task_collab_contract.rs:1391-1473），无 INSERT/UPDATE/DELETE、无 schema 写、无 lease token 返回（测试断言 `latest.get("lease_token").is_none()`）；dispatch 仅透传参数。真实 daemon 端到端探针 `cw task contract-show --json` RC=0，返回 hash 与合同一致 | ✅ |
| 2. CLI cw task contract-show 子命令 | 解析器+分发（cli/main.py 6498-6522），参数命名与 daemon 对齐（task_id/revision int）；daemon 拒绝→RC=1；daemon 不可达→fallback 抛 DaemonUnavailableError（fail-closed，不回落本地）；固定版 7 项 CLI 测试通过 | ✅ |
| 3. 不改 schema、不改 governance projection | diff 面零 schema 迁移、零 projection 写路径；固定版回归 `test_governance_projection_returns_diagnosis_without_lease_token` 通过 | ✅ |
| 4. 不读 SQLite（CLI 纯客户端） | 7f8138e cli/main.py 无 `import sqlite3`；contract-show 分支仅经 `route_task_read`（server/daemon_client）走 daemon；convergence 纯度门禁违规仅指 cli/journal.py:18（相邻既有缺陷，非本次文件） | ✅ |

## 独立重跑测试（固定版本 7f8138e，独立 worktree，非 canonical 工作树）

> 注：canonical HEAD（2e8d991）已领先评审版本 51 提交且 5 个评审面文件有后续改动（T-1796038862042 等），故全部测试在 `git worktree add --detach` 出的 7f8138e 独立 worktree 重跑；canonical 上的首次 HEAD 运行结果已废弃删除，不作证据。

| 命令 | 结果 | 日志 |
| --- | --- | --- |
| `cargo test --manifest-path rust_ext/Cargo.toml contract_body` | RC=0，`test_contract_body_get_returns_envelope_by_revision ... ok`，1 passed/0 failed | reviewer-r1-pinned-cargo-contract_body.log |
| `cargo test --manifest-path rust_ext/Cargo.toml test_governance_projection_returns_diagnosis_without_lease_token` | RC=0，1 passed/0 failed | reviewer-r1-pinned-cargo-govprojection.log |
| `python -m pytest -q tests/test_cli_task_contract_show.py` | RC=0，7 passed/0 failed（经预 rebind 启动器运行，导入路径已验证指向 pinned worktree） | reviewer-r1-pinned-pytest-contract-show.log |
| `python -m pytest -q tests/test_cli_task_contract_show.py tests/test_cli_reference_sections.py` | RC=0，15 passed/0 failed | reviewer-r1-pinned-pytest-combined.log |
| `python cw.py task contract-show T-1796033483311-f180e2cc --json`（真实 daemon 端到端） | RC=0，返回 contract_id/rev=1/hash 与合同一致 + 完整 envelope | reviewer-r1-e2e-probe.json |

环境备注：canonical 上 cargo 首跑出现 LNK1104（cw 测试 exe 被瞬时占用，重试即过）；pytest 需 `C:\Python314\python.exe`（PATH 默认 3.13.12 无 pytest）；pinned worktree 目录名须为合法标识符且需预 rebind editable finder（见 conftest.py 自述约束）。

## 覆盖矩阵

| 改动点 | 调用方 | 覆盖 | 缺口 |
| --- | --- | --- | --- |
| `TaskCollabStore::handle_task_contract_body_get` | dispatch_inner（新分支） | 缺省/指定/缺失/非法 revision 4 用例（cargo） | 跨 UID ACL 拒绝、workspace_id 参数不一致 E_TASK_WORKSPACE_SCOPE_MISMATCH、无绑定 E_TASK_BINDING_MISSING、envelope 解析失败 internal_error 均无用例 |
| `DaemonStateExt::handle_task_contract_body_get` + match 分支 | RPC 客户端（CLI/MCP） | handler 直测覆盖分支体 | method_not_found（store 缺失）分支无独立测试；经真实 daemon 端到端探针部分弥补 |
| CLI contract-show 解析器/分发 | 终端用户 | 路由、revision int、--json、默认输出、error RC=1、不可达 fail-closed、非整数 RC=2 共 7 用例 | local daemon 模式下启动期 workspace 注册写行为无测试（见 🟡-2） |
| `_READONLY_TASK_ACTIONS` 白名单 | CLI 启动期 readonly 判定 | 无 | contract-show 未入白名单（见 🟡-2） |
| governance projection 回归 | — | 固定版回归通过 | — |

## Findings

- 🟡 `[owner_route=executor]` rust_ext/src/daemon/task_collab_tests_governance.rs — ACL fail-closed 负向用例缺失。实现侧 binding 反查+registry owner 校验已存在且与 governance projection 同构（我已逐字比对），但跨 UID 拒绝、E_TASK_WORKSPACE_SCOPE_MISMATCH、E_TASK_BINDING_MISSING 三条分支零测试覆盖；executor 自报原因是 registry 测试辅助为模块私有、超出步骤白名单。修好条件：在既有 `seed_workspace`/`seed_task_binding` 测试模式下补 3 条负向用例（或授权调整白名单后补），断言错误码即可。
- 🟡 `[owner_route=executor]` cli/main.py:94 `_READONLY_TASK_ACTIONS` — contract-show 未入只读白名单。enterprise/auto daemon 模式不受影响（`remote_task_cmd` 已跳过本地写）；local 模式下该只读命令启动期仍执行 `register_workspace`/`set_active_workspace` 本地写，且可能被 MCP 写锁阻塞后 RC=1 退出，违背"读操作不应被锁住"设计原则（cli/main.py:1290 注释原文）。修好条件：白名单加入 `contract-show`，并补一条 `assert _is_readonly_command("task", ["contract-show"])` 测试。
- 🟡 `[owner_route=executor]` docs/cli_reference.md + tests/convergence/fixtures/cli_full_params.json — 新子命令未同步进 CLI 参考文档与全参数 fixture。修好条件：补 contract-show 条目，`test_cli_reference_sections` 套件保持绿（当前 15 项已含 reference 通过，fixture 部分仍未同步）。
- 🟡 `[owner_route=executor]` tests/convergence 基线未对照复跑 — executor 报告 3 类失败（codegraph 库缺失 RuntimeError、cli/journal.py:18 client purity 软门禁、LLM 工具选对率 MCP HTTP）并自判为既有环境问题，但未在基线 d358431 复跑对照，我亦未复跑（标注：未验证）。相邻缺陷：`cli/journal.py:18` 违反 client purity 软门禁（introduced_by_change=false，不阻断当前交付，归属相邻整改）。修好条件：基线复跑证明失败集合与本次 diff 无关，或对相邻缺陷另行登记。
- 💭 `[owner_route=executor]` task_collab_contract.rs `handle_task_contract_body_get` — envelope_payload 解析失败返回 `internal_error`（"解析 Task Contract envelope 失败"），无专用错误码；fail-closed 行为正确，仅可观测性 nit，不要求本轮修复。
- 💭 `[owner_route=reviewer]` 真实 daemon 端到端仅由评审探针单点覆盖（成功路径）；`--revision N` 实机读取、daemon 拒绝实机 RC 行为未在真实 daemon 上验证（mock 测试已覆盖）。建议 adjudicator 阶段酌情补证。

## 未覆盖路径

1. daemon 侧 ACL 三条 fail-closed 分支（跨 UID / workspace scope mismatch / 无 binding）无自动化用例——实现已核对存在。
2. `handle_task_contract_body_get` 的 envelope JSON 损坏路径（internal_error）无用例。
3. dispatch 层 `method_not_found` 分支（task_collab_store 缺失）无独立测试。
4. local daemon 模式下 CLI 启动期写行为（🟡-2）无测试。
5. tests/convergence 基线对照复跑未执行（executor 与 reviewer 均未做）。
6. `--revision N` 的真实 daemon 实机读取未验证（仅 mock 覆盖 + 缺省 revision 实机验证）。

## 结论声明

无 🔴 blocker；以上 🟡/💭 不阻断当前交付。建议 adjudicator 在裁决时把 🟡-1/🟡-2 作为后续整改项跟踪。未 apply / 未 close / 未 supersede；未修改任何源码；未触碰 canonical 工作树中的他人 WIP。
