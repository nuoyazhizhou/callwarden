# CG-D1L：config.py 剩余 USERPROFILE/HOME 硬编码改用 CALLWARDEN_DIR —— 交付证据

- 任务：`T-1796430957222-0cc11b34`
- 关联：CG-D1K（`T-1796428944772-7d63cafc`）证据 §5 登记的相邻缺口
- 范围：`config.py`（`_read_bridge_manifest`、`get_bridge_token`、
  `ParseMode.shadow_diagnostics_path`）、`tests/test_config_home_resolution.py`
- 结论：**已修复**。`config.py` 内不再有绕过 `CALLWARDEN_HOME` 的平台 home 重读点。

---

## 1. 缺陷

Grep `USERPROFILE|HOME` 后，除 `_resolve_user_home()` 自身的解析逻辑（应保留）外，
还有三处运行期直接读平台变量：

```python
home = os.environ.get("USERPROFILE") or os.environ.get("HOME") or ""
path = os.path.join(home, ".callwarden", "bridge.manifest.json")   # _read_bridge_manifest
path = os.path.join(home, ".callwarden", "bridge.token")            # get_bridge_token
return os.path.join(home, ".callwarden", "shadow_diagnostics")      # shadow_diagnostics_path
```

两个问题：

1. 绕过 `CALLWARDEN_HOME`：CG-D1K 已让 `USER_HOME/CALLWARDEN_DIR/DB_PATH` 跟随
   `CALLWARDEN_HOME`，但这三处仍解析到平台 home，隔离 run 会读到生产
   `bridge.manifest.json` / `bridge.token` / 写入生产 diagnostics 目录；
2. home 为空时（Windows 环境被裁剪的子进程）`os.path.join("", ".callwarden", ...)`
   得到相对路径，退化为读/写进程 CWD 下的 `.callwarden/`。

## 2. 修复

三处统一复用模块级 `CALLWARDEN_DIR`（`USER_HOME/.callwarden`，由 CG-D1K 的
`_resolve_user_home()` 按 `CALLWARDEN_HOME > USERPROFILE > HOME >
HOMEDRIVE+HOMEPATH` 解析，且四者全缺失时 import 期 fail-closed）：

| 位置 | 修复后 |
| --- | --- |
| `_read_bridge_manifest` | `os.path.join(CALLWARDEN_DIR, "bridge.manifest.json")` |
| `get_bridge_token` | `os.path.join(CALLWARDEN_DIR, "bridge.token")` |
| `ParseMode.shadow_diagnostics_path` | `os.path.join(CALLWARDEN_DIR, "shadow_diagnostics")` |

- 显式覆盖优先级不变：`CW_BRIDGE_MANIFEST` / `CW_BRIDGE_TOKEN_FILE` 仍最高；
- 引用模块全局（调用时求值），`tests/conftest.py` 的 `CALLWARDEN_DIR`
  monkeypatch 与新测试的覆盖均自然生效；
- 删除「home 为空回退 `expanduser("~")`」与相对路径退化分支。

## 3. 新增测试（追加到 `tests/test_config_home_resolution.py`）

| 用例 | 断言 |
| --- | --- |
| `test_bridge_manifest_uses_callwarden_dir_not_platform_home` | `CALLWARDEN_DIR` 下 manifest 生效；同时在 `USERPROFILE` 下放干扰 manifest，结果仍取 `CALLWARDEN_DIR`（endpoint/token_file 全对） |
| `test_bridge_token_uses_callwarden_dir_not_platform_home` | `CALLWARDEN_DIR/bridge.token` 生效；`USERPROFILE` 下干扰 token 被忽略；返回值 trim |
| `test_shadow_diagnostics_path_uses_callwarden_dir` | shadow 模式下返回 `CALLWARDEN_DIR/shadow_diagnostics` |

## 4. 验证

```text
C:\Python314\python.exe -m pytest tests/test_config_home_resolution.py -q
→ 8 passed（原 5 + 新增 3）

C:\Python314\python.exe -m pytest tests/test_p1_f_kill9_stale_e2e.py \
    tests/test_agent_registry.py tests/test_daemon_autostart.py \
    tests/test_refresh_shared_runtime_task_id.py -q
→ 67 passed, 1 skipped

C:\Python314\python.exe -m py_compile config.py tests/test_config_home_resolution.py
→ exit 0
```

修复后 `config.py` 中 `USERPROFILE/HOME` 的出现仅剩 `_resolve_user_home()`
（解析逻辑本身）与其 docstring。

## 5. 边界

- 不改 Rust / `daemon_autostart` / 部署脚本；
- `rust_ext/src/daemon/http_server.rs::http_manifest_dir()` 仍不读 `CALLWARDEN_HOME`
  （`BOOTSTRAP_CONTRACT.md` 已标注的独立缺口），属 Rust 侧，不在本卡范围；
- 不触发重新部署。
