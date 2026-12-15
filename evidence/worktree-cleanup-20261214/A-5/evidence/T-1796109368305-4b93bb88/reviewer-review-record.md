# Reviewer 复审记录：T-1796109368305-4b93bb88（S1 数据根、测试隔离与前置检查）

- Reviewer 身份：reviewer-adr-s1 / reviewer-adr-s1-inst1 / reviewer-adr-s1-20261202 / DeepSeek-V4.1-Flash / role=reviewer
- 复审时间：2026-12-02
- 复审对象：run/adr-s1-task1 分支 HEAD（含任务 3 全部 8 个实现提交 + 8 个 ledger 提交）
- Executor：executor-adr-s1 / executor-adr-s1-inst1 / executor-adr-s1-20261202（独立性：instance 与 session 均不同 ✓）

## 结论：PASS（附 2 条 🟡 建议、0 条 🔴）

## 覆盖矩阵

| 改动点 | 验证方式 | 覆盖 | 缺口 |
| --- | --- | --- | --- |
| 3.1 stage_prereq.rs（E_STAGE1_PREREQ_MISSING） | 提交 9a5fd3a 存在；251 行；白名单内 | lib 全量含其单测（证据日志 2384 passed） | 无 |
| 3.2 data_root.rs + config.rs | 提交 6fd9a13；CP-19 data_root_marker_roundtrip 通过 | ✓ | 无 |
| 3.3 legacy_root_inventory.rs | 提交 9e2ca93；lib 全量 | ✓ | 无 |
| 3.4 test_client_guard.rs + 接线 | 提交 4e6b85b；实现抽查 fail-closed（未知 method 按写、任一 test 信号即 test、拒绝点在 dispatch_inner 入口） | ✓ | 接线文件（dispatch.rs/mod.rs×3）超出 step 白名单，executor 已在 handoff 登记 scope 缺口（用户已批准例外） |
| 3.5 daemon_client.py client_class | 提交 6f87afe | lib 全量（Python 侧无法在 worktree 跑 pytest，executor 已登记） | pytest 未运行（环境限制，已登记） |
| 3.6 tests/convergence/conftest.py | 提交 3a4b97c | pytest 未运行（同上） | 同上 |
| 3.7 data_root_guard.rs（CP-19） | 提交 1b33ed2；reviewer 独立复跑 4/4 passed | ✓ | 无 |
| 3.8 stage1_switches.rs | 提交 9d6977c；reviewer 独立复跑 lib 过滤 4/4 passed | ✓ | 无 |

## 证据核验

- executor 证据日志 `evidence/T-1796109368305-4b93bb88/s1-full-test-run.log`
  SHA-256 = `351a38ce702dc267ab130af5bbd856ac986a08d3528e1bf788048d9a2a630d4d`
  与 handoff 声明一致 ✓；日志内 lib `2384 passed; 0 failed; 1 ignored`、data_root_guard `4 passed` ✓。
- reviewer 独立复跑（本轮）：`--test data_root_guard` → 4 passed / 0 failed；
  `--lib stage1_switches` → 4 passed / 0 failed。

## Findings

- 🟡 `server/daemon_client.py`（client_class 声明）与 `tests/convergence/conftest.py` 的 Python 侧行为
  未有 pytest 运行证据（worktree 环境 ImportError，executor 已如实登记）。建议：分支合并回主仓后
  补跑 `pytest tests/convergence` 一次并归档日志；不阻塞本任务（Rust 侧 CP-19 已覆盖核心判定）。
- 🟡 任务 3 与任务 4/5 共享 worktree 分支 `run/adr-s1-task1`，任务 3 的 PASS 不隐含对任务 4/5 提交的
  审查；Adjudicator 收尾时按各自 verdict 处理。

## 未覆盖路径

- `data_root.json` 在真实 Windows 默认根 `C:\var\lib\callwarden` 解析路径上的端到端行为（单测用临时根覆盖）。
- pytest 全量（Python 侧）未在本分支运行。
