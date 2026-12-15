# Reviewer 复审记录：T-1796109444933-22f97638（S1 路径规范化与 workspace 登记）

- Reviewer 身份：reviewer-adr-s1 / reviewer-adr-s1-inst1 / reviewer-adr-s1-20261202 / DeepSeek-V4.1-Flash / role=reviewer
- 复审时间：2026-12-02
- 复审对象：run/adr-s1-task1 分支（任务 4 全部 11 个实现提交 + 11 个 ledger 提交）
- Executor：executor-adr-s1（独立性：agent_id/instance/session 均不同 ✓）

## 结论：PASS（附 2 条 🟡 建议、0 条 🔴）

## 覆盖矩阵

| 改动点 | 验证方式 | 覆盖 | 缺口 |
| --- | --- | --- | --- |
| 4.1 path_canon.rs（R1–R6/P1–P3/PathError） | 提交 e36fee6；CP-01/02 覆盖 | ✓ | 无 |
| 4.2 git_probe.rs（repo 身份=common dir） | 提交 e61229a；CP-04 覆盖（真实 git） | ✓ | 无 |
| 4.3 register_decision.rs（资格/嵌套/容器拒绝） | 提交 477cba0；CP-05/06 覆盖 | ✓ | 无 |
| 4.4 workspace.rs 登记入口接线 | 提交 1203613；错误码断言 invalid_params→E_REL_PATH_TRAVERSAL、path_not_found→E_PATH_NOT_FOUND | ✓ | 接线文件 workspace.rs 超出部分 step 白名单，executor 已登记 scope 缺口（用户批准例外） |
| 4.5 daemon_client.py 根参数绝对化 | 提交 a65dbaf | ✓ | pytest 未运行（worktree 环境限制，executor 已登记） |
| 4.6 rel_path_guard.rs 写入校验 | 提交 3264ae1；CP-03 覆盖 | ✓ | 无 |
| 4.7 ignore_rules.rs（.venv*/ 与 venv*/ 基线） | 提交 218e495；9 单测 | ✓ | 无 |
| 4.8–4.11 四个测试文件 | 提交 d0f491f/f3e4269/0e73bd9/d30edd6；reviewer 独立复跑 4+4+5+6=19 全通过 | ✓ | 无 |

## 证据核验

- `evidence/T-1796109444933-22f97638/s1-task2-full-test-run.log` SHA-256 =
  `a9d0098f11f8b65803e9ec0918c7985764d0140a1d3cda99499bfce023362f96`，与 handoff 一致 ✓
  （日志含 lib 2427 passed/0 failed 与四套测试全绿记录）。
- reviewer 独立复跑（本轮）：path_canon_props 4、rel_path_props 4、register_integration 5、
  register_errors 6，全部 0 failed。

## Findings

- 🟡 `server/daemon_client.py` 的 ABSOLUTE_ROOT_PARAMS 绝对化逻辑无 pytest 运行证据（worktree
  ImportError 限制，executor 已如实登记）。建议合并回主仓后补跑并归档日志。
- 🟡 容器/嵌套判定（阶段 1）以既有 `daemon_workspaces.host_real_root` 近似，`view_key()` 留待
  阶段 2 unique index——分期计划内行为，建议 S2 任务卡（治理库 schema）显式承接。

## 未覆盖路径

- Windows `\\?\` 前缀根、符号盘（subst）等极端路径形态未在集成测试覆盖（CP-01 属性测试含
  部分 Windows 变体）。
- pytest（daemon_client.py / conftest）未在 worktree 运行。
