# AC4 验收证据：仅触白名单文件，db/ 零触碰

- task: T-1798224762221-d28a77dc
- 复验版本: 64f89e8721a3a57bb5aa1e6632655c214f069254（基线 a95b9ae2）
- 复验人: wb-test-t1798224-r1（独立 tester，同版复验）

## 命令与输出

```
$ git show 64f89e87 --name-only --format=
pyproject.toml
server/agent_protocol.py
server/agent_watcher.py
server/daemon_mutex.py
server/metrics.py
tests/convergence/test_graph_model_adapters.py
tests/test_cert_expiry_monitor.py
tests/test_cli_daemon_stop.py
tests/test_client_cert_auto_renew.py
tests/test_d2_concurrent_read_during_long_write.py
tests/test_d3_real_process_spawn_guard.py
tests/test_http_compat_read_cutover.py
tests/test_http_index_job_cutover.py
tests/test_mcp_server_full.py
tests/test_remote_snapshot_upload.py
tests/test_shared_task_writer.py
evidence/T-1798224762221-d28a77dc/_register_executor.py
evidence/T-1798224762221-d28a77dc/claim-receipt-executor.json
evidence/T-1798224762221-d28a77dc/step0-fix-agent-protocol.md
evidence/T-1798224762221-d28a77dc/step1-fix-pyproject-and-cleanup.md
evidence/T-1798224762221-d28a77dc/step2-test-regression.md
evidence/T-1798224762221-d28a77dc/step3-verify-ac.md

$ git show 64f89e87 --name-only --format= | grep -c "^db/"
0
```

## 核对

- 代码文件 16 个 = 卡面白名单全 16 项（pyproject.toml + server×4 + tests×11），
  无一越界。
- db/ 路径 0 条（零触碰）。
- 另 6 个文件为本卡证据（evidence/T-1798224762221-d28a77dc/，树内惯例位置，
  daemon 已同步树外归档 evidence-archive/.../v1/，哈希逐字节一致）。
- 工作树中 docs/architecture.md、tests/test_architecture_doc.py 的未提交修改
  经时间戳核验为并行会话 OBS003 WIP（17:18/17:21 实时变化），非本卡修改、
  未纳入本卡提交（executor 与 reviewer 双重确认）。

## 判定：PASS
