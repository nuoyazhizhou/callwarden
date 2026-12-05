# CG-D1P：Python 消费方统一 CALLWARDEN_DIR / CALLWARDEN_HOME —— 交付证据

- 任务：`T-1796433437134-73049e50`（隔离残留修复 C）
- 范围：`db/db_audit_chain.py`、`db/db_task_gate.py`、`journal_store.py`、
  `experiments/blind_review_protocol.py`、`cli/main.py`、`cli/agent_registry.py`、
  `release/pyinstaller/entry_cw_agent.py`、3 个既有测试 + 1 个新回归测试
- 结论：Python 侧不再有裸 `expanduser("~")` 落到 `~/.callwarden`；隔离 harness 只设
  `CALLWARDEN_HOME` 时全部落在隔离根

---

## 1. 改动

| 位置 | 改动 |
| --- | --- |
| `db/db_audit_chain.py` | `_AUDIT_KEY_FILE` 常量改为 `_audit_key_file()` 函数，路径 = `<config.CALLWARDEN_DIR>/audit.key`（延迟导入，测试可 monkeypatch） |
| `db/db_task_gate.py` | `_stage_toggle_store_path()` 默认值改 `<config.CALLWARDEN_DIR>/daemon_config.db` |
| `journal_store.py` | `default_db_path()` 默认值改 `<config.CALLWARDEN_DIR>/run-journal.db`（`CW_RUN_JOURNAL_DB` 覆盖仍在最高优先级） |
| `experiments/blind_review_protocol.py` | 新增 `_callwarden_dir()`：`CALLWARDEN_HOME`（trim 非空）> `expanduser("~")`；`_default_config_path()` 改用它 |
| `cli/main.py` | `_agent_pid_file`/`_agent_log_file`/`_jsonl_path` 改 `<config.CALLWARDEN_DIR>`；`write_evidence_bundle(reviewer_home=...)` 改 `config.USER_HOME`（该参数语义是 home 根，内部再拼 `.callwarden/experiments`） |
| `cli/agent_registry.py` | overlay 默认路径改 `<config.CALLWARDEN_DIR>/agent_registry.json`；兼容 tests 以顶层 `cli.*` 导入（`try: from ..config / except ImportError: from config`） |
| `release/pyinstaller/entry_cw_agent.py` | pid/log 改 `callwarden.config.CALLWARDEN_DIR`（函数内延迟导入，保持 entry 轻量） |

## 2. 语义选择（关键）

- **db / journal / cli / entry 跟随 `config.CALLWARDEN_DIR`（import 期常量）**：与 CG-D1K/D1L 已确立的
  「config 常量在 import 期解析」一致；生产进程启动时 `CALLWARDEN_HOME` 已生效，行为正确。
- **experiments 用调用期 env 读取**：该模块同时以 `experiments.*` 与 `callwarden.experiments.*` 两种身份
  被导入（tests 与 cli/main.py），相对导入会在其中一种身份下失败，故内联解析并保持双身份可用。
- 未改动 `db/db_external.py`（`.m2`/`.cargo`/`.nuget`/`.gradle` 属用户工具链缓存）与 `install.py`
  的 semgrep 缓存——它们不应跟随 `CALLWARDEN_HOME`。

## 3. 测试

新增 `tests/test_home_env_isolation.py`（5 例）：审计密钥路径、stage toggle 存储、agent pid/log、
盲评实验目录（`CALLWARDEN_HOME` 优先 + trim + 空白回落）。

既有测试按新语义同步（非放水，均记录原因）：

| 测试 | 调整原因 |
| --- | --- |
| `tests/test_cli_journal.py::test_env_override_default_path` | 原断言硬编码 `.callwarden` 后缀；现断言 `config.CALLWARDEN_DIR` 落点 |
| `tests/test_audit_key_rotation.py::test_get_active_signing_key_falls_back_to_hash_only` | `_AUDIT_KEY_FILE` 常量改为 `_audit_key_file()` |
| `tests/test_blind_review_experiment_integration.py::_prepare_batch` | 除 `HOME/USERPROFILE` 外，同步隔离 `config.CALLWARDEN_DIR`（CLI 已改为 import 期常量） |

结果：

| 命令 | 结果 |
| --- | --- |
| `pytest tests/test_home_env_isolation.py + 审计/网关/journal/registry 6 文件` | 156 passed |
| `pytest tests/test_cli_005_http_rpc.py + cw_agent/agent/blind 6 文件 + 新回归` | 207 passed |
| `python -m py_compile`（7 个改动源文件） | exit 0 |

## 4. 数据安全

未读写、移动或删除任何 `*.db`；测试均在 `tmp_path` 与 conftest 隔离目录内运行。
