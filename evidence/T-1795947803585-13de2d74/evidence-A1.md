# A1 · scope 记录闭合：r2 allowed_edit_scope 含 tests/test_host_process_registry.py，且 revision=2 / supersedes_revision=1 / supersedes_contract_hash 锚定 r1 hash

- 结论：**PASS**（记录层 AC，daemon 投影 + 冻结 envelope 双源核验）
- Task：T-1795947803585-13de2d74 · contract TC-T-1795947803585-13de2d74 r2
- run_revision：`7f8138e4f21ee64225b4f2fe91cb1925e549a984` · code_revision：同（本轮冻结评审版本，PASS verdict V-7dbee7e50aa17eb27e1b1ad5 所评版本）
- branch：detached（worktree，见第 2 段）· 证据时间：2026-11-30 19:34 +0800

## 环境指纹

- OS：Windows-11-10.0.26300-SP0（x64）
- Python：CPython 3.14.3（`C:\Python314\python.exe`，经 `py -3`）
- pytest：9.0.2 · cw CLI：callwarden 0.3.23（CLI 治理通道，MCP 不可用）
- 执行工作区：`../cw_accept_t17959474`（隔离 worktree，detach 于 7f8138e4）
- 工作区 HEAD：`7f8138e4f21ee64225b4f2fe91cb1925e549a984`（= run_revision）
- 主工作区污染声明：`c:/git_work/callwarden` 存在无关在途文件（`deliverables/software-company/server_authority_residue_audit.json` 已修改 + 多个未跟踪目录），均不在 allowed_edit_scope 三个文件内，不影响本 AC 记录核验；三份 scope 文件在主工作区 `git status --porcelain` 亦为空。本轮测试与记录核验全部在隔离 worktree 执行。

## 命令原文

```text
cd C:/git_work/callwarden
py -3 cw.py task contract-show T-1795947803585-13de2d74 --revision 2 --json
```

```text
# envelope 文件核验
Read C:/git_work/callwarden/evidence/T-1795947803585-13de2d74/scope-revision-r2.envelope.json
```

## 统计（记录层材料）

daemon 投影（contract-show r2）关键字段：

| 字段 | daemon 值 | envelope 文件值 | 一致 |
|---|---|---|---|
| revision | 2 | 2 | Y |
| supersedes_revision | 1 | 1 | Y |
| supersedes_contract_hash | sha256:a6683f4abdd71cf15b8957e1a1f32b32df527f646aebceae7151e3f29a3aba82 | 同 | Y |
| allowed_edit_scope | server/daemon_autostart.py, tests/test_daemon_autostart_windows.py, **tests/test_host_process_registry.py** | 同 | Y |
| contract_id | TC-T-1795947803585-13de2d74 | 同 | Y |

本 AC 无 pytest 统计；共享执行批次见 evidence-A4.md（47 passed rc=0）。

## 必需 nodeid 完成表

记录层 AC，无 required nodeid。行为层支撑证据见 evidence-A4.md 第 5 段（47 条全部 passed，脚本生成）。

## 关键输出

daemon `contract-show --revision 2 --json` 返回的 envelope 与冻结文件 `scope-revision-r2.envelope.json` 逐字段一致；`allowed_edit_scope` 数组含 `tests/test_host_process_registry.py`；`acceptance_clauses` 五条与 envelope 逐字一致。

## 判读

- A1 断言三项全部成立：① r2 allowed_edit_scope 含 tests/test_host_process_registry.py；② revision=2；③ supersedes_revision=1 且 supersedes_contract_hash 精确锚定 r1 hash（sha256:a6683f4a…）。
- 判据落点：记录型 AC，六条件中 ①（revision 一致、零漂移）与 ⑥（collected>0，由共享批次 47 条支撑）适用并满足；②③④⑤ 由共享批次统一满足（见 evidence-A4.md 判读）。
- daemon 投影与冻结 envelope 无冲突、无漂移。

## 附件指针

- daemon 投影原文：本轮会话记录（`py -3 cw.py task contract-show T-1795947803585-13de2d74 --revision 2 --json`，rc=0，可复制复现）
- 冻结 envelope：`evidence/T-1795947803585-13de2d74/scope-revision-r2.envelope.json`
- planner 证据清单：`evidence/T-1795947803585-13de2d74/scope-revision-evidence.json`
