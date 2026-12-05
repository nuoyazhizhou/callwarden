# F7 整改证据（T-1795831521518-0c880ea4）

- 关联卡：T-1795831521518-0c880ea4（parent=根修卡 T-1795507699058-41d9fcbc / D3 scope / 合同 r3 hash c347042f…14e）
- finding：F7 🟡 `host_process_registry.reconcile_stale` 无生产调用方，崩溃残留永活
- executor：executor-roofix-alm01 / sess-executor-roofix-alm01-20261125

## 选型（step#0 留痕）

选 reviewer 修正方向②「启动时 reconcile 一次」：在 `spawn_http_daemon` 临界区内、
registry upsert 之前调 `reconcile_stale(authority_id)` 一次。理由：spawn 是本机
自然重启清理点，一次调用既覆盖「重启清理」又消化长期运行积压，且与 D3 守卫同文件
收敛。方向①「周期清理」（Rust watchdog / Python 常驻循环更重）列为备选；长效运行
永不重启场景的残留清理登记为 open 项交 reviewer 裁决。

复用 `reconcile_stale` 既有签名，`host_process_registry.py` 零改动（step#0 target_file
声明它仅为白名单覆盖）。

## 改动与提交

- commit `f12c95e`，4 文件 +169/-2，git add -f 精确路径，无夹带：
  - `server/daemon_autostart.py`（+18/-1）：spawn_http_daemon 启动清理块（:661 前后）。
  - `server/web_gateway.py`（+5/-2）：:402-403 误导注释更正。
  - `evidence/T-1795744094756-6b7ea004/f3-evidence.md`（+44，新落库）：F7 更正说明。
  - `tests/test_host_process_registry.py`（+104）：2 个新测试。

### step#0 实现（spawn_http_daemon）

```
# ---- 4) 启动清理 + 注册自身进 host 进程注册表（role=daemon）----
try:
    from .host_process_registry import reconcile_stale
    marked = reconcile_stale(authority_id)
    if marked:
        logger.info("spawn_http_daemon: 启动清理 %s 条崩溃残留 active 条目", marked)
except Exception as exc:
    logger.warning("spawn_http_daemon: 启动 reconcile_stale 失败（不阻断）: %s", exc)
```

放在 upsert **之前**：先清残留再注册自身，避免自身 active 条目被卷入。失败不阻断
（注册表只是索引，manifest 仍权威）。

### step#1 注释/证据更正

- `web_gateway.py:402-403`：原「崩溃残留由权威 daemon 的 reconcile_stale 周期清理」
  改为「由 daemon spawn 路径 (daemon_autostart.spawn_http_daemon) 启动时调
  reconcile_stale 标 stale」，并注明 F7 更正。
- F3 commit message（5097239）属不可变历史不改写；在 f3-evidence.md 追加「F7 更正
  说明」：F3 交付时 reconcile_stale 仅测试调用、无生产调用方，不存在周期任务；
  实际调用方=F7 后 spawn 路径启动清理。

### step#2 测试（tests/test_host_process_registry.py）

- `test_reconcile_stale_startup_via_spawn`：不 mock reconcile_stale/register_process，
  隔离生产模块 `callwarden.server.host_process_registry` 到 tmp_path，登记死
  daemon(1001) + 死 webui(1002) + 活 webui(9999 双键匹配)，走完整 spawn 路径，
  断言：死条目被标 stale、活 webui 保持 active、read_all 不再把死进程当活返回。
- `test_reconcile_stale_helper_static_wiring`：inspect 源码确认 spawn 真调
  `reconcile_stale(authority_id)` 且失败分支留痕（防只改注释不改逻辑）。

## 实证

- 新测试：`pytest -q -k reconcile_stale` → 2 passed。
- 单文件：`pytest -q tests/test_host_process_registry.py` → 24 passed（F6 后 22 + 新增 2）。
- 全量回归（7 文件：基线5 + autostart 两文件）→ 89 passed / 10 skipped / 0 failed
  （F6 后 87 + 新增 2；10 skip 全为环境性，与改动无关）。
- py_compile daemon_autostart.py / host_process_registry.py / web_gateway.py 全 OK。
- `pytest -k webui` → 3 passed（F3 集成测试无回归）。

## check items

- step#0 选型留痕 + 启动时 reconcile + 复用既有签名：满足。
- step#1 两处误导注释更正（web_gateway + f3-evidence 留痕）：满足。
- step#2 三点测试（崩溃残留标 stale / webui 不误伤 / 回归零破坏）：满足。

## 风险 / open 项

- 长效运行永不重启的 daemon，若期间产生新残留（无 spawn 触发），仍无周期清理——
  方向①未采纳，登记 open 交 reviewer/adjudicator 裁决是否需 Rust watchdog 周期任务。
- inspect 静态接线断言在未来 helper 改名时需同步。
- 未碰 task.apply/close/supersede、schema、role_prompts；未重启 daemon。
