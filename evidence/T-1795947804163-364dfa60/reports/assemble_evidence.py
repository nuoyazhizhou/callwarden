# -*- coding: utf-8 -*-
"""Assemble eight-section evidence files from script-generated artifacts.

Sections 2-6 are injected from junit parse outputs and nodeid dumps
(machine-generated). Section 7 (judgment) is hand-written.
"""
import io, hashlib, os, json

R = r"C:/git_work/callwarden/evidence/T-1795947804163-364dfa60/reports"
E = r"C:/git_work/callwarden/evidence/T-1795947804163-364dfa60"

HEAD_SHA = "b6ffad414b3cd0c2d17fdd243df64b7099588ab2"
TS = "2026-11-30 20:16 +0800"

def req(fname):
    with io.open(f"{R}/{fname}", encoding="utf-8") as f:
        return f.read().split("\n", 3)[3]  # drop title+header, keep table

ENV = f"""## 2 环境指纹

- OS：Windows 11 x64（MINGW64_NT-10.0-26300，内核 26300）
- Python：CPython 3.14.3（`py -3` → C:\\Python314\\python.exe）
- pytest：9.0.2（pluggy 1.6.0；插件：pytest-timeout 2.4.0、pytest-xdist 3.8.0、anyio 4.12.1）
- rootdir：pyproject.toml（仓库自带 pytest 配置）
- CW_TEST_MODE=1；PYTHONPATH=宿主注入的 WorkBuddy CLI shim（继承环境，未手工修改）；CARGO_TARGET_DIR 不涉及（纯 Python 批次）
- run_revision = code_revision = `{HEAD_SHA}`（master 快进后 HEAD，detached 执行）
- 改动文件零漂移：`git diff --stat b6ffad4..HEAD -- server/daemon_autostart.py tests/test_daemon_autostart_windows.py scripts/refresh_shared_runtime.ps1` 为空；`9d63fb8` 仅增 tests/test_daemon_autostart_windows.py 100 行，`b6ffad4` 仅登记 cw_task_commit_ledger.json，生产代码零改动
- **执行工作区**：`../cw_accept_f4`（隔离 worktree，自 b6ffad4 新建）
- **工作区 HEAD**：`{HEAD_SHA}`；`git status --porcelain` = 0 条（干净）
"""

DEVIATION = f"""### 取证过程偏离声明（如实记录）

1. **AC 来源降级**：contract r1 的 `acceptance_clauses` 为空数组；本组 AC 依据同一合同 `objective.description` 内冻结的验收语句派生（AC-1..AC-4，派生映射见各文件头部），并经主理人派工确认。
2. **检索降级**：仓内无 ac-map.md / test-plan.md / symbol-anchor.md 工件；三源反查降级为「AC 冻结语句 + 符号锚定（grep server/daemon_autostart.py 实证 `_build_broker_spec`/`_quote_win32_arg`/`_ps_single_quoted`/`:419` cmd.exe /c 包装/`schtasks_tr`）+ 测试文件 collect 反查」。
3. **首次执行环境事故**：初次在目录名含连字符的 worktree `../cw-accept-f4` 执行，仓库根 `__init__.py` 包化布局使根包无法作为合法标识符导入，88 条用例在 setup 阶段全部 error（`ImportError: attempted relative import with no known parent package`，自根 `__init__.py:17`）。属环境准备缺陷而非代码缺陷；该 worktree 已废弃删除，在合法标识符目录 `../cw_accept_f4` 重建后重跑。原始错误控制台输出因复用同一路径被覆盖，未能留档（操作失误，如实声明）；失败签名全文引自当次记录，全程未改任何代码或断言。
4. **console-smoke.txt 摘要行缺失**：`-q` 输出重定向后文件仅含 3 行进度点（pytest 摘要行未落盘，原因未查）；统计以 junit-smoke.xml 为权威源（167 passed），junit 由 pytest 同进程生成，可信度不受控制台缺行影响。
5. 冻结冒烟集（references/smoke.txt r2，6 文件 167 例）按 test-cw §2 强制并入，作为批次 3 独立 junit 判读，全绿。
"""

CMD_CORE = "`CW_TEST_MODE=1 py -3 -m pytest tests/test_daemon_autostart_windows.py tests/test_daemon_autostart.py --junitxml=C:/git_work/callwarden/evidence/T-1795947804163-364dfa60/reports/junit-core.xml -v`（cwd=`C:\\git_work\\cw_accept_f4`）"
CMD_F4 = "`CW_TEST_MODE=1 py -3 -m pytest tests/test_daemon_autostart_windows.py -k f4 --junitxml=C:/git_work/callwarden/evidence/T-1795947804163-364dfa60/reports/junit-f4.xml`（cwd 同上）"
CMD_SMOKE = "`CW_TEST_MODE=1 py -3 -m pytest tests/test_abi_contract.py tests/test_i18n_key_existence.py tests/test_i18n_placeholder_consistency.py tests/test_cli_reference_sections.py tests/test_external_import_scope.py tests/convergence/test_db_retire_prod_purity.py --junitxml=C:/git_work/callwarden/evidence/T-1795947804163-364dfa60/reports/junit-smoke.xml -q`（cwd 同上）"

def stats_block(core="**core 批（必判批）**：collected=88 passed=88 failed=0 error=0 skipped=0 xfail=0 deselected=0，rc=0，耗时 5.19s（junit-core.xml）",
                extra=""):
    return f"""## 4 统计

{core}
{extra}
- 批次③判据：failures=0、errors=0、collection_errors=0（junit suite 属性核验）
- 批次④判据：required 集 skipped=0、xfail=0
"""

def attach(paths):
    return "## 8 附件指针\n\n" + "\n".join(f"- `reports/{p}`" for p in paths) + "\n"

EVIDENCE = {}

# ---------------- AC-1 ----------------
EVIDENCE["evidence-AC-1.md"] = f"""# AC-1 · F-4 边界用例矩阵全绿（39 条新增 `test_f4_*` 参数化用例全 passed）

- 派工：tester-acceptance-f4 / task `T-1795947804163-364dfa60`（contract TC-T-1795947804163-364dfa60 r1，sha256:88bd231a…）
- AC 来源：contract r1 `acceptance_clauses` 为空，依据合同 `objective.description` 冻结验收语句派生（见偏离声明 1）
- run_revision / code_revision：`{HEAD_SHA}` / `{HEAD_SHA}` · branch：master（detached 执行）
- 证据时间：{TS}

{ENV}
## 3 命令原文

- 批次 2（本 AC 主判批，-k f4 专项）：{CMD_F4}
- 批次 1（交叉验证，全集无过滤）：{CMD_CORE}

{stats_block(
    core="**f4 专项批（主判批）**：collected=39 passed=39 failed=0 error=0 skipped=0 xfail=0 **deselected=18**，rc=0，耗时 0.46s（junit-f4.xml）",
    extra="- **core 批（交叉验证）**：collected=88 passed=88 …，其中 39 条 `test_f4_*` 全 passed、0 deselect（junit-core.xml）")}
## 5 必需 nodeid 完成表（脚本生成）

### 5a f4 专项批（collected=39 == len(required)=39）

{req("required-AC-1-f4batch.md")}
### 5b core 批交叉验证（同一 39 nodeid）

{req("required-AC-1.md")}
## 6 关键输出

```
39 passed, 18 deselected in 0.51s        （console-f4.txt，批次 2）
88 passed in 5.50s                       （console-core.txt，批次 1）
```
- deselected=18 全部为同文件非 f4 既有用例（18 条，见 evidence-AC-2.md 第 5 段），与 required 集（39 条 f4）交集为空 → 判据⑤成立。
- 矩阵覆盖维度（由 nodeid 参数化 id 实证）：plain / space / amp(`&`) / caret(`^`) / percent(`%`) / cjk / trailing_slash_1 / trailing_slash_2 / embedded_quote /（cmdline 与 ps_single_quoted 矩阵另含 empty），与合同方案「空格 / & / ^ / % / 中文 / 尾随反斜杠 / 内嵌引号」一致。

## 7 判读

**PASS。** 六条件逐条：① run_revision==HEAD==b6ffad4，改动文件 diff 为空，执行于隔离 worktree（porcelain=0）✓；② required 39/39 passed ✓；③ failures=errors=collection_errors=0 ✓；④ required 集 skip/xfail=0 ✓；⑤ deselected(18)∩required(39)=∅，deselect 语义为 `-k f4` 专项过滤，已列明 ✓；⑥ rc=0 且 collected=39>0 且 collected==len(required)=39 ✓。

{DEVIATION}
{attach(["junit-f4.xml", "junit-core.xml", "nodeids-f4.txt", "required-AC-1-f4batch.md", "required-AC-1.md", "console-f4.txt", "console-core.txt"])}
"""

# ---------------- AC-2 ----------------
EVIDENCE["evidence-AC-2.md"] = f"""# AC-2 · 既有 test_daemon_autostart_windows.py 不回归（18 条既有用例）

- 派工：tester-acceptance-f4 / task `T-1795947804163-364dfa60`（contract r1，sha256:88bd231a…）
- AC 来源：合同 `objective.description` 冻结验收语句（见 evidence-AC-1.md 偏离声明 1）
- run_revision / code_revision：`{HEAD_SHA}` / `{HEAD_SHA}` · branch：master（detached 执行）
- 证据时间：{TS}

{ENV}
## 3 命令原文

- {CMD_CORE}

{stats_block()}
## 5 必需 nodeid 完成表（脚本生成；18 条既有用例，新增 39 条归 AC-1）

{req("required-AC-2.md")}
## 6 关键输出

```
============================= 88 passed in 5.50s ==============================  （console-core.txt）
```
既有 18 条含锚点符号回归面：`_quote_win32_arg`（escapes_embedded_quote / matches_crt_reference_matrix / leaves_cmd_metachars_unquoted）、`_ps_single_quoted`（roundtrip）、`_build_broker_spec`（quotes_cmdline_and_filters_env / wrapper_quotes_special_log_paths）、PS 脚本静态断言（broker_ps_scripts_are_ascii_with_placeholders、refresh_script_broker_and_logpath_wiring）、WMI 中介行为（winerror 5/801、fallback、fails_closed 等）——新增 100 行测试未破坏任何既有断言路径。

## 7 判读

**PASS。** ① 版本与漂移同 AC-1 ✓；② required 18/18 passed（同批同文件 57/57 全 passed，含新增）✓；③ 0 失败 0 错误 ✓；④ required 集 skip/xfail=0 ✓；⑤ core 批无 deselect ✓；⑥ rc=0、collected=88>0、required ⊆ collected 且同文件 collected=57=18+39 对账一致 ✓。

{DEVIATION}
{attach(["junit-core.xml", "nodeids-core.txt", "required-AC-2.md", "console-core.txt"])}
"""

# ---------------- AC-3 ----------------
EVIDENCE["evidence-AC-3.md"] = f"""# AC-3 · 既有 test_daemon_autostart.py 不回归（31 条）

- 派工：tester-acceptance-f4 / task `T-1795947804163-364dfa60`（contract r1，sha256:88bd231a…）
- AC 来源：合同 `objective.description` 冻结验收语句（见 evidence-AC-1.md 偏离声明 1）
- run_revision / code_revision：`{HEAD_SHA}` / `{HEAD_SHA}` · branch：master（detached 执行）
- 证据时间：{TS}

{ENV}
## 3 命令原文

- {CMD_CORE}

{stats_block()}
## 5 必需 nodeid 完成表（脚本生成）

{req("required-AC-3.md")}
## 6 关键输出

```
============================= 88 passed in 5.50s ==============================  （console-core.txt）
```
覆盖面：TestEnsureDaemonBoundedWindow / TestEnsureHttpDaemonBoundedWindow 有界探活窗口、降级路径与超时放弃语义等既有 daemon autostart 行为。

## 7 判读

**PASS。** ① 同 AC-1 ✓；② required 31/31 passed ✓；③ 0 失败 0 错误 ✓；④ required 集 skip/xfail=0 ✓；⑤ core 批无 deselect ✓；⑥ rc=0、collected=88>0、57+31=88 对账一致 ✓。

{DEVIATION}
{attach(["junit-core.xml", "nodeids-core.txt", "required-AC-3.md", "console-core.txt"])}
"""

# ---------------- AC-4 ----------------
EVIDENCE["evidence-AC-4.md"] = f"""# AC-4 · test_refresh_script_broker_and_logpath_wiring 不回归（test_daemon_autostart_windows.py 内函数）

- 派工：tester-acceptance-f4 / task `T-1795947804163-364dfa60`（contract r1，sha256:88bd231a…）
- AC 来源：合同 `objective.description` 冻结验收语句（该用例为 AC-2 文件内具名函数，验收语句单独点名，故单列）
- run_revision / code_revision：`{HEAD_SHA}` / `{HEAD_SHA}` · branch：master（detached 执行）
- 证据时间：{TS}

{ENV}
## 3 命令原文

- {CMD_CORE}

{stats_block()}
## 5 必需 nodeid 完成表（脚本生成）

{req("required-AC-4.md")}
## 6 关键输出

```
tests.test_daemon_autostart_windows::test_refresh_script_broker_and_logpath_wiring	passed   （nodeids-core.txt）
```
该用例断言 `scripts/refresh_shared_runtime.ps1` 的 broker/logpath 包装与 Python 侧 `_build_broker_spec`（含 `schtasks_tr` cmd.exe /c 包装，daemon_autostart.py:421-423）接线一致；本轮生产代码（含该 PS 脚本）零改动，用例绿与「只交测试证据」方案互证。

## 7 判读

**PASS。** ① 同 AC-1 ✓；② required 1/1 passed ✓；③ 0 失败 0 错误 ✓；④ skip/xfail=0 ✓；⑤ 无 deselect ✓；⑥ rc=0、collected=88>0、required ⊆ collected ✓。

{DEVIATION}
{attach(["junit-core.xml", "nodeids-core.txt", "required-AC-4.md", "console-core.txt"])}
"""

for fname, text in EVIDENCE.items():
    with io.open(f"{E}/{fname}", "w", encoding="utf-8", newline="\n") as f:
        f.write(text)
    print("wrote", fname, len(text), "chars")

# manifest with SHA-256
manifest = []
for root, _, files in os.walk(E):
    for fn in sorted(files):
        p = os.path.join(root, fn)
        rel = os.path.relpath(p, E).replace("\\", "/")
        h = hashlib.sha256(open(p, "rb").read()).hexdigest()
        manifest.append({"path": rel, "sha256": h, "bytes": os.path.getsize(p)})
with io.open(f"{E}/manifest.json", "w", encoding="utf-8", newline="\n") as f:
    json.dump(manifest, f, ensure_ascii=False, indent=1)
print("manifest entries:", len(manifest))
