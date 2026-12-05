# CG-D1Q：Python server 薄客户端统一 CALLWARDEN_DIR —— 交付证据

- 任务：`T-1796435598666-b861d280`（隔离残留修复 D）
- 范围：`server/agent_session.py`、`server/host_process_registry.py`、`server/daemon_config.py`、
  `server/daemon_autostart.py`、`tests/test_home_env_isolation.py`
- 结论：server 薄客户端不再有裸 `expanduser("~")` 落到 `~/.callwarden`；隔离 harness
  只设 `CALLWARDEN_HOME` 时，会话文件、runtime 根、codegraph 兜底库与 daemon 二进制探测全部落在隔离根

---

## 1. 改动

| 位置 | 改动 |
| --- | --- |
| `server/agent_session.py` | `DEFAULT_AGENT_SESSION_FILE` = `<CALLWARDEN_DIR>/agent_session.json` |
| `server/host_process_registry.py` | `_RUNTIME_DIR` = `<CALLWARDEN_DIR>/runtime`（连带 lock 文件与注册表路径） |
| `server/daemon_config.py` | `resolve_codegraph_db_path()` 的模板为空兜底改 `<CALLWARDEN_DIR>/callwarden.db` |
| `server/daemon_autostart.py` | runtime 二进制探测 home 根：`CALLWARDEN_HOME`（trim 非空）> `USERPROFILE` > `HOME` > `expanduser("~")` |

导入身份兼容：server 三个模块用 `try: from ..config import CALLWARDEN_DIR / except ImportError: from config import ...`，
同时支持 `callwarden.server.*`（生产/CLI）与 `server.*`（部分测试）两种身份。

## 2. 测试

新增子进程探针 `tests/test_home_env_isolation.py::test_server_paths_honor_callwarden_home`：
在 import 前注入 `CALLWARDEN_HOME`，一次校验四类落点（`CALLWARDEN_DIR` / 会话文件 / runtime 根 / codegraph 兜底库）。

| 命令 | 结果 |
| --- | --- |
| `pytest tests/test_home_env_isolation.py` | 7 passed（含新探针） |
| `pytest test_host_process_registry + test_cw_agent_session + test_daemon_autostart(+windows) + test_http_autostart_selfheal` | 149 passed / 1 skipped |
| `python -m py_compile`（4 个源文件 + 测试） | exit 0 |

## 3. 数据安全与兼容性

- `CALLWARDEN_HOME` 未设时：四处结果与改动前一致（仍取 `USERPROFILE/HOME`）；
- 未改 daemon RPC、token、mTLS 与 host registry 协议，仅改路径来源；
- 未读写、移动或删除任何 `*.db`。
