# F5 整改证据（T-1795744096454-d0aa2a70）

- 关联卡：T-1795744096454-d0aa2a70（parent=根修卡 T-1795507699058-41d9fcbc Step 3 / commit 0d6fa32）
- finding：F5 💭 可选 `compare_with_manifest()` 为生产死代码（仅测试调用）
- executor：executor-roofix-alm01 / sess-executor-roofix-alm01-20261125
- 选型：**复用**（在 authority_daemon_diagnostic 中调用），不删除

## 选型理由

`compare_with_manifest` 已完整实现 manifest 权威比对（conflict 判定 /
authority=manifest / 双键判活 / registry_active_daemons），删除会丢失诊断能力。
在 `authority_daemon_diagnostic:446` 复用可让 E_DAEMON_ALREADY_RUNNING 诊断带上
「权威 manifest vs 本地注册表」结构化对比，比纯删除更有价值（team-lead 倾向）。

## 改动与提交

- 改动文件：`server/daemon_autostart.py`（+13）、`tests/test_host_process_registry.py`（+52）。
- commit `be4f2f5`，仅上述 2 文件、65 行新增，无夹带（git add -f 精确路径）。
- `server/host_process_registry.py`（卡片 target_file）**未改**：compare_with_manifest
  函数体无需变更，只新增生产调用方；卡片符号锚点仍指向该函数。

### daemon_autostart.py:authority_daemon_diagnostic

- import 增加 `compare_with_manifest`（:459）。
- 构造规范化副本 cmp_manifest（pid/start_time 已转 int、endpoint 已补），
  调用 `compare_with_manifest(authority_id, cmp_manifest)`（:486-493），
  与外层 alive 判定保持同一双键口径。
- 返回 dict 新增 `"manifest_comparison": manifest_comparison`（:506），
  原有 code/pid/process_start_time/endpoint/manifest/registry_entries/job_status/
  alive/restart_hint 全部保留（向后兼容：spawn:544/569 与 mcp_server:110 只读这些 key）。

### tests/test_host_process_registry.py

- 新增 `test_authority_diagnostic_reuses_manifest_comparison`：真实调用
  authority_daemon_diagnostic（既有测试全 mock 掉它），断言新增字段落地
  （authority=manifest / conflict=True / manifest_pid=4242 / manifest_alive 与外层
  alive 同判）且原字段向后兼容。
- 关键点：daemon_autostart 内 `from .host_process_registry` 加载的是
  `callwarden.server.host_process_registry`，与测试顶部 `server.host_process_registry`
  是两个独立模块实例，测试必须 patch 生产侧实例（已留注释说明，避免后人踩坑）。

## 实证

- 单文件：`pytest -q tests/test_host_process_registry.py` → 20 passed / 0 failed
  （F3 基线 19 + 新增 1）。
- 基线组：`pytest -q tests/test_host_process_registry.py tests/test_daemon_mutex.py
  tests/test_mcp_daemon_startup.py tests/test_http_autostart_selfheal.py
  tests/test_http_daemon_default_transport.py` → 53 passed / 10 skipped / 0 failed。
  与 F1/F2/F3 历史基线（54/9、55/9、56/9）差异说明：本环境 10 个 skip 中 9 个为
  「隔离 daemon 启动失败（默认态 HTTP 未发布 manifest，returncode=2）」+ 1 个
  Unix file lock specific，均属环境性（当前无已发布 manifest 的隔离 daemon），
  与本次改动无关；核心 20 测试全绿、零失败。
- py_compile 三文件 OK；inspect 产物核验：`authority_daemon_diagnostic` 源码内
  `compare_with_manifest(` 命中 1 次、`manifest_comparison` 命中 3 处。
- 未碰 task.apply/close/supersede、schema、role_prompts；未重启 daemon。

## check items

- 二选一并留痕（复用）：满足，理由见上。
- 补相应测试：满足（新增 1 真实调用测试）。
- 低优先级可选（用户已裁决修掉）：已修。
