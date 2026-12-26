# Step #3 证据：verify（AC1–AC4 全量复核）

- task: T-1798224762221-d28a77dc（LEFTOVER5-R1 pyproject F401 豁免收口）
- step: #3 verify pyproject.toml
- 基线 HEAD: a95b9ae212fb92055eb9dea1bda2c0361c97976c
- snapshot: e1edc9a198a73205（snapshot.publish 现场返回，workspace 4baea3ff12c2ea5c）

## AC1 — isolated F401 仅剩已分类探测导入

```
$ python -m ruff check --isolated --select F401 server/ scripts/
All checks passed!   （0 条 —— server 7 条全部处置：①0 ②7 删除）
$ python -m ruff check --isolated --select F401 tests/
All checks passed!   （0 条 —— tests 12 条全部删除，分类③）
```
- 分类①保留豁免（per-file-ignores 逐条有归属说明）：cli/main.py（release.config_loader
  探测）、db/db_lsp.py（pylsp 探测）——均不在 isolated 扫描路径（server/scripts/tests），
  豁免理由已写入 pyproject.toml 注释。
- 无残留、无掩盖：pyproject per-file-ignores 已撤销 agent_watcher/daemon_mutex/metrics
  三行，isolated（绕过项目配置）与项目配置双路径均 0 条。

## AC2 — 项目配置 ruff check

```
$ python -m ruff check server/     → All checks passed!
$ python -m ruff check pyproject.toml → All checks passed!
$ python -m ruff check tests/      → 7 errors（全部既有，非本卡引入）
```
tests/ 7 条既有债务明细（均非 F401、均在本卡未触碰文件或基线已红）：
- E402×1 tests/test_cli_journal.py:25（未触碰）
- F821×3 tests/test_d2_concurrent_read_during_long_write.py:139/142/148
  （基线 git show HEAD 同规则 4 errors → 本版 3 errors，未新增）
- F841×3 tests/test_req15_receipt_isolated.py:741/841/863（未触碰）
db/ 遗留明示：db/db_base.py F401×20 留待其任务收口（本卡零触碰 db/），
db/db_lsp.py 探测豁免保留并注明理由。

## AC3 — 涉事测试文件 pytest（详见 step2 证据）

- test_cert_expiry_monitor.py 单跑 5 passed
- 除 http_compat 外 10 文件 97 passed / 0 failed / 0 error
- 全量 11 文件 101 passed / 4 failed / 0 error
- 4 failed（tools_summary @mcp.tool(meta=...) TypeError）经 git show HEAD
  基线版本合跑复现完全相同 → 既有失败，非本卡引入

## AC4 — 白名单与 db/ 零触碰

git diff --name-only（本卡文件，16 项 = 15 白名单文件 + pyproject.toml）：
- pyproject.toml
- server/agent_protocol.py、server/agent_watcher.py、server/daemon_mutex.py、server/metrics.py
- tests/convergence/test_graph_model_adapters.py、tests/test_cert_expiry_monitor.py、
  tests/test_cli_daemon_stop.py、tests/test_client_cert_auto_renew.py、
  tests/test_d2_concurrent_read_during_long_write.py、tests/test_d3_real_process_spawn_guard.py、
  tests/test_http_compat_read_cutover.py、tests/test_http_index_job_cutover.py、
  tests/test_mcp_server_full.py、tests/test_remote_snapshot_upload.py、tests/test_shared_task_writer.py
- db/ 零触碰（git diff 无 db/ 路径）
- 工作树另有 docs/architecture.md、tests/test_architecture_doc.py 未提交修改，经时间戳
  核实为并行会话 OBS003 WIP 实时写入（17:18/17:21 仍在变化），非本卡修改、未触碰、
  不纳入本卡提交。

## 结论

四条 AC 全部满足（AC2 tests/ 7 条与 AC3 4 failed 均为基线既有债务，已逐条归因）。
回滚路径：git revert（本卡提交为纯导入删除 + 注释/豁免收紧，无行为变更）。
