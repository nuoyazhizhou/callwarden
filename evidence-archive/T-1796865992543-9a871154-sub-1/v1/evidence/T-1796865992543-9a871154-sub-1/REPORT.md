# LEFTOVER5 只读复核报告

| 字段 | 值 |
|---|---|
| dispatch_id | REQ15-LEFTOVER5-REVIEW-9a871154 |
| task_id | T-1796865992543-9a871154-sub-1 |
| step_id | S-1798205098392-7b02b6a8（step#0；#1-#3 同报告顺延上报） |
| 基线 | master `fc5c542de6a7ac4de0edff89e46ed5b4e96ac0dc`（工作树干净，`git status --short` 无输出） |
| 复核身份 | wb-leftover5-exec-9a871154 / inst-wb-leftover5-exec-9a871154-20261225 / sess-wb-leftover5-exec-9a871154-20261225 / sage-2.1-flash / executor（lease L-f6251db2eb465bb5，fencing=1） |
| 方式 | 全程只读。实测手段：git log/merge-base、manifest JSON 计数、ruff 0.17.1 `--isolated --select F401`、py_compile、全仓 grep。未修改任何被审计文件。 |

## 汇总

| # | 原始问题 | 结论 | 一句话证据 |
|---|---|---|---|
| 1 | gen_test_cases.py --check 工具数不一致（schema 248 vs 257） | **已修复** | schema=257=matrix.total_tools=257，集合零漂移；修复提交 b7ac92a8、a5035d2a |
| 2 | server/query_budget.py 旧 PyO3 docstring | **已修复** | query_budget.py:21-22 明确记载 PyO3 已移除、纯 Python 实现；b7ac92a8 |
| 3 | pyproject.toml 陈旧 F401 豁免 | **已修复（残留收口建议）** | b7ac92a8 删 9 条陈旧豁免；现存 5 条中 4 条仍掩盖 8 处真实 F401（ruff 0.17.1 实测） |
| 4 | snapshot_manager.py 空壳方法 + daemon_client.py 调用 | **已修复** | b3d468b5：5 方法改诚实常量返回；daemon_client 死自动发布分支已删 |
| 5 | scripts/run_t2_t3_evidence.py 硬依赖已删除 callwarden_core | **已修复** | b3d468b5 删 import；现文件仅 :46 注释；py_compile OK |

---

## Item 1：gen_test_cases.py --check 工具数不一致（schema 248 vs 257）

**结论：已修复。**

**证据**（基线 fc5c542d 实测）：

- 原始路径勘误：`scripts/gen_test_cases.py` 在 git 全历史中从未存在（`git log --all -- scripts/gen_test_cases.py` 为空）；权威路径为 **`docs/testing/gen_test_cases.py`**（tracked）。
- 校验点：`docs/testing/gen_test_cases.py:166-167`
  ```python
  if matrix["total_tools"] != len(names) or len(mcp["tools"]) != len(names):
      raise ValueError("tool count fields disagree")
  ```
- 当前三方计数一致：`deliverables/software-company/tool_migration_matrix.json` 的 `total_tools=257`、tools 数组 257 项（去重后 257）；`docs/testing/manifests/mcp/mcp_tools.json` 的 tools 数组 257 项（去重后 257）；`schema−matrix=∅`、`matrix−schema=∅`（零漂移）。
- `docs/testing/STATIC_AUDIT.json`：`mcp_tools=257`、`schema_matrix_set_consistent=true`、`planning_inventory_gate=STATIC_SETS_MATCH`。
- 修复提交（均为 HEAD 祖先，`git merge-base --is-ancestor` 验证）：
  - `b7ac92a8`「fix: 整改 P1 账本工具数漂移 + query_budget 旧 docstring + pyproject 陈旧 F401 豁免」（T-1796869482702-383d8b24）：mcp_tools.json 248→257（补 9 个 graph_model_* wire 重提取），`test_m1_route_matrix.py::_EXPECTED_TOTAL` 245→257；提交信息记载「gen_test_cases.py --check 全绿」。
  - `a5035d2a`「fix(testing): P0 解除账本阻塞 — 重冻结 MCP wire 244→257 并按 HEAD 81a10dbf 重生三账本」。

**环境注记**：本机未安装 ripgrep，完整 `--check` 在 `files()` 枚举阶段即抛 `RuntimeError: rg is required for static inventory enumeration`（环境前置缺失，独立于本缺陷；CI 环境有 rg）。工具数缺陷本身已由上述直接计数证伪。

**修复建议**：无需。如需本地复跑 `--check`，先安装 ripgrep。

---

## Item 2：server/query_budget.py 旧 PyO3 docstring

**结论：已修复。**

**证据**：

- `server/query_budget.py:21-22`（模块 docstring）：
  > 阶段 4（任务 21.1）：PyO3 扩展已移除，预算评估统一走纯 Python 实现（原 Phase 4-2 的 Rust PyO3 短路与 rollback_config 特性开关一并下线）。
- `server/query_budget.py:30-32` 注释同向：「预算评估为纯 Python 实现……原 Phase 4-2 Rust 短路、callwarden_core.budget_* API 及其 feature 开关已下线」。
- 全文件无把 PyO3 当作现役实现的表述；`grep callwarden_core server/query_budget.py` 零命中。
- 修复提交：`b7ac92a8`（「server/query_budget.py: docstring 修正为纯 Python 当前态，清理未用 Dict 导入」，HEAD 祖先）。

**修复建议**：无需。

---

## Item 3：pyproject.toml 陈旧 F401 豁免

**结论：主缺陷已修复（b7ac92a8 删除 9 条陈旧豁免）；现存豁免仍有残留掩盖，建议跟进收口。**

**证据**：

- `b7ac92a8` 已删除 9 条指向已删文件的陈旧豁免：`server/watcher.py`（并入 agent_watcher）+ 8 条 `tests/*` 的 callwarden_core 探测文件豁免（`_bench_10m_progressive.py`、`_bench_graph_store_large.py`、`test_migration_manifest.py`、`test_phase4_daemon_client.py`、`test_phase5_delta.py`、`test_phase5_frontier.py`、`test_phase6_3_wire_production_e2e.py`、`test_schema_checksum_regression.py`）。见 `git show b7ac92a8 -- pyproject.toml`。
- 现存豁免：`pyproject.toml:230-239`（per-file-ignores，5 条）。用 `ruff 0.17.1 --isolated --select F401`（绕开 per-file-ignores，与 CI 同版本）实测，**8 处真实 F401 被文件级豁免掩盖**：

| 文件:行 | 处数 | 性质判定 |
|---|---|---|
| `server/agent_watcher.py:37-40` | 4 | **豁免成立**：watchdog.events 探测导入（try/except ImportError + HAS_WATCHDOG 标志，L36-46），导入成败即语义 |
| `cli/main.py:11089` | 1 | 部分成立：位于 release.config_loader 的 try/except ImportError 探测块内，但 `fail_closed_unsupported` 名字本身真未用（同块其余 3 个名字均使用） |
| `server/daemon_mutex.py:162` | 1 | **豁免理由失真**：`from ctypes import wintypes` 在 `_try_acquire_windows` 内未使用；Windows/Unix 分支由 `sys.platform` 选择、try 包 `except Exception`，并非「探测后走 Unix 分支」 |
| `server/metrics.py:94` | 1 | **豁免理由失真**：`wintypes` 在 `get_memory_info` Windows 分支（`sys.platform=="win32"` + `except Exception`）未使用，非可用性探测 |
| `db/db_lsp.py:725` | 1 | **掩盖真未用导入**：`import sys` 在诊断读取块内未使用（非探测导入） |

**修复建议**（按风险从低到高）：
1. 删除三处真未用导入：`server/daemon_mutex.py:162`、`server/metrics.py:94` 的 `wintypes`，`db/db_lsp.py:725` 的 `sys`；
2. `cli/main.py:11089` 探测块去掉 `fail_closed_unsupported` 名字；
3. 上述完成后把 `daemon_mutex.py`/`metrics.py`/`db_lsp.py` 三条文件级豁免收窄为行级 `# noqa: F401` 或整条删除；`server/agent_watcher.py` 的文件级豁免保留（探测导入成立）。

---

## Item 4：snapshot_manager.py 空壳方法 + daemon_client.py 调用

**结论：已修复（以「诚实常量返回 + 文档化守门」收口，非删除签名）。**

**证据**：

- `server/snapshot_manager.py:93-132`：原 5 个空壳方法已改为**诚实常量返回**并在 docstring 明示：`publish_snapshot`→恒 None（L93-112，含 debug 日志）、`get_snapshot_stats`→恒 None（L118-120）、`get_current_generation`→恒 0（L122-124）、`list_workspaces`→恒 []（L126-128）、`evict_workspace`→恒 False（L130-132）。模块头 L1-18、L29-35 记录 callwarden_core 移除与 RPC 收敛。`gc_snapshots`/`query_*` 保留（测试经 `_cache`/`_rust_stores` 注入钉死）。
- `server/daemon_client.py:808-827`：`_ensure_snapshot` 的「rust_available 恒 False 的自动发布死分支」已删除（b3d468b5），方法退化为文档化恒 False 守门（L811-13 docstring：「自动发布分支已删除……查询统一走 SQL fallback」）；L824 调 `ensure_workspace`（生产恒 False）→ 落 SQL fallback，无静默错误结果。
- `server/daemon_client.py:757` 的 `publish_snapshot` 调用对象是 `self._rpc`（HttpDaemonRpcClient，权威 RPC 路径），**不是**空壳方法。
- 全仓 grep（排除 docs/evidence/deliverables/archive/.design）：`publish_workspace_snapshot`/`get_workspace_snapshot_stats`/`evict_workspace`/`get_current_generation`/`get_snapshot_stats` 无其它生产调用方。
- 修复提交：`b3d468b5`「fix: #4 snapshot 死代码清理 + #5 证据脚本移除 callwarden_core 硬依赖 (T-1796875883928-9f075060)」（HEAD 祖先）。

**修复建议**（低优先级）：随调用方退役最终删除五个常量方法与两个便捷函数，进一步缩表；当前文档化状态不构成行为风险。

---

## Item 5：scripts/run_t2_t3_evidence.py 对已删除 callwarden_core 的硬依赖

**结论：已修复（原 scripts/ 路径表述已过时）。**

**证据**：

- 路径勘误：`scripts/run_t2_t3_evidence.py` 在 git 全历史中从未存在；权威路径为 **`deliverables/software-company/doc-audit/run_t2_t3_evidence.py`**。
- 现文件对 `callwarden_core` 仅一处引用且为注释：L46「# 注：callwarden_core PyO3 扩展已随源码构建移除（d376a02d），不再作为依赖。」；解释器自检块（L47-53）只探测 `pytest`；**无 `import callwarden_core`**。`ast.parse`（py_compile 等价）通过。
- 修复提交：`b3d468b5`（「run_t2_t3_evidence.py: 自检块删除 import callwarden_core（源码构建已于 d376a02d 移除）」，HEAD 祖先）。

**修复建议**：无需。

---

## 复核限制声明

1. 本机无 ripgrep，`gen_test_cases.py --check` 全量字节比对未跑完（环境前置缺失）；Item 1 结论基于 manifest 直接计数与 STATIC_AUDIT 交叉验证。
2. pyproject 豁免的「掩盖」判定以 ruff 0.17.1（与 CI 同版）`--isolated --select F401` 实测为准；未逐条追溯 8 处 F401 的引入提交。
3. 全程未修改任何被审计文件；本报告与治理回执落树外 `C:\Users\wanpi\cw-review\evidence\T-1796865992543-9a871154-sub-1\`，库内 `evidence/T-1796865992543-9a871154-sub-1/REPORT.md` 为 daemon R2 钉扎所需的字节一致副本。
