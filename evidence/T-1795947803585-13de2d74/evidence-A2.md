# A2 · contract lineage 连续：append-only 追加 r2，r1 hash 不变，expected_previous_hash=r1 hash

- 结论：**PASS**（记录层 AC，daemon 投影双 revision 对照核验）
- Task：T-1795947803585-13de2d74 · contract TC-T-1795947803585-13de2d74
- run_revision：`7f8138e4f21ee64225b4f2fe91cb1925e549a984` · code_revision：同
- branch：detached（隔离 worktree `../cw_accept_t17959474`）· 证据时间：2026-11-30 19:34 +0800

## 环境指纹

- OS：Windows-11-10.0.26300-SP0（x64）· Python：CPython 3.14.3（`C:\Python314\python.exe`）
- pytest：9.0.2 · cw CLI：callwarden 0.3.23（CLI 治理通道；workspace_id=1 / instance 4baea3ff12c2ea5c）
- 执行工作区：`../cw_accept_t17959474` · 工作区 HEAD：`7f8138e4f21ee64225b4f2fe91cb1925e549a984`（= run_revision）
- 污染声明：同 evidence-A1.md 第 2 段（主工作区无关在途文件不触本 AC；本轮核验在隔离 worktree 执行）

## 命令原文

```text
cd C:/git_work/callwarden
py -3 cw.py task contract-show T-1795947803585-13de2d74 --revision 1 --json
py -3 cw.py task contract-show T-1795947803585-13de2d74 --revision 2 --json
```

## 统计（记录层材料）

| 项 | r1 投影 | r2 投影 | 断言 |
|---|---|---|---|
| revision | 1 | 2 | append-only 递增 |
| contract_hash | `sha256:a6683f4abdd71cf15b8957e1a1f32b32df527f646aebceae7151e3f29a3aba82` | `sha256:1cb61be28ed812df224196929fa0c9bc10ce7fa3f99d0d77e71941634a39900b` | r2 为新 hash |
| r1 hash 是否不变 | `a6683f4a…`（与 planner scope-revision-evidence.json 记录、r2 supersedes_contract_hash 三方一致） | — | Y |
| r2 expected_previous_hash（= supersedes_contract_hash） | — | `sha256:a6683f4a…` = r1 contract_hash | Y |
| r1 envelope 是否仍可读、未被改写 | 可读（allowed_edit_scope 仍为两文件：server/daemon_autostart.py, tests/test_daemon_autostart_windows.py） | — | Y（append-only） |

本 AC 无 pytest 统计；共享执行批次见 evidence-A4.md（47 passed rc=0）。

## 必需 nodeid 完成表

记录层 AC，无 required nodeid。行为层支撑证据见 evidence-A4.md 第 5 段。

## 关键输出

- `contract-show --revision 1` 返回 `contract_hash: sha256:a6683f4abdd71cf15b8957e1a1f32b32df527f646aebceae7151e3f29a3aba82`，r1 envelope 正文（objective / handoff / 两文件 scope）与 planner 建单时记录一致，未被追改。
- `contract-show --revision 2` 返回 `supersedes_contract_hash: sha256:a6683f4a…`，精确等于 r1 `contract_hash`；r2 `dependencies[0]` 亦声明 `supersedes: Task Contract r1 hash=sha256:a6683f4a…`。

## 判读

- lineage 三项全部成立：① r1 hash 现值未变（daemon 现读 = planner 冻结记录 = r2 supersedes 锚点，三方一致）；② r2 以 append-only 方式追加（r1 正文未被改写，仍按 revision=1 独立可读）；③ expected_previous_hash（supersedes_contract_hash）= r1 hash。
- 判据落点：记录型 AC；六条件 ①（版本一致零漂移）满足，②③④⑤⑥ 由共享批次统一满足（见 evidence-A4.md）。
- 无 GAP、无 BLOCKED 项。

## 附件指针

- daemon 投影原文：`py -3 cw.py task contract-show T-1795947803585-13de2d74 --revision 1 --json` / `--revision 2 --json`（rc=0，可复制复现）
- planner 冻结记录：`evidence/T-1795947803585-13de2d74/scope-revision-evidence.json`（r1_contract_hash 字段）
- 冻结 envelope：`evidence/T-1795947803585-13de2d74/scope-revision-r2.envelope.json`
