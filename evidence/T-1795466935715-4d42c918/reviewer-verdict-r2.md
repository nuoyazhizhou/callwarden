# Reviewer Verdict R2 — T-1795466935715-4d42c918（502 中断后全新身份独立重审）

- reviewer：reviewer-sessionlog-r2（全新注册身份，session sess-sessionlog-r2-1796114563）
- 评审版本（snapshot）：`6e574d9`
- 评审时 HEAD：`d775832`
- lease：L-56eee3d945fc2296（token 不落盘），fencing_counter=2
- 独立性：本评审独立重读两提交全文 diff 与 session_store.rs 模块本体（953 行），未复用 r1 结论；r1 报告仅作交叉参照。

## 实测涉改面

| 提交 | 声称落点 | 实测（git show --stat） |
| --- | --- | --- |
| b2000c0 | rust_ext/src/daemon/session_store.rs | **dispatch.rs（+12）+ workspace.rs（+586）** |
| 6e574d9 | rust_ext/src/daemon/session_store.rs | session_store.rs（+23，纯测试） |

范围偏差定性：allowed_edit_scope 仅列 session_store.rs，b2000c0 超出（dispatch.rs/workspace.rs）。
逐行核验：dispatch.rs +12 为 workspace.session.end 的 trait 默认实现（method_not_found）+ 路由一行；
workspace.rs +586 为 session_event_log 资源注入、connect 准入屏障与事件追加、handle_workspace_session_end
实现、6 个集成测试——均为接线所必需，无越界破坏。session_store.rs 模块本体（SessionEventLog /
SessionAdmissionLimiter）由前置任务 T-1795451990362-90d9154c（bbaa53f/4ce1e4b/fd8798f，2026-11-24 01:36-01:40）
建立，与本卡提交边界经 git log --follow 实测确认。定性 🟡 非阻塞（既往口径）。

## AC 核销表（独立证据）

| AC | 判定 | 证据 |
| --- | --- | --- |
| AC① 注册/激活/切换/结束事件追加落盘；磁盘上限与轮转；重启后回放恢复 | ✅ | 四类事件全接线：connect 首次=Register+Activate、重连=Register+Switch（detail=from:旧session，workspace.rs handle_workspace_connect 事件追加段）；workspace.session.end=End（dispatch.rs 路由 + handle_workspace_session_end）；SessionEventLog append-only JSONL + flush + sync_all（session_store.rs:373-393）；轮转 CALLWARDEN_SESSION_LOG_MAX_BYTES（默认 8 MiB）/_MAX_FILES（默认 8），maybe_rotate 先 rename 后删最旧（442-462）；重启恢复=每次 connect 从持久化日志 replay 重建视图（不依赖进程内状态），test_session_view_recovered_from_log_after_restart 以 drop+同 registry.db 重建模拟重启，断言恢复视图驱动拒绝与放行 |
| AC② 超阈值拒绝新会话；结构化错误码；阈值 env 可调 | ✅ | limiter.check 在 connect 写入前调用（先 check 后写）；拒绝=稳定错误码 E_SESSION_ADMISSION_LIMIT + SessionAdmissionError::to_json（workspace_id/active_sessions/limit）；阈值 CALLWARDEN_SESSION_MAX_ACTIVE_SESSIONS（默认 8，0 不限），from_env 未配置/合法值/0 三态有显式测试（6e574d9 test_admission_limit_from_default_env_var） |
| AC③ 准入拒绝测试；旧会话行为向后兼容；重启恢复测试 | ✅ | 拒绝测试=test_admission_barrier_rejects_new_session_over_limit（断言 code+三字段+结束后放行）；向后兼容=test_connect_default_limit_allows_reconnect（默认上限 3 次重连全放行 epoch 1→3）+ SQLite 会话表语义未改、daemon_handle_connect 原路径保留；重启恢复测试见 AC① |

## 测试独立重跑（评审 HEAD=d775832）

- `cargo test session`：**lib 58 passed / 0 failed**（3.17s）
- `cargo test --lib workspace::tests::test_connect`：**11 passed / 0 failed**——补齐被 "session" 过滤器
  排除的 test_connect_appends_register_activate_switch_events / test_connect_default_limit_allows_reconnect（两测试名不含 "session"，首跑被 filtered out；已确认存在且通过）
- 本卡直接相关 6 个 workspace 集成测试 + session_store 18 个单测全部通过

## HEAD 漂移核对（6e574d9..HEAD 涉改文件共 10 提交）

ddd5c3e（同根多注册消歧）、c4845e0（DAEMON_ENV_LOCK 跨模块共享——反而收紧 env 纪律，使 🟡2 的锁依据
config.rs:535 成立）、8dec861/0f68cd4/6768d11/633fca6/8efea3c（probe 插桩与测试构造）、50a778e/3f56282
（merge/wip）——均未触碰 session log/admission 语义；HEAD 处测试复跑全绿为直接证据。

## Findings（无 🔴；🟡×4、💭×3，governance 缺登记 1 条）

- 🟡【范围偏差】b2000c0 改 dispatch.rs/workspace.rs 超出 allowed_edit_scope（仅 session_store.rs）。
  实测改动均为接线必需、无越界破坏，定性非阻塞；归属 executor 在交付说明中显式声明即可闭环。
- 🟡【测试纪律】session_store.rs:819 test_admission_limit_from_default_env_var 直改进程级环境变量
  （set_var/remove_var）未持 config::test_env_lock::DAEMON_ENV_LOCK（config.rs:535）；workspace.rs:4798/
  4883/4890、dispatch.rs:5575 同类 env 测试均持锁。当前无并行用例触碰该键、测试通过；未来并行用例触碰
  CALLWARDEN_SESSION_MAX_ACTIVE_SESSIONS 时有 flake 风险。修好条件：持 DAEMON_ENV_LOCK 或改走
  from_env_key 唯一键 seam（同文件 test_admission_limit_from_env_key 即此写法）。
- 🟡【错误结构】workspace.rs connect 准入拒绝把结构化 JSON 折叠进 error.message 字符串
  （DaemonRpcError::new(err.code, err.to_json().to_string())）——error.code 稳定可机读，但
  workspace_id/active_sessions/limit 需客户端二次解析 message。测试对 code+内嵌字段均有断言。
  建议：若 RPC envelope 支持，改用原生结构化 data 字段。
- 🟡【语义观察】准入阈值在既有单 active 会话模型下 limit>=2 无约束力：daemon_handle_connect 每次
  撤销该 workspace 全部旧 active session（replicator.rs:146-152）、workspace_active_session 单行，
  日志完整时每 workspace 未结束会话数恒为 1；check 统计未结束记录数（session_store.rs:296-301），
  故 limit=1 时第二次 connect 全拒（含同 session 重连）、limit>=2 恒见 1<limit 永不拒绝——
  "阈值 env 可调"实际只有 0（不限）/1（排他）两档有效。AC② 字面满足（超阈值拒绝在 limit=1 有测试），
  默认 8 与旧行为完全一致（AC③ 兼容成立），非阻塞；但运维设 2..∞ 期望限并发会得到"永不拒绝"。
  建议：env 文档/注释明确该语义，或改按时间窗口 connect 频次等真实并发指标计数。
- 💭 每次 connect 全量 replay 日志（O(全部事件)），默认上限 8 MiB×8≈64 MiB 时单次 connect 读
  ~40 万行 JSON。当前规模无碍，建议后续以 last_seq 增量回放或内存缓存。
- 💭 轮转删除最旧旋转文件后，若被删事件含活动会话的 Register/Activate（该会话从未 End），
  回放视图将少计该会话 → 准入 fail-open（默认配置约 20 万次 connect 才触发）。系"磁盘上限"AC 的
  固有权衡，建议文档化。
- 💭 Python 客户端面无 E_SESSION_ADMISSION_LIMIT 显式处理与 workspace.session.end 入口（合同 AC
  未要求 CLI 命令）。交主理人核对后续范围。
- governance（legacy 线系统性口径，不阻塞）：cw_task_commit_ledger.json 本任务实测 grep=0 条登记；
  evidence 目录评审前仅有 r1 文件。commit message 内嵌 task_id、代码与测试已独立复核。修好条件：
  补登记 b2000c0/6e574d9（task_id/commit_id/status/scope/note 五要素）并留存本评审 evidence。

## 覆盖矩阵

| 改动点 | 调用方 | 覆盖 | 缺口 |
| --- | --- | --- | --- |
| dispatch.rs workspace.session.end 路由 | dispatch_inner | ✅ 集成测试×2 | trait 默认 method_not_found 分支无直接用例 |
| workspace.rs WorkspaceResources.session_event_log 注入 | get_or_init_resources | ✅ 正常路径 | with_limits 初始化失败（resources_init_failed）分支无用例 |
| workspace.rs connect 准入屏障 + 事件追加 | daemon_handle_connect | ✅ 超限拒绝/重启恢复/默认重连/事件序列（实测 11+58 全绿） | HTTP 传输面真实进程 e2e 未测（止于 in-process dispatch） |
| workspace.rs handle_workspace_session_end 事务 | RPC | ✅ 清理+校验断言 | COMMIT 失败回滚路径无模拟用例 |
| session_store.rs from_env | connect limiter | ✅ 三态显式断言 | 未持 DAEMON_ENV_LOCK（🟡2） |
| session_store.rs 轮转/回放/损坏行 | connect/session.end | ✅ 单测全绿 | 轮转与活跃 connect 流量并发交错未测；多 workspace 共享阈值计数隔离未测 |

## 未覆盖路径

1. 真实 daemon 进程 + HTTP 传输面的准入拒绝/session.end 端到端（现测止于 in-process dispatch）。
2. append 写失败（磁盘满/fsync 失败）fail-closed 分支——无模拟用例，正确性仅靠代码审查确认；
   limit=1 时该残留会同时挡住同 session 重连自愈路径（极端组合，未测）。
3. 轮转与活跃会话写入的并发交错；rotation 测试为顺序场景。
4. 多 workspace 同时活动、共享同一上限时的准入计数隔离。
5. CALLWARDEN_SESSION_MAX_ACTIVE_SESSIONS 非法值（负数/非数字）回退默认的显式断言
   （from_env_key 路径有、默认键路径无）。
6. Python agent_protocol 握手面对拒绝错误的端到端表现。

## 结论

**PASS**（无 blocker；🟡×4/💭×3/governance 缺登记 1 全列于上，交主理人核对后续整改范围）
