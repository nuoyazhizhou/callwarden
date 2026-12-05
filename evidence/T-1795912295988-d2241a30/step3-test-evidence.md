# step#3 test — 交付证据（卡 #7/#8）

卡：T-1795912295988-d2241a30（daemon-liveness / E2 实验 + 24h 观察 + 回归）
executor：executor-daemonlive-2
日期：2026-11-29

## 交付物

### 1. E2 实验自动化壳 — `tests/test_daemon_liveness_experiment.py`（新建）

- 三重隔离：每轮独立临时目录 `USERPROFILE=<tmp>` + `CW_DAEMON_TASK_DB=<tmp>\task.db` + `--http-bind 127.0.0.1:6399`；daemon manifest/PKI/DB/日志全落 `<tmp>\.callwarden`；**全程不碰 6374**（实验代码无 6374 写操作；前后各一次只读 GET /health 留痕共享实例）。
- 三场景 × 3 轮（reviewer obs #1 提高轮次）：
  - (a) legacy-degrade：KILL_ON job（无 BREAKAWAY_OK）内复现修复前降级路径 → host 退出 → 预期死（H1 可证伪预测）
  - (b) broker：同款 job 内经生产 `_spawn_via_broker_win32`（WMI 中介）→ host 退出 → 预期活 ≥300s + /health（AC-02-2 / AC-03-2）
  - (c) breakaway-ok：KILL_ON+BREAKAWAY_OK job 带 flag spawn（F6 保留路径）→ 预期活（对照）
- host 退出前等 daemon /health 就绪（三组公平对照）；观察窗采样 alive + /health（broker/对照 300s × 30s 间隔；legacy 60s + 死后 10s 复核）；ctypes 完整签名（reviewer obs #2：句柄 c_void_p 防截断）；精确清理（taskkill /T 仅实验 pid + tmp 删除重试）。
- pytest 门控：`CW_E2_EXPERIMENT=1` 才跑（默认 3 skipped，不阻塞常规套件）；`python tests/test_daemon_liveness_experiment.py` 直跑全量。

### 2. E2 全量结果 — `payloads/e2-results.json`（schema cw.e2.daemon-lifecycle.v1）

执行：2026-11-29 10:41–11:26 +0800（冒烟 1 轮 + 全量 3 轮）。

| 组 | 判定 | daemon_in_host_job | host 退出后 | /health |
|---|---|---|---|---|
| legacy-degrade | died 3/3（4.1/4.1/4.2s） | 1 | 死 | 不可达 |
| broker | survived 3/3 | 0（WmiPrvSE 代启） | 活，300s 窗 10 采样全程 alive | 全程 ok（ready 0.5–0.7s） |
| breakaway-ok | survived 3/3 | 0 | 活，300s 窗 10 采样全程 alive | 全程 ok（ready 3.0–9.6s） |

legacy 原始链：first_winerror=5 → downgraded=true → daemon_in_host_job=1 → died_at≈4.1s（三轮一致）。
共享 daemon 前后留痕：pid 33172（10:53:55 → 11:26:04）一致，未受扰。

结论：
1. **H1 端到端闭合**：真实 cw-daemon.exe 复现「5 → 降级 → 留 job → 4.1s 连坐」，与 E1b 哑进程层、生产失败 JSON 三方一致；可证伪预测未触发。
2. **修复有效**：中介启动 daemon 3/3 存活 ≥300s + health 全程可用 + 不在调用方 job（AC-02-2 / AC-03-2 PASS）；WMI 活体全链（Create → cmd /c 包装 → pid 轮询）验证通过。
3. **F6 路径不回归**：BREAKAWAY_OK 对照 3/3 存活（AC-02-4）。
4. H2/H3 不被直接排除（需 step#1 instrument 生产数据），如实声明。

### 3. 24h 跨会话观察 — experiment-results.md §9（PARTIAL + 续观察约定）

- PARTIAL 原因：修复未部署上线（refresh 部署线未执行），24h 窗未起算。
- 基线：pid 33172（07:27:18 启动）10:53:55 / 11:26:04 两次探活健康，~4h 跨多次 worker 会话未重启；registry 93 条 / active 1。
- 续观察约定：修复上线日起算 24h；registry 无新增 daemon 条目 + pid 33172 或其后继存活 + 跨 ≥3 worker 会话；E3 口径采样；卡 close 后补充 evidence 续记。

### 4. 全量回归（AC-03-4）— 133 tests, 1 failed, 4 skipped

命令：`pytest tests/test_host_process_registry.py tests/test_daemon_mutex.py tests/test_daemon_autostart.py tests/test_daemon_autostart_windows.py tests/test_mcp_http_gateway.py tests/test_daemon_liveness_experiment.py`

- 4 skipped = 实验壳门控 3 + 既有条件 skip 1。
- **1 failed（需裁决）**：`test_daemon_autostart.py::TestEnsureDaemonBoundedWindow::test_protocol_readiness_probe_retries_connected_but_unready_endpoint`。
  - 根因：该测试（白名单外，未改动）以 1.0s 窗口跑真实 spawn 链，隐含假设「winerror=5 降级 spawn 快速成功」。修复后 winerror=5 走中介：WMI pid 轮询 ~2s > 1.0s 窗口（测试窗口内无法完成），且沙箱/本机策略拦截 schtasks.exe（Program Blacklist，不可绕过）→ fail-closed → ensure_daemon 窗口耗尽返回 None。
  - 非沙箱复测同样失败（WMI 中介启动真 daemon 需 >1s，且 spawn 出的 daemon 会因 6374 冲突退出致 pid 定位落空）。
  - 定性：修复引入的**预期行为变化**在该测试上的体现（该测试测的是 readiness probe 重试逻辑，却耦合了真实 spawn 的速度假设）。修法 = mock `_start_daemon_platform`（同文件既有测试 `test_connects_after_delayed_daemon_start` 的既有模式，1 行），但 `tests/test_daemon_autostart.py` 不在本卡 7 文件白名单，executor 无权改动——**提请 team-lead 裁决：豁免该文件的单点 mock 修复，或记 backlog 由后续流程处理**。
  - AC-02-4 不被违反：其要求的 801 降级 / 正常 breakaway / 非 job 三场景均绿（本失败属 winerror=5 修复目标场景的行为变化）。

## 红线核对

- 共享 daemon（6374）：全程只读探活留痕（pid 33172 前后一致），无重启/杀/写
- 生产代码：本步零生产代码改动（实验壳 + 文档）
- 未使用 task.apply/close/supersede
- payloads/ 下 e1b-results-reviewer-repro.json、e1b-results-executor-original.json 未提交未改动
- 实验进程清理：9/9 轮 daemon pid 精确 taskkill + tmp 目录全删除（e2-results.json cleanup 字段全 true）
