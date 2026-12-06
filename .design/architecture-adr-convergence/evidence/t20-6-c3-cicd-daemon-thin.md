# 20.6-C3 证据：cicd/ daemon 薄客户端化（bootstrap 门禁与 PR 检查）

- 任务：T-1796110768178-3a8e23cc（20.6 删除 Python 本地直连模式与 db/ 生产路径）
- 步骤：S-1796110768207-3c3e57f0（20.6）
- 提交：Commit 3（C3/5）
- 执行者：trae-executor / inst-1793414579172-exec / sess-1793414579172 / DeepSeek-V4.1-Flash
- 日期：2026-12-06

## 范围

cicd/ 生产代码 4 文件 + i18n 2 文件 + 测试 3 文件。release/pyinstaller 的
db stub 与 spec 排除项与 `db/` 物理删除强耦合，随 C4 同批处理。

## 生产改动

### cicd/bootstrap_check.py

- 从 `run_bootstrap_gate(db)` 抽出纯函数 `evaluate_status(status)`（三项检查
  db_stale / blocking_findings / audit_broken 与失败原因构造），`run_bootstrap_gate`
  保留为兼容入口（接收提供 `bootstrap_status()` 的对象），行为不变。
- `main()` 改为 daemon 只读 RPC：`route_rpc("bootstrap_status", {}, "READ_ONLY")`，
  异常（含 daemon 不可用）fail-closed 返回 1；**不再构造 CodeGraphDB、不打开
  任何本地数据库文件**。模块 docstring 同步。

### cicd/github_action.py

- 删除 `from ..db import CodeGraphDB` 本地实例化，改为 daemon 薄客户端：
  - `_DaemonPrCheckDb`：`check_before_edit` → `guardrail_check_edit` 只读 RPC
    （findings 缓存供聚合）；`scan_semgrep_incremental` →
    `scan_semgrep_incremental` RPC（PROTECTED_MUTATION，daemon 侧串行化并清理
    stale）；`conn` 恒 None（本地 SQLite 权威已退役）。
  - `_DaemonPRChecker(PRChecker)`：覆写 `_query_open_findings`，findings 来源改为
    (1) `check_before_edit` 阶段缓存的 guardrail 检测结果（同引擎 detect-only）；
    (2) `query.semgrep_findings` RPC 的持久化记录（客户端按 PR 变更文件过滤）。
    RPC 异常写入 `_findings_query_errors` → `run_errors` → `scan_complete=False`，
    `passed` 必为 False（fail-closed，绝不静默放行）。
- `github_action_init_db_failed` i18n key 随本地实例化一并移除（zh_CN/en_US 同步）。

### cicd/pr_check.py / cicd/incremental.py

仅参数文档同步（`db: CodeGraphDB 实例` → 提供对应能力的对象 / daemon 薄客户端），
无代码语义改动；二者本身是 duck-typed，不 import db。

## 测试改动

- `tests/test_bootstrap_ci_check.py`：`main()` 两个用例从 patch
  `callwarden.db.CodeGraphDB` 改为 patch `callwarden.server.daemon_client.route_rpc`
  （C3 后 main 走 RPC，不再构造 db）。
- `tests/test_collab_direct_read.py`：C2 已删除 `_collab_direct_read`，原 5 个直读
  用例失去被测主体，改写为退役不变量（符号已删、无 sqlite3 权威、4 个只读工具
  全部经 `_route` 转发）。
- `tests/test_srv_007.py`：20.4（提交 25f2575）已拆除
  `daemon_protocol._is_rust_protocol_rolled_back` 与 `_call_daemon_rpc` 短路层，
  原内存态负矩阵失去被测主体，改写为退役不变量（Python 侧无 rollback 探测 /
  无 sqlite3 / 无 DB_PATH；Rust `daemon_protocol_handlers.rs` 持有
  `mcp.daemon_protocol.is_rust_protocol_rolled_back`；帧传输原语保留）。

> 上述两个测试文件的 ImportError 是 C2 提交后全量收集才暴露的残留（C2 验证集未
> 覆盖），本次随 C3 一并修复。

## 验证结果

- py_compile：cicd/bootstrap_check.py、cicd/github_action.py exit 0；i18n JSON 解析 OK。
- ruff check：cicd/bootstrap_check.py、cicd/github_action.py、
  tests/test_bootstrap_ci_check.py 全部通过。
- 单测 round 1（bootstrap_ci_check + pr_check_p1 + a14_audit_fix + i18n_cleanup_c5）：
  102 passed / 0 failed。
- 单测 round 2（test_collab_direct_read + test_srv_007）：6 passed / 0 failed。
- 单测 round 3（`-k i18n` 子集）：324 passed / 1 skipped / 0 failed。
- 全量收集：`pytest tests/ --collect-only` exit 0（无收集错误）。
- 冒烟：`python -m callwarden.cicd.bootstrap_check` 经真实 daemon RPC 返回
  `db_stale=True` 门禁结论并 exit 1（RPC 通路已验证，非导入错误）。
- `_DaemonPrCheckDb().conn is None`、`_DaemonPRChecker(db)` 构造正常。

## 未做（随 C4/C5）

- release/pyinstaller 两个 entry 的 `callwarden.db` stub 与 `callwarden.spec` 的
  `callwarden.db.*` hiddenimports/excludes：与 `db/` 物理删除同批（C4），避免
  中间态 frozen bundle 指向不存在的包。
- `db/` 包、`analyzers/ignore_spec.py`、`config.py::_DEFAULT_IGNORE_PATTERNS`
  与 `get_db` 链（C4）；tests/ 存量 db import（C5）。
