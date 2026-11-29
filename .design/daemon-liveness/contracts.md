# daemon 反复被回收 — 步骤级契约（R0）

- **feature**: daemon-liveness
- **阶段**: R0（契约初版）
- **生成时间**: 2026-11-29 08:20 +0800
- **依据 HEAD**: `d5eef90`
- **契约单源**: 本文件是 C1-C5 的唯一契约来源；`task-map.md` 只做卡片↔task 映射，不重复契约正文。

---

## 1. 契约卡片

### C1 — `_record_degrade_event`（新增私有 helper，step#1）

| 项 | 内容 |
|---|---|
| 签名 | `def _record_degrade_event(winerror: int, cmd: list, downgraded: bool) -> None`（名称与落点由实现者定，语义不得变） |
| 入参 | `winerror`（5/801 等）、`cmd`（spawn 命令摘要，**不得含敏感 env 值**）、`downgraded`（降级是否成功） |
| 出参 | 无。副作用：向 `<runtime_dir>/degrade-events.jsonl` 追加一行 `{"ts": <unix>, "pid": <os.getpid()>, "winerror": ..., "downgraded": ..., "cmd": [...]}`；写失败**不阻断** spawn 主流程（捕获 OSError 记 logger） |
| 异常路径 | 磁盘只读/目录缺失 → 静默降级为 logger.warning（与现状一致），但主流程不因观测失败而失败 |
| 校验归属 | 归属本 helper（自写自读，无外部校验方） |
| 复用/新建 | new（symbol-anchor E11 反证：现无持久化符号） |
| 测试要点 | AC-01-1：monkeypatch Popen 抛 winerror=5 → JSONL 追加一行字段齐备；winerror=801 同样落盘；写失败时 spawn 仍成功 |

### C2 — `_spawn_via_broker_win32`（新增中介 spawn，step#2）

| 项 | 内容 |
|---|---|
| 签名 | `def _spawn_via_broker_win32(cmd: list, child_env: dict) -> subprocess.Popen`（返回值形状与 `_popen_detached_win32` 一致，便于 `spawn_http_daemon` 无缝换用） |
| 入参 | `cmd`（daemon 二进制 + `--http-bind`）、`child_env`（含 CW_DAEMON_TRANSPORT/TASK_DB/HTTP_BIND，语义与现 spawn 一致） |
| 行为 | 首选 WMI `Win32_Process.Create`（进程由 WmiPrvSE 服务宿主创建，**不在调用方 job 中**）；WMI 不可用（COM 错误/权限拒绝）时备选 schtasks /run（一次性注册的任务，安装期注册，运行期只触发）；两者都失败 → 抛 `OSError`（携带结构化 winerror/错误码），**绝不回落到无 breakaway 的 Popen** |
| 出参 | Popen 兼容对象（至少含 `.pid`；`spawn_http_daemon` 后续 register_process/health 流程不变） |
| 异常路径 | ① WMI 被禁 → 切 schtasks；② schtasks 也不可用 → 结构化失败上抛（`spawn_http_daemon` 既有 `except OSError` → 返回 None + E_DAEMON_START_FAILED 语义保持）；③ 中介启动成功但 daemon 未就绪 → 既有 health 窗口超时路径 |
| 校验归属 | 启动结果由 `spawn_http_daemon` 既有 health 等待判定；本函数只保证「进程已由中介创建」 |
| 复用/新建 | new（symbol-anchor E13 反证：全仓无 WMI spawn 先例） |
| 测试要点 | AC-02-1：winerror=5 用例断言走本函数或结构化错误，**断言不存在无 breakaway 的 Popen 回落**；AC-02-2：E2(b) 实验宿主退出后 daemon 存活 ≥300s；正常 breakaway 场景（job 允许时）行为与 F6 版本一致（AC-02-4） |

### C3 — `_popen_detached_win32` 改造（extend，step#2）

| 项 | 内容 |
|---|---|
| 现状 | try breakaway → winerror∈{5,801} → logger.warning → 无 breakaway 重试（`server/daemon_autostart.py:76-101`） |
| 目标行为 | winerror=**801**（不在 job 中，语义等价「无 job 可脱」）→ 保留降级重试 + **调用 C1 落盘事件**（不变更行为，只补观测）；winerror=**5**（job 拒绝 breakaway）→ **不再降级**，改走 C2 中介；其他 OSError 原样抛出（不变） |
| 兼容性 | breakaway 成功路径字节级不变；`_start_daemon_windows` 与 `spawn_http_daemon` 两个调用点签名不变 |
| 异常路径 | C2 失败 → 上抛（fail-closed）；禁止吞错后静默起一个连坐 daemon |
| 测试要点 | AC-02-1/AC-02-4；monkeypatch 三场景（5→中介/801→降级+落盘/2→原样抛） |

### C4 — `reconcile_stale` 死亡口径（extend，step#1）

| 项 | 内容 |
|---|---|
| 现状 | 回填 `status: stale`，无死亡时间/存活时长（`server/host_process_registry.py:323`） |
| 目标行为 | 回填时追加 `died_detected_at`（本次 reconcile 时间）与 `lifetime_seconds`（`died_detected_at - process_start_time`，start_time 缺失时置 null） |
| 兼容性 | 只增字段不改既有字段；`read_all`/`compare_with_manifest` 消费方不受影响（新增键向后兼容） |
| 异常路径 | 时间取值失败 → 字段置 null，不阻断 reconcile |
| 测试要点 | AC-01-3：构造 active 条目 → reconcile → 断言两字段存在且 lifetime 为正数 |

### C5 — `Start-DaemonDetached` 同款修复（extend，step#2）

| 项 | 内容 |
|---|---|
| 现状 | CreateProcess 带 breakaway；仅 801 降级；winerror=5 throw（07:22 部署失败报错原文）；`$LogPath` 参数未接线（`scripts/refresh_shared_runtime.ps1:458-506`） |
| 目标行为 | winerror=5 → 与 C2 同款中介（或显式失败并写 evidence JSON，**不得静默**）；`$LogPath` 真正用于重定向 daemon stdout/stderr（STARTUPINFO 句柄或 Start-Process RedirectStandardOutput 语义，由实现者择一，验收=日志文件非空） |
| 兼容性 | 成功路径 flags 不变；evidence JSON schema 不变（新增可选字段允许） |
| 测试要点 | AC-02-3：脚本静态断言（LogPath 被引用 + 5 不再直接 throw 吞掉）+ 临时 endpoint 干跑（不碰 6374，可 N/A 留证） |

## 2. 门禁核对（G6 四件套）

- 方案对比 ≥2（含失效模式）：requirements-brief §5（A 推荐 / B 否决 / C 收编为 step#1）。
- 被否决理由逐条：requirements-brief §5 方案 B（3 条）、方案 C（1 条 + 收编说明）。
- 异常场景矩阵 ≥8：requirements-brief §6（10 类）。
- 未决项三态：requirements-brief §7（confirmed 3 / assumption 2 / open 4）。

## 3. 纪律红线（贯穿所有 step）

- 只读查询 daemon；禁止重启/杀共享 daemon（6374）；禁止 task.apply/close/supersede。
- 实验三重隔离：USERPROFILE 重定向 + CW_DAEMON_TASK_DB + 独立 endpoint（6399）；实验 pid 记录、实验后清理。
- 生产代码改动仅限 symbol-anchor §2 白名单；step target_file 逐条对应。
