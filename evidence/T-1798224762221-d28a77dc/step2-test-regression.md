# Step #2 证据：test（涉事测试文件回归）

- task: T-1798224762221-d28a77dc（LEFTOVER5-R1 pyproject F401 豁免收口）
- step: #2 test tests/test_cert_expiry_monitor.py
- 基线 HEAD: a95b9ae212fb92055eb9dea1bda2c0361c97976c
- snapshot: e1edc9a198a73205

## 执行记录

1. 目标文件单跑：
   `pytest tests/test_cert_expiry_monitor.py -q` → 5 passed（[100%]，0 failed）

2. 涉事文件扩面（除 http_compat 外 10 文件）：
   `pytest tests/test_cert_expiry_monitor.py tests/test_cli_daemon_stop.py
   tests/test_client_cert_auto_renew.py tests/test_d3_real_process_spawn_guard.py
   tests/test_http_index_job_cutover.py tests/test_mcp_server_full.py
   tests/test_remote_snapshot_upload.py tests/test_shared_task_writer.py
   tests/convergence/test_graph_model_adapters.py -q`
   → 97 passed / 0 failed / 0 error

3. 全量 11 文件合跑（含 test_http_compat_read_cutover.py）：
   → 69+97 = 101 passed / 4 failed / 0 error
   4 failed 全部为 test_http_compat_read_cutover.py 的
   `@mcp.tool(meta={"anthropic/alwaysLoad": True})` TypeError（tools_summary 注册），
   经 git show HEAD 基线版本合跑复现完全相同 4 failed —— **既有失败**
   （FastMCP 兼容问题，与本卡删除未用 `patch` 导入无关）。
   首轮合跑的 1 个 teardown ERROR（Production_Data_Root 守卫捕获并行会话
   wb-exec-docalign credentials.bin）为并行会话写文件时间窗口重叠的偶发环境
   错误，基线合跑与本版复跑均无。

## 结论

- 本卡删除的 12 条测试未用导入零回归（97/97 相关测试通过）。
- 4 failed 为基线既有，归属 FastMCP/tools_summary 兼容账目，非本卡引入。
- 环境：PYTHONPATH=C:/git_work，CW_TEST_MODE=1，Python 3.14（C:/Python314/python.exe）。
