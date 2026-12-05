# CG-D1R：daemon handlers home 解析去重并 trim —— 交付证据

- 任务：`T-1796436177899-955b5fb8`（隔离残留修复 E）
- 范围：12 个 `rust_ext/src/daemon/*_handlers.rs` 的 `default_callwarden_dir()`
- 结论：12 份重复实现统一委托 `crate::daemon::config::user_home_root()`，
  修复空白 `CALLWARDEN_HOME` 会拼出 `"  /.callwarden"` 相对路径的问题

---

## 1. 改动

| 文件 | 改动 |
| --- | --- |
| `cli_admin_handlers.rs`、`daemon_client_handlers.rs`、`daemon_protocol_handlers.rs`、`daemon_server_handlers.rs`、`durable_staging_handlers.rs`、`health_check_handlers.rs`、`metrics_handlers.rs`、`query_budget_handlers.rs`、`replicator_handlers.rs` | `default_callwarden_dir()` 的 7 行 env 链改为 `crate::daemon::config::user_home_root().unwrap_or_default().join(".callwarden")` |
| `schema_migrator_handlers.rs`、`snapshot_gc_handlers.rs`、`staging_log_handlers.rs` | 同上（这 3 处原用 `\|value\|` 变量名变体） |

- `default_db_path()` 全部经由 `default_callwarden_dir()`，无需单独修改，自动获得 trim 语义；
- 使用绝对路径 `crate::daemon::config::...`（部分 handler 位于 `daemon::handlers::*` 子模块，`super::config` 不可达）；
- 统一后优先级：`CALLWARDEN_HOME`（`trim()` 后非空）> `USERPROFILE` > `HOME`，三来源全缺失时仍返回 `.callwarden`（相对路径），与改动前一致。

## 2. 暂存策略（他人漂移隔离）

工作树中 4 个文件（`daemon_client_handlers`、`metrics_handlers`、`query_budget_handlers`、`replicator_handlers`）
以及后 3 个变体文件存在**与本卡无关的未提交漂移**。为避免吸入他人改动：

- 对无漂移的 5 个文件直接 `git add`；
- 对有漂移的文件，使用 `git show HEAD:<path>` 重建内容 → 仅替换目标块 → `git hash-object -w` →
  `git update-index --cacheinfo` 写入索引，**工作树中的他人漂移保持原样**。

结果：`git diff --cached --stat` 恰好 12 个文件、每个 10 行（+3/-7）。

## 3. 验证

| 命令 | 结果 |
| --- | --- |
| `cargo check --lib` | Finished dev profile，exit 0 |
| `cargo test --lib daemon::` | **2284 passed / 4 failed / 1 ignored**，4 处失败与 CG-D1N 记录的既有缺陷完全一致（`route_matrix` 两项、`graph_model_migration`、`task_collab` stepless handoff），本卡未新增失败 |
| `git diff --cached --stat` | 12 files, 36 insertions, 84 deletions |

## 4. 兼容性

- `CALLWARDEN_HOME` 未设：行为与改动前一致；
- 空白 `CALLWARDEN_HOME`：由「拼出相对路径 `"  /.callwarden"`」修正为按平台主目录解析；
- 未改 RPC 方法、参数、返回结构与 ACL 判定。
