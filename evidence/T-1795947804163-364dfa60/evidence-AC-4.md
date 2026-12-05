# AC-4 · test_refresh_script_broker_and_logpath_wiring 不回归（test_daemon_autostart_windows.py 内函数）

- 派工：tester-acceptance-f4 / task `T-1795947804163-364dfa60`（contract r1，sha256:88bd231a…）
- AC 来源：合同 `objective.description` 冻结验收语句（该用例为 AC-2 文件内具名函数，验收语句单独点名，故单列）
- run_revision / code_revision：`b6ffad414b3cd0c2d17fdd243df64b7099588ab2` / `b6ffad414b3cd0c2d17fdd243df64b7099588ab2` · branch：master（detached 执行）
- 证据时间：2026-11-30 20:16 +0800

## 2 环境指纹

- OS：Windows 11 x64（MINGW64_NT-10.0-26300，内核 26300）
- Python：CPython 3.14.3（`py -3` → C:\Python314\python.exe）
- pytest：9.0.2（pluggy 1.6.0；插件：pytest-timeout 2.4.0、pytest-xdist 3.8.0、anyio 4.12.1）
- rootdir：pyproject.toml（仓库自带 pytest 配置）
- CW_TEST_MODE=1；PYTHONPATH=宿主注入的 WorkBuddy CLI shim（继承环境，未手工修改）；CARGO_TARGET_DIR 不涉及（纯 Python 批次）
- run_revision = code_revision = `b6ffad414b3cd0c2d17fdd243df64b7099588ab2`（master 快进后 HEAD，detached 执行）
- 改动文件零漂移：`git diff --stat b6ffad4..HEAD -- server/daemon_autostart.py tests/test_daemon_autostart_windows.py scripts/refresh_shared_runtime.ps1` 为空；`9d63fb8` 仅增 tests/test_daemon_autostart_windows.py 100 行，`b6ffad4` 仅登记 cw_task_commit_ledger.json，生产代码零改动
- **执行工作区**：`../cw_accept_f4`（隔离 worktree，自 b6ffad4 新建）
- **工作区 HEAD**：`b6ffad414b3cd0c2d17fdd243df64b7099588ab2`；`git status --porcelain` = 0 条（干净）

## 3 命令原文

- `CW_TEST_MODE=1 py -3 -m pytest tests/test_daemon_autostart_windows.py tests/test_daemon_autostart.py --junitxml=C:/git_work/callwarden/evidence/T-1795947804163-364dfa60/reports/junit-core.xml -v`（cwd=`C:\git_work\cw_accept_f4`）

## 4 统计

**core 批（必判批）**：collected=88 passed=88 failed=0 error=0 skipped=0 xfail=0 deselected=0，rc=0，耗时 5.19s（junit-core.xml）

- 批次③判据：failures=0、errors=0、collection_errors=0（junit suite 属性核验）
- 批次④判据：required 集 skipped=0、xfail=0

## 5 必需 nodeid 完成表（脚本生成）

|---|---|
| `tests.test_daemon_autostart_windows::test_refresh_script_broker_and_logpath_wiring` | passed |

## 6 关键输出

```
tests.test_daemon_autostart_windows::test_refresh_script_broker_and_logpath_wiring	passed   （nodeids-core.txt）
```
该用例断言 `scripts/refresh_shared_runtime.ps1` 的 broker/logpath 包装与 Python 侧 `_build_broker_spec`（含 `schtasks_tr` cmd.exe /c 包装，daemon_autostart.py:421-423）接线一致；本轮生产代码（含该 PS 脚本）零改动，用例绿与「只交测试证据」方案互证。

## 7 判读

**PASS。** ① 同 AC-1 ✓；② required 1/1 passed ✓；③ 0 失败 0 错误 ✓；④ skip/xfail=0 ✓；⑤ 无 deselect ✓；⑥ rc=0、collected=88>0、required ⊆ collected ✓。

### 取证过程偏离声明（如实记录）

1. **AC 来源降级**：contract r1 的 `acceptance_clauses` 为空数组；本组 AC 依据同一合同 `objective.description` 内冻结的验收语句派生（AC-1..AC-4，派生映射见各文件头部），并经主理人派工确认。
2. **检索降级**：仓内无 ac-map.md / test-plan.md / symbol-anchor.md 工件；三源反查降级为「AC 冻结语句 + 符号锚定（grep server/daemon_autostart.py 实证 `_build_broker_spec`/`_quote_win32_arg`/`_ps_single_quoted`/`:419` cmd.exe /c 包装/`schtasks_tr`）+ 测试文件 collect 反查」。
3. **首次执行环境事故**：初次在目录名含连字符的 worktree `../cw-accept-f4` 执行，仓库根 `__init__.py` 包化布局使根包无法作为合法标识符导入，88 条用例在 setup 阶段全部 error（`ImportError: attempted relative import with no known parent package`，自根 `__init__.py:17`）。属环境准备缺陷而非代码缺陷；该 worktree 已废弃删除，在合法标识符目录 `../cw_accept_f4` 重建后重跑。原始错误控制台输出因复用同一路径被覆盖，未能留档（操作失误，如实声明）；失败签名全文引自当次记录，全程未改任何代码或断言。
4. **console-smoke.txt 摘要行缺失**：`-q` 输出重定向后文件仅含 3 行进度点（pytest 摘要行未落盘，原因未查）；统计以 junit-smoke.xml 为权威源（167 passed），junit 由 pytest 同进程生成，可信度不受控制台缺行影响。
5. 冻结冒烟集（references/smoke.txt r2，6 文件 167 例）按 test-cw §2 强制并入，作为批次 3 独立 junit 判读，全绿。

## 8 附件指针

- `reports/junit-core.xml`
- `reports/nodeids-core.txt`
- `reports/required-AC-4.md`
- `reports/console-core.txt`

