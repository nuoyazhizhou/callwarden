# Step #1 证据：fix pyproject.toml（含 server/tests 搭车导入清理）

- task: T-1798224762221-d28a77dc（LEFTOVER5-R1 pyproject F401 豁免收口）
- step: S-1798224762227-d2da7c3c 之后的 #1 fix pyproject.toml
- 基线 HEAD: a95b9ae212fb92055eb9dea1bda2c0361c97976c
- snapshot: e1edc9a198a73205（snapshot.publish 现场返回）

## 变更清单（15 个白名单文件）

### server/（五分类②真实未用导入，4 文件）
1. `server/agent_protocol.py` — 删顶层 `import subprocess`（step #0，全文件仅 import 行 1 处）
2. `server/agent_watcher.py` — try/except ImportError 块内删除 4 个 watchdog 事件导入
   （FileModifiedEvent/FileCreatedEvent/FileDeletedEvent/FileMovedEvent）：
   探测语义由 Observer/FileSystemEventHandler/HAS_WATCHDOG 承担；4 个事件类全仓
   无引用（含 re-export，cli/main.py、tests/test_cw_agent_watcher.py、
   release/pyinstaller/entry_cw_agent.py 仅导入 run_agent_watcher_loop/HAS_WATCHDOG/
   AgentWatcher/_AgentChangeHandler）；保留 Observer 与 FileSystemEventHandler。
3. `server/daemon_mutex.py` — 删 try 块内 `from ctypes import wintypes`
   （实际只用 ctypes.windll/GetLastError，wintypes 零引用）
4. `server/metrics.py` — 删 try 块内 `from ctypes import wintypes`
   （实际只用 ctypes.Structure/c_ulong/c_size_t/windll，wintypes 零引用）

### tests/（五分类③测试未用导入，11 文件 12 条，ruff --fix 逐条 safe fix）
- convergence/test_graph_model_adapters.py: sys
- test_cert_expiry_monitor.py: HTTP_DEFAULT_TIMEOUT
- test_cli_daemon_stop.py: pytest
- test_client_cert_auto_renew.py: os
- test_d2_concurrent_read_during_long_write.py: pytest
- test_d3_real_process_spawn_guard.py: pytest、HttpDaemonRpcClient
- test_http_compat_read_cutover.py: patch（保留在用的 MagicMock）
- test_http_index_job_cutover.py: patch（保留在用的 MagicMock）
- test_mcp_server_full.py: time
- test_remote_snapshot_upload.py: sqlite3
- test_shared_task_writer.py: os

### pyproject.toml（收紧 per-file-ignores）
- 撤销 `"server/agent_watcher.py" = ["F401"]`（处置后 0 条 F401）
- 撤销 `"server/daemon_mutex.py" = ["F401"]`（同上）
- 撤销 `"server/metrics.py" = ["F401"]`（同上）
- 保留 `"cli/main.py"`（①真实探测：release.config_loader try/except 双路径 fallback，
  load_config 等均在用）
- 保留 `"db/db_lsp.py"`（①真实探测 + db/ 本卡禁触）
- 注释块更新：登记 LEFTOVER5-R1 收口账目与撤销原因

## 五分类总表

| 分类 | 处置 | 条目 |
|---|---|---|
| ①真实 try/except 探测 | 保留豁免 | cli/main.py（探测 release 子包）、db/db_lsp.py（探测 pylsp） |
| ②真实未用导入 | 删除 | agent_protocol.py subprocess、agent_watcher.py watchdog×4、daemon_mutex.py wintypes、metrics.py wintypes |
| ③测试未用导入 | 删除 | tests/ 11 文件 12 条 |
| ④db/db_base.py 20 条 | 不触碰 | 留待其任务收口（豁免与文件均未动） |
| ⑤未跟踪备份目录 | 不动 | docs/testing/.backups/ 等未触碰 |

## 验证

1. AC1 `ruff check --isolated --select F401 server/ scripts/` → All checks passed（0 条）
2. AC1 tests/ isolated → All checks passed（0 条）
3. AC2 项目配置 `ruff check server/` → All checks passed；`ruff check pyproject.toml` → All
   checks passed；`ruff check tests/` → 7 条全部既有（E402×1 test_cli_journal.py、
   F821×3 test_d2_concurrent_read_during_long_write.py 基线已证 4→3、F841×3
   test_req15_receipt_isolated.py，均非本卡引入、非 F401 类）
4. AC3 11 文件合跑：69 passed / 4 failed / 0 error。4 failed 全部为
   test_http_compat_read_cutover.py 的 tools_summary `@mcp.tool(meta=...)` TypeError，
   用 git show HEAD 版本合跑复现完全相同 4 failed（既有失败，FastMCP 兼容问题，
   与本卡 patch 导入删除无关）；首轮合跑曾出现的 1 个 teardown ERROR
   （Production_Data_Root 守卫发现并行会话 wb-exec-docalign 的 credentials.bin）
   为并行会话写文件时间窗口重叠的偶发环境错误，基线合跑与本版复跑均无。
5. AC4 git status：本卡修改严格为 15 个白名单文件（4 server + 11 tests + pyproject.toml
   共 16 处 diff 中的 15 文件 + pyproject）。工作树另有 docs/architecture.md、
   tests/test_architecture_doc.py 两个文件的未提交修改，经时间戳核实为**并行会话
   OBS003 WIP 实时写入**（17:18/17:21 仍在变化，非本卡修改，未触碰、不纳入提交）。
