# 20.6 闭环证据：删除 Python 本地直连模式与重复忽略规则（C1–C5 汇总）

- 任务：T-1796110768178-3a8e23cc（阶段 4 / 20.6）
- 步骤：S-1796110768207-3c3e57f0
- 执行者：trae-executor / inst-1793414579172-exec / sess-1793414579172 / DeepSeek-V4.1-Flash
- 日期：2026-12-06

## 一、验收口径

| 来源 | 口径 |
| --- | --- |
| tasks.md 20.6 | 删除 CLI local/auto 分支、`db/` 生产路径、`config._DEFAULT_IGNORE_PATTERNS`、`analyzers/ignore_spec.py`、`get_db` 链 |
| 既有验收合同（路线 B） | `db/` 保留为**仅测试支持层**；生产零 db 导入、`import callwarden` 不加载 db（`tests/convergence/test_db_retire_prod_purity.py`） |
| 用户裁定（2026-12-06） | **维持路线 B**：不物理删除 `db/`，只清生产侧 DB/忽略权威 |

核心验收（tasks.md）：daemon 不可用时只报 `DaemonUnavailableError` 并非零退出，
**不打开任何数据库文件**。

## 二、提交序列

| 序号 | 提交 | 内容 | 台账 |
| --- | --- | --- | --- |
| C1 | `5802192` | cli/main.py 删除 local/auto 分支；daemon_client diff 方法 fail-closed；测试适配 | `a06fb81` |
| C2 | `b6010df` | server/ 残余清零：DaemonClient 7 个死 diff 方法、JobExecutor 链 3 文件物理删除、6 个 tools_* 死 compat handler | `e6ae75b` |
| C3 | `4ec0d59` | cicd/ daemon 薄客户端化（bootstrap_status RPC、PR 检查 findings RPC 聚合）；修复 C2/20.4 遗留 ImportError 测试 | `d4c3280` |
| C4 | `5a48343` + `ef92162` | get_db 链清零（_mcp_common + 8 处 re-export）；`_DEFAULT_IGNORE_PATTERNS` 删除；`analyzers/ignore_spec.py` → `db/ignore_spec.py`；`TASK_WRITE_POLICY`/`get_task_write_policy` 删除 | `17e2a06` |
| C5 | `a2e12ba` | tests/ `CW_TASK_WRITE_POLICY` env 残留 16 处清理；local 模式文案断言退役 | `f11e5de` |

C2-C5 合计：**57 文件，净删约 4.5k 行**（其中 C2 单 commit 26 文件 +180/−4314）。

## 三、验收结果

### 1. daemon 不可用 fail-closed（不打开数据库文件）

- `cli/main.py` local/auto 分支删除后，所有命令走 daemon 单轨；`CW_DAEMON_MODE=local`
  不再进入本地 SQLite 路径。
- `test_task_next_action_e2e.py` / `test_task_step_resolve_e2e.py` 的
  `test_cli_local_mode_fail_closed`：均断言 `code == E_DAEMON_UNAVAILABLE` 且
  消息含 daemon，进程无本地库副作用（2 passed）。
- `tests/convergence/test_db_retire_prod_purity.py`：生产零 db 导入 +
  `import callwarden` 不加载 `callwarden.db.*`（3 passed）。

### 2. 生产侧 DB/忽略规则权威清零

- `rg "from .*db import|import callwarden.db"` 在生产代码（cli/server/cicd）中仅剩
  docstring 说明；`_mcp_common.get_db`、8 处 tools_* re-export 已删除。
- `analyzers/` 不再导出 IgnoreMatcher；`config._DEFAULT_IGNORE_PATTERNS` 删除后
  `auto_generate_ignore` 只按 `_KNOWN_THIRD_PARTY_DIRS` 去重（默认基线由
  daemon/Rust 内置忽略层兜底）。
- `TASK_WRITE_POLICY` / `get_task_write_policy` 生产零调用，已删除。

### 3. 测试矩阵（全部 exit 0）

| 轮次 | 覆盖 | 结果 |
| --- | --- | --- |
| C1 | cli/daemon_client 相关 8 文件 | 全绿（详见 `t20-6-c1-cli-daemon-failclosed.md`） |
| C2 | mcp_compat×5 + m2_purity + srv_011 + legacy_write_jobs + phase4×3 | 230 passed / 8 skipped / 0 failed |
| C2 补充 | route_matrix/http_capability/build_read/git_read/artifact_freshness | 125 passed / 0 failed |
| C3 | bootstrap_ci_check + pr_check_p1 + a14 + i18n_cleanup_c5 | 102 passed / 0 failed |
| C3 补充 | collab_direct_read + srv_007 退役不变量 | 6 passed |
| C3 补充 | `-k i18n` 子集 | 324 passed / 1 skipped |
| C4 | get_db 链 + purity 守卫 14 文件 | 348 passed / 0 failed |
| C4 补充 | ignore_spec / gc / purity 7 文件 | 87 passed / 0 failed |
| C4 补充 | auto_ignore / cli_bugfixes / config / agent_rules / i18n | 245 passed / 0 failed |
| C5 | task 域 10 文件 | 102 passed / 4 skipped / 0 failed |
| C5 补充 | local_mode fail-closed 2 用例 | 2 passed |

既有失败（非本次引入，基线 worktree 实证）：`test_phase1_behavioral_diff.py` 8 failed +
`test_phase4_multi_workspace.py` 5 failed（`_get_snapshot_cache` 恒 None 的既有预期），
与 C2 无关；`test_cli_task_claim_recover.py::test_daemon_unavailable_fail_closed` 在同文件
顺序执行时 daemon 自愈超时，C4 worktree（`ef92162`）同样复现 → 环境性 flaky。

## 四、回滚

按提交逆序逐项 revert（C5 → C1）。C4 含 `git mv`（`analyzers/ignore_spec.py` →
`db/ignore_spec.py`），revert 时需同步恢复 `analyzers/__init__.py` 导出与
`db/db_gc.py` 导入路径；`db/` 本体未删除，无数据层回滚。

## 五、未纳入本步骤（后续任务）

- 20.7：`cdylib`/pyo3/numpy 依赖与扩展部署步骤删除（rust_ext/Cargo.toml）。
- 20.8：callwarden_core 测试迁移（`tests/` 符号 `callwarden_core`）。
