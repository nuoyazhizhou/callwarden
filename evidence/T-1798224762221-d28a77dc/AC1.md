# AC1 验收证据：isolated F401 仅剩已分类探测导入且逐条有归属说明

- task: T-1798224762221-d28a77dc
- 复验版本: 64f89e8721a3a57bb5aa1e6632655c214f069254（基线 a95b9ae2）
- 复验人: wb-test-t1798224-r1（独立 tester，同版复验）
- 复验时间: 2026-12-25

## 命令与输出

```
$ python -m ruff check --isolated --select F401 server/ scripts/
All checks passed!
$ python -m ruff check --isolated --select F401 tests/
All checks passed!
```

## 判定：PASS

- isolated 模式（绕过项目配置）下 server/ scripts/ tests/ F401 为 0 条。
- 原 19 条全部处置完毕，五分类归属：
  - ②真实未用导入×7（server）：agent_protocol.py subprocess、agent_watcher.py
    watchdog 事件×4、daemon_mutex.py wintypes、metrics.py wintypes —— 已删除
  - ③测试未用导入×12（tests/ 11 文件）—— 已删除
  - ①真实探测导入：cli/main.py（release.config_loader try/except 双路径，
    cli/main.py:11075-11097 亲核）、db/db_lsp.py（pylsp 探测）—— 豁免保留，
    pyproject.toml per-file-ignores 注释逐条有归属说明
  - ④db/db_base.py 20 条：未触碰（豁免保留，待其任务收口）
  - ⑤未跟踪备份目录：未动
- 收紧验证：pyproject.toml 已撤销 server/agent_watcher.py、server/daemon_mutex.py、
  server/metrics.py 三个 F401 豁免（注释登记撤销原因），isolated 与项目配置双路径均无残留。
