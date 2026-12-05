# F4 整改证据（T-1795744095778-a85ae668）

- 关联卡：T-1795744095778-a85ae668（parent=根修卡 T-1795507699058-41d9fcbc Step 3）
- finding：F4 🟡 治理证据缺陷 changes 覆盖不完整
- executor：executor-roofix-alm01 / sess-executor-roofix-alm01-20261125
- 本卡性质：治理记录类整改，未改任何源码（纯验证 + 机制自查）

## step#0 机制自查（S-1795744095792-a9337960）：现有 RPC 不支持安全回填

结论：在不改治理结构（task_steps.target_file 白名单）前提下，daemon 现有 RPC
无法把 commit 0d6fa32 其余 4 文件 changes 回填到根修卡 Step3，按派工指示停下、
不硬造。证据链：

1. `task.report` 的 changes 写入 `change_audit`，但每项 file_path 必须通过
   step.target_file 白名单校验，否则 `E_CHANGE_PATH_NOT_ALLOWED`。校验逻辑：
   `!allowed.iter().any(|item| item == &file_path)` → 拒绝。
2. 根修卡 Step3 = S-1795507699843-70a0bea0 的 target_file 仅
   server/daemon_autostart.py。回填前只读查询 change_audit 全局仅 1 条：
   `S-1795507699843-70a0bea0 server/daemon_autostart.py 0d6fa32`，其余 4 文件
   （host_process_registry.py / daemon_mutex.py / mcp_server.py /
   test_host_process_registry.py）从未登记。
3. 无 RPC 可 UPDATE task_steps.target_file（target_file 只在 INSERT task_steps
   时写入）；重报带 4 文件会被白名单拒绝。
4. `evidence.append` 写 task_evidence_events 而非 change_audit，task show /
   findings 读不到 changes，不能满足回填。

未实测重报写入，避免改变根修卡状态。请求主理人裁决：授权改治理结构扩
target_file，或接受 changes 覆盖不完整为已知治理缺口。

## step#1 task-map 纯验证（S-1795744095792-a9359984）：F4 条目已存在

只读核对 `.design/preq/task-map.md`，F4 整改条目此前落库时已回填，无需改历史行：

- line 63 表格行：`| F4 | 建单 | P2 🟡 | 无 | fix | T-1795507699058-41d9fcbc.Step3
  fix 回填 commit 0d6fa32 其余 4 文件 changes 记录 | REQ-GAP |
  T-1795744095778-a85ae668 |`（含 finding=F4/loop=1/verdict=BLOCKED/task_id 锚定）。
- §14.5 F4 payload：line 132 标题、line 137 description（finding=F4 / loop=1 /
  verdict=BLOCKED / source_reviewer=reviewer-roofix-alm01）、line 140 steps
  check_items「不改历史行」。

满足 check item「task-map 追加 F4 整改条目并注明 finding=F4/loop=1/verdict=BLOCKED；
不改历史行」。本步未改任何文件或历史行。

## 影响面

本卡零源码改动，无 commit；不回归任何测试。git HEAD 仍为 aacc4e6（F3 step#1）。
