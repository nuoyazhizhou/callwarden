# 全量 pytest 分片复跑报告（2026-12-14）

> 执行人：钟守一（callwarden-alm-team-lead）
> 范围：`tests/` 全部 541 个 test_*.py，`-m "not slow"`，`--ignore=convergence`
> 方式：前台分 6 批（80/90/90/90/90/101 文件），绕开后台进程存活窗口限制；解释器 `C:/Python314/python.exe`（py3.13 无 pytest），`PYTHONPATH=C:/git_work CW_TEST_MODE=1`
> 前置：route matrix 门禁已恢复（`verify_route_matrix` 257 三向一致：names(T)==names(M)==mirror=257，dispatch/白名单/compat 三向一致）——并行会话 cargo fmt 拆行问题已消除

## 1. 总量

| 批次 | 文件数 | FAILED | ERROR |
|---|---|---|---|
| batch1（001-080） | 80 | 12 | 0 |
| batch2（081-170） | 90 | 65 | 0 |
| batch3（171-260） | 90 | 85 | 0 |
| batch4（261-350） | 90 | 3 | 0 |
| batch5（351-440） | 90 | 16 | 0 |
| batch6（441-541） | 101 | 51 | ~15 |
| **合计（去重后）** | **541** | **232** | **~15** |

六批均跑到 100%（无中断），对比首轮 159 F（guard 错误为主体）→ guard 修复有效；红点主体已变为**测试基建 fake 签名漂移**（可枚举根因），非 guard 类环境错误。

## 2. 根因分类（按家族）

### 家族 A：FakeMCP `tool()` 缺 `meta` kwarg —— 约 108 例（最大族）
- 生产侧 `server/tools/tools_summary.py:221` 等 3 处已用 `@mcp.tool(meta={"anthropic/alwaysLoad": True})`；
- 测试侧 `_FakeMCP.tool()` / `_register_tools.<locals>.tool_capture()` 签名未同步 → `TypeError: unexpected keyword argument 'meta'`。
- 波及文件（按例数）：test_http_native_read_cutover(24)、test_http_governance_error_cutover(18)、test_defect_read_rpc_http(12)、test_differential_harness(8)、test_job_read_rpc_http(7)、test_git_read_rpc_http(6)、test_http_compat_read_cutover(4)、test_query_stats_rpc_http(10)、test_semgrep_findings_rpc_http(4)、test_coverage_review_rpc_http(7)、test_daemon_identity_routing、test_defect_edit_stats_rpc_http(2) 等。

### 家族 B：route fake 缺 `fallback` 参数 —— 约 47 例
- 生产侧 `cli/main.py` 调 `route_task_read/write(method, params, fallback=...)`（`server/daemon_client.py:3776/3854` 路由函数已支持）；
- 测试 fake 仍为 `_fake_route(method, params)` → `TypeError: missing 1 required positional argument: 'fallback'`。
- 波及：test_cli_074/076/077/078/080/081/082/083/089/090/093_http_rpc（合计 ~50）、test_cross_project_workspace_binding(4)、test_task_create_workspace_binding(4)、test_cli_contract_revise_preflight(3)、test_cli_task_claim_recover、test_cli_task_contract_show、test_cli_consistency 等。

### 家族 C：生产属性改名，测试引用旧名 —— 6 例 + 6 ERROR
- `DaemonClient._workspace_instance_id` → `workspace_instance_id`（`server/daemon_client.py:1233`），test_srv_006/012/013 仍用旧属性 → AttributeError（含 fixture 级 ERROR）。

### 家族 D：文档漂移 —— 9 例
- `docs/architecture.md` 声明 v61 vs `db/schema.py SCHEMA_VERSION=v62`（1 例）；
- `test_reopen_docs_structure.py` 7 例（AGENTS.md/architecture.md reopen 段结构断言）；
- `test_doc_consistency_2026_07_20.py` 1 例。

### 家族 E：c17 写路由落库为空 —— 8 例（待深查）
- `test_c17_admin_route_workspace_authority.py` 8 例：写入后读取 `实得 []`，疑似 workspace 写路由与测试读取的 DB 不一致（workspace 路由漂移），需单独取证。

### 家族 F：环境性 —— ~15 ERROR（已知非缺陷）
- `test_windows_daemon_e2e.py`：sandbox 拦截 WMI/Start-Process（memory 既有记录），假阳性。

### 散点（约 40 例，逐个待归因）
G29 wiring(2：lib.rs 未注册 compute_frontier_with_budget)、coverage_manifest(2)、mcp_tools_naming(1)、mcp_response_budget profile 子集(1)、mtls 403(1)、phase8 metrics tool_count(1)、refresh_shared_runtime_maintenance(1)、p7 bench schema 镜像(2)、integration_full_matrix(1)、http_daemon_client envelope(1)、bootstrap_capture(2)、p0b legacy attestation(1) 等。

## 3. 结论与建议

1. **guard 修复验证有效**：首轮 159 F 以 guard 错误为主体；本轮红点 232 集中在 3 个可枚举 fake 签名漂移根因（A/B/C ≈ 161 例），无 guard 类环境错误复现。
2. **修复路径建议**：A/B/C 为测试-only 机械修复（FakeMCP.tool 加 `meta=None`、route fake 加 `fallback=None`、srv 测试属性改名同步），可一张 planner 卡收口；D 需文档侧补 v62 声明与 reopen 段；E 需先取证再定范围；F 登记为 known-red（sandbox 环境）。
3. **MASKING 判据**：A/B/C 修复属「测试基建对齐生产 API」，不放宽任何生产断言，不属 MASKING；修后须抽验同族文件由红转绿。
