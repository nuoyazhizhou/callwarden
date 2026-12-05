# Reviewer Verdict R1 — T-1795466935715-4d42c918

- dispatch_id: DSP-REV-T1795466935715-R1-20261201
- 评审版本（snapshot）：`6e574d9`（`git merge-base --is-ancestor` 实测：b2000c0 → 6e574d9 → HEAD 血统成立）
- 评审时 HEAD：`70cd3d9`（漂移检查：`git log 6e574d9..HEAD -- <涉改文件>` 共 15 个后续提交，逐项核对关键提交未破坏本卡语义，且测试在 HEAD 复跑全绿）
- reviewer：callwarden-alm-reviewer-t1795466935715-r1（全新注册身份）
- lease：L-2fb27d6e487df883（token 不落盘）

## 实测涉改面（与步骤声称落点差异声明）

| 提交 | 声称 | 实测（git show --name-only） |
| --- | --- | --- |
| b2000c0 | rust_ext/src/daemon/session_store.rs | **rust_ext/src/daemon/dispatch.rs（+12）+ rust_ext/src/daemon/workspace.rs（+586）** |
| 6e574d9 | — | rust_ext/src/daemon/session_store.rs（+23，纯测试） |

差异定性：session_store.rs 模块本体由前置提交 bbaa53f（日志）/4ce1e4b（准入）/fd8798f（测试）建立；
本卡 diff 面是"接线 + 补默认 env 显式用例"，符合标题"接线 durable session log 与会话准入屏障"。
评审以实测为准。

## AC 核销表

| AC | 判定 | 证据 |
| --- | --- | --- |
| AC1 事件日志（注册/激活/切换/结束，落盘、上限、轮转） | ✅ | 四类事件全接线：connect 首次=Register+Activate、重连=Register+Switch（detail 记 from:旧session）、workspace.session.end=End（dispatch.rs:560 路由 + workspace.rs handle_workspace_session_end）；SessionEventLog append-only JSONL、flush+sync_all、轮转 max_file_bytes（CALLWARDEN_SESSION_LOG_MAX_BYTES，默认 8 MiB）+ max_rotated_files（CALLWARDEN_SESSION_LOG_MAX_FILES，默认 8）；测试 test_connect_appends_register_activate_switch_events、test_rotation_keeps_old_files_and_replays_all_events、test_rotation_prunes_only_when_over_retention 全绿 |
| AC2 admission barrier（env 可调阈值、超限结构化拒绝） | ✅ | 阈值 env=CALLWARDEN_SESSION_MAX_ACTIVE_SESSIONS，默认 8，0 不限（from_env）；拒绝为稳定错误码 E_SESSION_ADMISSION_LIMIT + 结构化上下文（workspace_id/active_sessions/limit，SessionAdmissionError::to_json）；传播面：dispatch.rs:3399 路由 → DaemonRpcError（error.code 可机读）；测试 test_admission_barrier_rejects_new_session_over_limit（断言 code+三字段）、6e574d9 的 test_admission_limit_from_default_env_var（未配置/合法值/0 三态） |
| AC3 重启恢复（由日志回放会话视图） | ✅ | 准入视图每次 connect 从持久化日志 replay 重建（workspace.rs:2550 区域），不依赖进程内状态；test_session_view_recovered_from_log_after_restart 用真实 drop+同 registry.db 重建模拟重启，断言恢复视图驱动准入拒绝与 session.end 放行，断言有效 |
| 向后兼容（旧会话行为不回归） | ✅ | test_connect_default_limit_allows_reconnect（默认上限下 3 次连续重连全放行，epoch 1→3）；SQLite 会话表语义未改，daemon_handle_connect 原路径保留 |

## 测试独立重跑（canonical 根，评审时 HEAD=70cd3d9）

命令：`cargo test --manifest-path rust_ext/Cargo.toml session`（编译 8m21s + 复跑）
结果：**lib 目标 58 passed / 0 failed**（session_store 单测 + workspace 集成测试）；其余目标 0 匹配全 ok。
关键用例逐一确认存在且通过：6 个 workspace 集成测试 + test_admission_limit_from_default_env_var +
test_corrupted_lines_are_skipped（损坏行跳过有覆盖）。

## HEAD 漂移核对（6e574d9..HEAD，涉改文件共 15 提交）

关键提交逐项核对：c4845e0（DAEMON_ENV_LOCK 共享——反而收紧了 env 纪律）、ddd5c3e（workspace 多注册消歧）、
f809e43（contract_body 只读分发）——均未破坏 session log/admission 语义；HEAD 处测试复跑全绿为直接证据。

## Findings（无 🔴；🟡×2、💭×3，另 governance 缺登记 1 条）

- 🟡 session_store.rs:819 `test_admission_limit_from_default_env_var` 直改进程级环境变量未持
  `config::test_env_lock::DAEMON_ENV_LOCK`——config.rs:568/dispatch.rs:5575/workspace.rs:4798 的同类
  env 测试均持锁（O-06/c4845e0 确立的纪律）。当前无其他用例触碰该键、测试通过，但并行用例未来触碰该键
  或锁序约定演进时有 flake 风险。修好条件：测试持 DAEMON_ENV_LOCK 或改走 from_env_key 唯一键 seam。
- 🟡 workspace.rs connect 准入拒绝把结构化 JSON 折叠进 error.message 字符串
  （`DaemonRpcError::new(err.code, err.to_json().to_string())`）——error.code 稳定可机读，但
  workspace_id/active_sessions/limit 需客户端二次解析 message 字符串；若 RPC envelope 支持，
  建议原生结构化 data 字段。现测试对 code+内嵌字段均有断言，非阻塞。
- 💭 Python 客户端面无 E_SESSION_ADMISSION_LIMIT 显式处理与 workspace.session.end 入口
  （server/agent_protocol.py 握手走通用错误路径，无 CLI/RPC 辅助命令结束会话）。合同 AC 未要求 CLI
  命令，不阻塞；交主理人核对后续范围。
- 💭 准入 check→append 的原子性依赖"daemon 全局状态锁独占分发"不变量（http_server.rs:663
  state.lock().await），代码未文档化该前提；未来改并发分发会引入 TOCTOU。建议注释固化。
- governance（台账/证据缺失定性，legacy 线系统性口径）：cw_task_commit_ledger.json 中本任务 0 条登记
  （实测 grep=0）；evidence/T-1795466935715-4d42c918/ 目录评审前不存在。commit message 内嵌 task_id、
  代码与测试已由评审独立复核，不阻塞 verdict。修好条件：补登记 b2000c0/6e574d9（task_id/commit_id/
  status/scope/note 五要素）并建 evidence 目录补测试原始输出。

## 覆盖矩阵

| 改动点 | 调用方 | 覆盖 | 缺口 |
| --- | --- | --- | --- |
| dispatch.rs workspace.session.end 路由 | dispatch_inner | ✅ 集成测试×2 | 默认 trait impl 的 method_not_found 分支无直接用例 |
| workspace.rs WorkspaceResources.session_event_log 注入 | get_or_init_resources | ✅ 正常路径 | with_limits 初始化失败（resources_init_failed）分支无用例 |
| workspace.rs connect 准入屏障 + 事件追加 | daemon_handle_connect | ✅ 超限拒绝/重启恢复/默认重连/事件序列 | HTTP 传输面真实进程 e2e 未测（仅 in-process dispatch） |
| workspace.rs handle_workspace_session_end SQLite 事务 | RPC | ✅ 清理+校验断言 | 事务 COMMIT 失败回滚路径无模拟用例 |
| session_store.rs from_env | connect limiter | ✅ 6e574d9 三态 | env 非法值（非数字）回退未显式断言；未持 DAEMON_ENV_LOCK（🟡1） |
| session_store.rs 轮转/回放/损坏行 | connect/session.end | ✅ 单测级全绿 | 轮转未与活跃 connect 流量交错测试；多 workspace 共享阈值下计数隔离未测 |

## 未覆盖路径

1. 真实 daemon 进程 + HTTP 传输面的准入拒绝/session.end 端到端（现测止于 in-process dispatch）。
2. append 写失败（磁盘满/fsync 失败）fail-closed 分支——无模拟用例；该分支正确性仅靠代码审查确认。
3. 轮转与活跃会话写入的并发交错；rotation 测试为单元级顺序场景。
4. 多 workspace 同时活动、共享同一上限时的准入计数隔离。
5. CALLWARDEN_SESSION_MAX_ACTIVE_SESSIONS 非法值（负数/非数字）回退默认值的显式断言。
6. Python agent_protocol 握手面对拒绝错误的端到端表现。

环境对账备注：本机存在两份检出——canonical `C:/git_work/callwarden` 与宿主 worktree 副本
`C:/Users/wanpi/WorkBuddy/Worktrees/callwarden/master-8ff34791`。评审期 git 历史读取与 cargo 测试
在 HEAD=70cd3d9 的工作区执行；canonical 在评审进行中前进到 6541401（他人并行交付）。实测三个涉改
文件 sha256 在两份检出完全一致（见 manifest），故本评审对 snapshot 6e574d9 与两处 HEAD 均有效。
治理命令（next-action/lease/verdict/handoff）全部经 canonical 的 cw.py 提交。

## 结论

**PASS**（无 blocker findings；🟡/💭 全列于上，交主理人核对后续整改范围）
