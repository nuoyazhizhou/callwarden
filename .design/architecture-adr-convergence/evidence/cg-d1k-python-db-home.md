# CG-D1K：Python `config.py` 的 home 根/DB_PATH 支持 CALLWARDEN_HOME —— 交付证据

- 任务：`T-1796428944772-7d63cafc`
- 关联：CG-D1I（`T-1796427840487-60dd7ab0`）评审登记的相邻 finding
- 范围：`config.py`（`_resolve_user_home`）、`tests/test_config_home_resolution.py`
- 结论：**已修复**。`USER_HOME` / `CALLWARDEN_DIR` / `DB_PATH` 的 home 根
  口径与 Rust daemon、`daemon_autostart`、部署脚本统一为
  `CALLWARDEN_HOME > USERPROFILE > HOME > HOMEDRIVE+HOMEPATH`。

---

## 1. 缺陷

修复前 `_resolve_user_home()` 只读平台主目录变量：

```python
home = os.path.expanduser("~")          # USERPROFILE / HOME
...
for key in ("USERPROFILE", "HOME"):     # 显式兜底
...
drive = os.environ.get("HOMEDRIVE") or ""   # 最后兜底
```

`CALLWARDEN_HOME` 完全不参与。而其它三处已完成同源化：

| 位置 | 已完成 |
| --- | --- |
| `rust_ext/src/daemon/config.rs::default_authority_task_db_path` / `user_home_root` | CG-D1I（`4e11307`） |
| `rust_ext/src/daemon/config.rs::bare_config_root` | CG-D1H（`ba1e15a`） |
| `server/daemon_autostart.py::_daemon_config_json_path` | CG-D1G（`7341654`） |
| `scripts/refresh_shared_runtime.ps1::Get-CallwardenHomeRoot` | CG-D1G（`7341654`） |

影响：隔离 harness / 多实例 run 只设 `CALLWARDEN_HOME` 时，Rust 侧已切到
隔离根，但 Python `config.DB_PATH` 仍解析到生产
`%USERPROFILE%\.callwarden\callwarden.db`，同一 run 内出现两个 home 权威。

## 2. 修复

`_resolve_user_home()` 在读取平台变量之前先检查 `CALLWARDEN_HOME`
（`strip()` 后非空）；非空时经 `expanduser` + `normpath` 直接返回，并保留
「展开后仍以 `~` 开头 → 抛错」的 fail-closed 语义。

- 语义保持：`CALLWARDEN_HOME` 是 **home 根目录**，`CALLWARDEN_DIR` 仍在其下
  拼 `.callwarden`，`DB_PATH` 仍为 `<CALLWARDEN_DIR>/callwarden.db`；
- 空白值视为未设置（与 Rust `callwarden_home_override()`、
  `_daemon_config_json_path` 一致）；
- 四个来源全缺失仍抛 `RuntimeError`，不放宽原有 fail-closed 门禁；
- 错误文案补充 `CALLWARDEN_HOME`，与实际尝试的变量集合一致；
- `expand_tilde()` 基于 import 期 `USER_HOME`，自动跟随本次改动。

## 3. 新增测试

`tests/test_config_home_resolution.py`（5 例）。`USER_HOME` / `DB_PATH` 是
import 期常量，进程内 monkeypatch 环境变量不会重算，故用**子进程探针**
（干净 home 环境 + `from callwarden import config`）验证端到端结果，避免
`importlib.reload` 污染 conftest 的模块级隔离。

| 用例 | 断言 |
| --- | --- |
| `test_db_path_prefers_callwarden_home` | `CALLWARDEN_HOME` 与 `USERPROFILE/HOME` 并存时，`USER_HOME`/`DB_PATH` 取前者 |
| `test_db_path_trims_callwarden_home` | `CALLWARDEN_HOME="  <path>  "` → trim 后生效 |
| `test_blank_callwarden_home_falls_back_to_platform_home` | `CALLWARDEN_HOME="   "` → 回落 `USERPROFILE/HOME` |
| `test_missing_all_home_env_fails_closed`（win32） | 四来源全缺失 → 非零退出 + `无法确定用户主目录` |
| `test_abnormal_callwarden_home_fails_closed`（win32） | `CALLWARDEN_HOME="~"` 无法展开 → 非零退出 + `CALLWARDEN_HOME 取值异常` |

每个探针同时断言三个常量的派生关系：
`CALLWARDEN_DIR == USER_HOME/.callwarden`、`DB_PATH == CALLWARDEN_DIR/callwarden.db`。

## 4. 验证

```text
C:\Python314\python.exe -m pytest tests/test_config_home_resolution.py -q
→ 5 passed

C:\Python314\python.exe -m pytest tests/test_agent_registry.py \
    tests/test_daemon_autostart.py tests/test_refresh_shared_runtime_task_id.py -q
→ 53 passed, 1 skipped

C:\Python314\python.exe -m py_compile config.py tests/test_config_home_resolution.py
→ exit 0
```

既有 `tests/test_daemon_autostart.py::TestDaemonConfigPath`（CG-D1G）继续通过，
说明 Python 侧配置根与部署脚本的 `CALLWARDEN_HOME` 口径一致。

## 5. 边界

- 不改 `config.py` 中另外三处直接读 `USERPROFILE/HOME` 的消费点
  （`_read_bridge_manifest`、`get_bridge_token`、shadow diagnostics 路径）：
  它们不派生 `DB_PATH`，且 bridge manifest/token 属于 WSL 客户端跨 authority
  定位语义，改动需独立评估，本次不扩 scope；
- 不改 Rust / `daemon_autostart` / 部署脚本（已完成）；
- `rust_ext/src/daemon/http_manifest_dir()` 仍不读 `CALLWARDEN_HOME`
  （`BOOTSTRAP_CONTRACT.md` 已标注的既有独立缺口），不在本任务范围；
- 不触发重新部署（运行时仍是 `0bf23e0` 构建，本次为 Python 侧源码修复）。
