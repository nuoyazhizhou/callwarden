# A3 · 文件所有权未变：提交 5e68c11 对 tests/test_host_process_registry.py:710 仅改一行断言 {5,801}->{801}，现由 r2 scope 追认

- 结论：**PASS**（仓库层 AC，git 取证核验）
- Task：T-1795947803585-13de2d74
- run_revision：`7f8138e4f21ee64225b4f2fe91cb1925e549a984` · code_revision：同
- branch：detached（隔离 worktree `../cw_accept_t17959474`）· 证据时间：2026-11-30 19:34 +0800

## 环境指纹

- OS：Windows-11-10.0.26300-SP0（x64）· Python：CPython 3.14.3 · pytest 9.0.2 · git 取证（worktree 内执行）
- 执行工作区：`../cw_accept_t17959474` · 工作区 HEAD：`7f8138e4f21ee64225b4f2fe91cb1925e549a984`（= run_revision，porcelain=0）
- 污染声明：同 evidence-A1.md 第 2 段（主工作区无关在途文件不触本 AC；本轮取证在隔离 worktree 执行）

## 命令原文

```text
cd C:/git_work/cw_accept_t17959474
git show 5e68c1169be07878ea325cceb8665cae666279d1 --stat
git show 5e68c1169be07878ea325cceb8665cae666279d1 -- tests/test_host_process_registry.py
git merge-base --is-ancestor 5e68c1169be07878ea325cceb8665cae666279d1 HEAD
git diff --stat 7f8138e4f21ee64225b4f2fe91cb1925e549a984..HEAD -- tests/test_host_process_registry.py
```

## 统计（记录层材料）

- `git show --stat 5e68c11`：`tests/test_host_process_registry.py | 2 +-`（1 insertion, 1 deletion），单文件单行改动，无其他文件。
- hunk 头：`@@ -707,7 +707,7 @@ def test_spawn_breakaway_job_flags_and_fallback` —— 改动落在第 710 行。
- `git merge-base --is-ancestor 5e68c11 HEAD` → 退出码 0（是 run_revision 祖先）。
- `git diff --stat 7f8138e4..HEAD -- tests/test_host_process_registry.py` → 空（run_revision 之后零漂移）。
- 本 AC 无 pytest 统计；行为层支撑见 evidence-A4.md（test_spawn_breakaway_job_flags_and_fallback passed）。

## 必需 nodeid 完成表

记录层 AC，无新增 required nodeid。被追认改动所在测试 `tests/test_host_process_registry.py::test_spawn_breakaway_job_flags_and_fallback` 在共享批次中 outcome=passed（见 evidence-A4.md 第 5 段，脚本生成表第 45 行）。

## 关键输出

```diff
--- a/tests/test_host_process_registry.py
+++ b/tests/test_host_process_registry.py
@@ -707,7 +707,7 @@ def test_spawn_breakaway_job_flags_and_fallback(monkeypatch, tmp_path):
     flags = calls[0][1]
     assert flags & BREAKAWAY, f"flags 缺 breakaway 位: {hex(flags)}"
     assert flags & _BASE_FLAGS == _BASE_FLAGS
-    assert da._WIN32_BREAKAWAY_FALLBACK_ERRORS == frozenset({5, 801})
+    assert da._WIN32_BREAKAWAY_FALLBACK_ERRORS == frozenset({801})
```

## 判读

- A3 断言三项全部成立：① 5e68c11 仅触 tests/test_host_process_registry.py 一个文件；② diff 恰为一行断言 `{5,801}`→`{801}`（第 710 行，hunk 头证实）；③ 该文件现由 r2 allowed_edit_scope 覆盖（见 evidence-A1.md），所有权追认闭合。
- 5e68c11 是 run_revision（7f8138e4）祖先；其后该文件零漂移。
- 判据落点：记录型 AC；六条件 ①（revision 一致、相关文件零漂移）满足，②③④⑤⑥ 由共享批次统一满足（见 evidence-A4.md）。

## 附件指针

- git 取证：`git show 5e68c1169be07878ea325cceb8665cae666279d1`（可复制复现，rc=0）
- r2 scope 追认记录：`evidence/T-1795947803585-13de2d74/scope-revision-r2.envelope.json`（allowed_edit_scope）
- 共享批次 junit：`evidence/T-1795947803585-13de2d74/reports/junit-batch1.xml`
