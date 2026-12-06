# 20.6-C4 证据：生产侧 DB/忽略规则权威清零（路线 B：db/ 保留为仅测试支持层）

- 任务：T-1796110768178-3a8e23cc（20.6 删除 Python 本地直连模式与重复忽略规则）
- 步骤：S-1796110768207-3c3e57f0（20.6）
- 提交：Commit 4（C4/5）
- 执行者：trae-executor / inst-1793414579172-exec / sess-1793414579172 / DeepSeek-V4.1-Flash
- 日期：2026-12-06

## 口径裁定（用户批准）

任务卡 20.6 字面把 `db/` 包列为删除目标，但仓库已有生效的「路线 B」验收合同
`tests/convergence/test_db_retire_prod_purity.py`（当前全绿）：`db/` 保留为
**仅测试支持层**，生产侧零 db 导入、`import callwarden` 不加载 `callwarden.db.*`。
两者冲突，经用户裁定 **维持路线 B**：本次不物理删除 `db/`（227 个测试文件依赖其
构造夹具），只清除生产侧 DB 与忽略规则权威；tasks.md 的 `db/` 目标按
「`db/` 生产路径」解释。

## 生产改动

### 1. `get_db` 本地 DB 门面链清零（server/）

- `server/_mcp_common.py`：删除 `get_db()`（全仓零调用，仅测试 patch 断言使用）
  与模块级 `_db_instance`；docstring 改为「无本地 CodeGraphDB 门面」。
- 删除 8 处 re-export：`server/mcp_server.py`、`server/tools/tools_collab.py`、
  `tools_dependency_graph.py`、`tools_rules.py`、`tools_security.py`、
  `tools_semantic.py`、`tools_summary.py`、`tools_workspace.py`（保留各自仍在用的
  `_get_daemon_client` / `_get_db_path_for_daemon` / `_call_daemon_rpc` 导出）。
  顺带删除 `tools_dependency_graph.py` 中因 C2 删除 compat 代码而失效的
  `from ...i18n import t`。

### 2. 忽略规则重复副本清除

- `config.py`：删除 `_DEFAULT_IGNORE_PATTERNS`（与 db 层 `default_ignores` 重复的
  40 行清单）。`auto_generate_ignore()` 的去重职责收敛为「已知第三方目录特征
  `_KNOWN_THIRD_PARTY_DIRS`」，其余默认基线由 daemon/Rust 内置忽略层兜底。
- `analyzers/ignore_spec.py` → **`db/ignore_spec.py`**（git mv）：忽略规则实现从
  生产包 analyzers/ 迁入路线 B 的测试支持层；`analyzers/__init__.py` 移除
  IgnoreMatcher/IgnoreRule/parse_ignore_line/load_ignore_file 导出；
  `db/db_gc.py` 导入改为 `from .ignore_spec import IgnoreMatcher`。
- `config.py`：删除生产零调用的 `TASK_WRITE_POLICY` 常量与
  `get_task_write_policy()`（daemon 单轨后任务写入策略已不由 Python 决定）。

## 测试适配

- `tests/test_srv_001.py`：原「不得调用 get_db」的 monkeypatch 用例改为结构断言
  （`not hasattr(_mcp_common, "get_db")` / `_db_instance`）。
- 8 个 `*_rpc_http.py` / `*_cutover.py` 的 `patch("<module>.get_db") as mock_db` +
  `assert_not_called()` 断言改为 `assert not hasattr(module, "get_db")`：
  `test_build_read_rpc_http.py`、`test_coverage_review_rpc_http.py`、
  `test_defect_edit_stats_rpc_http.py`、`test_defect_read_rpc_http.py`、
  `test_diff_branches_rpc_http.py`、`test_http_compat_read_cutover.py`、
  `test_http_index_job_cutover.py`（结构上不存在回退 seam，比"未被调用"更强）。
- `test_a15_audit_fix.py` / `test_gc.py` / `test_ignore_walk_pruning.py`：
  `callwarden.analyzers.ignore_spec` → `callwarden.db.ignore_spec`（23 处），
  pathspec fixture 源码路径同步指向 `db/ignore_spec.py`。

## 验证结果

- py_compile：config.py、db/db_gc.py、db/ignore_spec.py、analyzers/__init__.py、
  server/_mcp_common.py、server/mcp_server.py、server/tools/* 全部 exit 0；
  `import callwarden.analyzers` OK（不再暴露 IgnoreMatcher）、
  `from callwarden.db.ignore_spec import IgnoreMatcher` OK。
- round 1（get_db 链 + purity 守卫 14 文件）：348 passed / 0 failed。
- round 2（ignore_spec / gc / purity 7 文件）：87 passed / 0 failed。
- round 3（auto_ignore / cli_bugfixes / config / agent_rules / i18n 5 文件）：
  245 passed / 0 failed。
- `tests/convergence/test_db_retire_prod_purity.py` 全绿：路线 B 不变量保持
  （生产零 db 导入 + `import callwarden` 不加载 db）。

## 未做（C5）

- `CW_TASK_WRITE_POLICY` 环境变量在 10 个测试文件中的残留设置（符号已删，env 无害，
  仅清理噪音）。
- `release/pyinstaller` 两个 entry 的 `callwarden.db` stub 与 `callwarden.spec`
  hiddenimport：路线 B 下 `db/` 仍存在，保持原样（不改）。
