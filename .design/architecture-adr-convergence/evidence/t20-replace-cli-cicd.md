# 任务 20.5：替换 cli/ 与 cicd/ 调用点

> Task: T-1796110768178-3a8e23cc / Step: S-1796110768207-3c3ed61c
> 日期：2026-12-06
> 依据：tasks.md 20.5（`cli/main.py` stats 输出改用 Python 格式化、`cicd/artifact_e2e.py` 改为检查扩展不存在）；pyo3-callsite-inventory.md §3/§4.3

## 1. 变更清单

| 文件 | 变更 | 对应清单条目 |
| --- | --- | --- |
| cli/main.py | `_handle_stats`（L9315）删除 Rust 短路：`from callwarden_core import stats_command_run_py` try/except 与 fail-soft 降级分支整体移除，直接走 Python `json.dumps(stats, indent=2, ensure_ascii=False)` 输出；docstring 更新为 20.5 语义 | §3 cli 2 处中的 stats 1 处（D 组 cli_stats_rust） |
| cicd/artifact_e2e.py | 新增 wheel 内容检查步骤 `wheel_no_ext`（构建后用 zipfile 扫描 wheel 条目，存在 `callwarden_core*.pyd/.so` 即 fail-closed）；模块 docstring 流程与 honesty 声明同步更新（20.7 移除扩展构建后此门禁转绿） | §4.3 cicd/artifact_e2e.py（原仅文本提及，按任务卡补「检查扩展不存在」） |

## 2. 边界说明

- cli/main.py 另一处 callwarden_core 引用（L11280 `build_graph_from_c_files`，`cw graph`）属任务 **19.5** 范围（串行于 20.5），本步不触碰。
- `wheel_no_ext` 门禁当前预期为红（工作树仍存在 callwarden_core.pyd，wheel 会打入扩展，至 20.7 移除扩展构建后转绿）；这是 fail-closed 语义：扩展仍在构建链上时，交付门禁不应放行。
- `test_phase5_1c_stats_diff.py` 为测试文件内联的 Rust-vs-Python stats 对拍（不引用 cli/main.py 的 `_handle_stats`，Rust 侧仍可导入），本步不破坏；该文件属 20.8 迁移清单（随 Rust 短路移除而删除/改写）。

## 3. 验证结果

- **py_compile**：cli/main.py、cicd/artifact_e2e.py 全部通过（exit 0）；artifact_e2e AST 解析 OK，含 `zipfile` import 与 `wheel_no_ext` 步骤。
- **冒烟**：`python cw.py stats` 正常输出 JSON 统计（symbol_count=940551 等，Python json.dumps 格式），exit 0。
- **测试**（t205_pytest.txt）：
  - PASS：tests/test_phase5_1c_stats_diff.py（5 例，内联 Rust-vs-Python 对拍）、tests/test_cli_062_http_rpc.py（全部通过）。
- **未运行全量 artifact_e2e**（需 wheel 构建 + venv + 隔离 daemon + MCP wire，属发布门禁场景）；`wheel_no_ext` 逻辑经 AST 与代码审阅验证，转绿条件依赖 20.7。

## 4. 后续

- 19.5（串行于 20.5）：处置 `cw graph`（cli/main.py L11280 `build_graph_from_c_files`；无使用记录则下线）。
- 20.6：删除 Python 本地直连模式与 db/ 生产路径（含 server/ 残余 db/ 延迟 import 清零）。
- 20.7：移除 cdylib/pyo3/numpy 与扩展部署步骤（`wheel_no_ext` 转绿）。
- 20.8：迁移 callwarden_core 测试（含 test_phase5_1c_stats_diff.py、test_phase4_1_daemon_protocol_diff.py、snapshot/srv_012 预期失败项）。

## 5. 证据文件

- t205_pytest.txt：stats 差分 + cli_062 测试输出（全绿）
