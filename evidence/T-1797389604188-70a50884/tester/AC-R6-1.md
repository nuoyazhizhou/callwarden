# AC-R6-1 · MCP 工具注册表声明 task_handoff；实现与 RPC task.handoff 同构（参数透传、错误码一致）

- AC-id: AC-R6-1 / REQ-id: REQ15-GOVHANDOFF-R6（REQ-15）
- task_id: T-1797389604188-70a50884（dispatch REQ15-GOVHANDOFF-R6-IMPLEMENT-70a50884）
- 合同: TC-T-1797389604188-70a50884 rev1 sha256:9c3c01be899b4c75ee46fe7703c23d9ff29c3f21a82b14b83e9ceefa432b3eef
- run_revision: `52c7073c63842886839e4a545ad5461aec7354ab`（冻结 HEAD）
- code_revision: `fc5c542de6a7ac4de0edff89e46ed5b4e96ac0dc`（基线）
- branch: detached HEAD（tester 一次性例外树）
- 证据时间: 2026-12-25 06:55 – 07:14 -0800

## 2. 环境指纹

- OS: Microsoft Windows 11 家庭中文版 x64（主机名 LINKPLAY-SCM）
- Python: CPython 3.14.3（C:/Python314/python.exe）；pytest 9.0.2（pluggy-1.6.0）
- CW_TEST_MODE=1；PYTHONPATH=C:/Users/wanpi/.codex/worktrees/r6-70a50884-tester;C:/git_work（批次 1）；`import callwarden` 经 sys.modules shim 强制解析 tester 树（批次 2，见偏差声明）
- Rust 批次不涉及（本卡无 cargo test）；CARGO_TARGET_DIR 未设置
- 执行工作区：C:/Users/wanpi/.codex/worktrees/r6-70a50884-tester/callwarden（tester 一次性例外树，可写/可跑测试）
- 工作区 HEAD：`52c7073c63842886839e4a545ad5461aec7354ab`（= run_revision，git status --porcelain 为空）

## 3. 命令原文

注册表断言（批次 1，cwd=tester 树根）：

```text
PYTHONPATH="C:/Users/wanpi/.codex/worktrees/r6-70a50884-tester;C:/git_work" CW_TEST_MODE=1 \
C:/Python314/python.exe -m pytest --import-mode=importlib \
  tests/test_mcp_tools_naming.py tests/test_category_source.py tests/test_mcp_alwaysload_meta.py \
  tests/test_route_matrix_generation.py tests/convergence/test_m1_route_matrix.py \
  tests/test_coverage_manifest_script.py \
  --junitxml=<evidence_root>/reports/junit-batch1-canonical.xml -v
```

隔离 daemon 实跑（批次 2，脚本 `scripts/verify_r6_handoff.py`）：

```text
C:/Python314/python.exe <evidence_root>/scripts/verify_r6_handoff.py
# 内部：_w3_harness.setup_w3_client(tmp, ws_root, ws_id=1) 起隔离 daemon
#   → agent.register（五字段）→ task.create（1 步 implement）→ task.claim → task.report
#   → lease.acquire(executor) → FastMCP in-memory call_tool("task_handoff", 正例参数)
#   → 负例1（lease_token="" + fencing_counter=0）MCP 与 route_rpc 双路径对照
#   → 负例2（真实 token + fencing_counter+999）MCP 与 route_rpc 双路径对照
#   → task.events 读回 → lease.release → 关停 daemon
```

## 4. 统计

- 批次 1（junit-batch1-canonical.xml）：collected=74 passed=73 failed=0 error=0 skipped=1 xfail=0；rc=0
- 批次 2（r6_handoff_result.json）：steps 7/7 OK，OVERALL=PASS，脚本 rc=0
- 本 AC required 节点 2/2 passed：`test_task_handoff_category_and_cli_mapping`、`test_task_handoff_rpc_isomorphism_and_registration`

## 5. 必需 nodeid 完成表（由 junit 解析脚本生成）

| nodeid | outcome |
|---|---|
| `tests.test_mcp_tools_naming::test_task_handoff_category_and_cli_mapping` | passed |
| `tests.test_mcp_tools_naming::test_task_handoff_rpc_isomorphism_and_registration` | passed |

## 6. 关键输出

注册表快照（reports/registry_snapshot_task_handoff.json）：task 类别 40 工具含 `task_handoff`（紧随 task_close），`TOOL_CLI_MAPPING["task_handoff"] == ("task handoff", "结构化交接")`，全表 258 工具。

隔离 daemon 正例回执（真实 lease/fencing）：

```text
task_id=T-R6-TESTER-4934370a  step_id=S-1798211622502-7e3e5f08
lease: L-55d1687c4572b8b6 role=executor fencing_counter=1 token=[REDACTED len=64]
request_id=req-r6-tester-handoff-4251ebca1137
响应: {"task_id": "...", "status": "review", "event_id": 8, "request_id": "req-r6-tester-handoff-4251ebca1137",
       "remediation_step_id": null, "replayed": false, "assignment_id": "A-227fe8b7be9bffe4b6c14d87"}
task.events: 8 条，reason_code 序列 created→assignment_queued→claimed→assignment_claimed→reported
             →assignment_completed→assignment_queued→handoff_structured（event_id=8 即 handoff 入账）
```

负例（MCP 工具路径 vs route_rpc 直连 RPC 路径，错误码逐字符串一致）：

```text
缺凭证(lease_token="", fencing_counter=0):  MCP=E_LEASE_REQUIRED      RPC=E_LEASE_REQUIRED      match=True
无效 fencing(真实 token, counter+999):      MCP=E_LEASE_FENCING_STALE RPC=E_LEASE_FENCING_STALE match=True
零写入核验: 负例后 status=review 不变、events=8 不变
```

## 7. 判读

- 结论：**PASS**
- 理由：注册表声明 + 参数契约与 RPC 同构（AST/wire 双断言，参数集合从 Rust handler 单源提取）均由 required 节点证实（判据 ②）；隔离 daemon 实跑正例成功且 handoff_structured 事件入账、两负例错误码与 RPC task.handoff 完全一致（判据 ②/③/⑥；批次 1 rc=0、collected=74>0）。

## 8. 附件指针

- reports/junit-batch1-canonical.xml（sha256 见 manifest）
- reports/registry_snapshot_task_handoff.json
- logs/r6_handoff_result.json、logs/r6_handoff_run.log
- daemon_data_root_archive/（隔离 daemon 数据根归档；task.db 为空壳系 WAL 归档排除 -wal 所致，事件账本以 task.events RPC 回执为准）

## 偏差声明（tester 如实记录）

1. **daemon 二进制**：隔离 daemon 使用 canonical 主仓 release 产物 `cw-daemon.exe`（sha256 beddc2154bea9c20a213ec235bfab49bf9021c8cbec13e5230e6d254ba12e857，基线 fc5c542d 构建）。等价性证明：候选相对基线的 Rust 侧全部 diff 仅 `rust_ext/src/daemon/route_matrix.rs` +1 行 ToolRoute 镜像（task_handoff 条目），task.handoff RPC handler 零改动（`git diff --stat fc5c542d..52c7073c -- rust_ext/` = 1 file, +1）。二进制只读使用，经 `_w3_harness._private_daemon_binary` 私有副本 spawn，未替换共享 runtime/current。
2. **客户端解析**：site-packages 的 editable install 将 `import callwarden` 指向 canonical 主仓（基线，无 task_handoff）。脚本以 sys.modules shim（同 tests/test_cli_084_http_rpc.py 模式）强制解析 tester 树，并以显式 endpoint+manifest 构造 route_rpc 单例——attempt2 曾因依赖 env 发现触发 autostart 撞生产 daemon（127.0.0.1:6374）告警 E_DAEMON_ALREADY_RUNNING，该次正例为客户端 "Unknown tool"、负例为传输层 fail-closed，未对生产 daemon 产生任何写入；attempt3 起显式绑定后无此风险。
3. **失败尝试保留**：attempt1（缺 adjudicator 角色合同 → E_TASK_CONTRACT_BOOTSTRAP_ROLE_SOURCE）、attempt2（Unknown tool / E_HTTP_DAEMON_UNAVAILABLE）、attempt3（事件过滤器键名错误）产物均以 `-attemptN-*` 后缀保留在 logs/ 与 daemon_data_root_archive.attemptN-*/。
