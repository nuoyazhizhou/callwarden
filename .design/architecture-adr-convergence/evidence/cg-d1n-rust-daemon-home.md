# CG-D1N：Rust daemon 默认路径统一 home 根 —— 交付证据

- 任务：`T-1796433426018-dc78a7d0`（隔离残留修复 A）
- 范围：`rust_ext/src/daemon/{data_root,config,build_journal,resources}.rs`、`rust_ext/src/bin/cw_daemon.rs`
- 结论：daemon 侧四处 home 解析统一为 `CALLWARDEN_HOME`（trim 后非空）> `USERPROFILE` > `HOME`；
  生产（`CALLWARDEN_HOME` 未设）行为不变，隔离 harness 不再触碰生产目录

---

## 1. 改动

| 位置 | 改动 |
| --- | --- |
| `daemon/data_root.rs::user_home()` | 新增 `CALLWARDEN_HOME`（trim 非空）优先分支；空白值回落平台 `USERPROFILE/HOME`。连带 `default_data_root()`（`registry.db`/`stage_toggle.db`/`DaemonConfig.data_root`） |
| `daemon/config.rs::default_codegraph_db_path()` | 改为复用 `user_home_root()`，与任务库/manifest 同源（此前直读 `USERPROFILE/HOME`） |
| `daemon/build_journal.rs::BuildPipelineConfig::config_path()` | daemon.toml 探测复用 `config::user_home_root()` |
| `daemon/resources.rs::ResourceConfig::config_path()` | 同上；`write_resources_section_once` 的 WARN 文案补 `CALLWARDEN_HOME` |
| `bin/cw_daemon.rs` | 五处 `HOME/USERPROFILE` 提示文案统一为 `CALLWARDEN_HOME/USERPROFILE/HOME`（语义不变） |

## 2. 新增/回归测试

| 命令 | 结果 |
| --- | --- |
| `cargo test --lib daemon::data_root::tests` | 6 passed / 0 failed（新增：优先+trim、空白回落） |
| `cargo test --lib daemon::config::tests` | 49 passed / 0 failed（新增：`test_default_codegraph_db_path_prefers_callwarden_home`） |
| `cargo test --lib daemon::resources::tests` | 40 passed / 0 failed（新增：`config_path_prefers_callwarden_home` 同时断言 build 先例） |
| `cargo check --lib --bins` | Finished dev profile，exit 0 |
| `cargo test --lib daemon::` | 2284 passed / 4 failed / 1 ignored（失败项见 §3） |

## 3. 诚实披露：4 处失败为既有缺陷（非本卡引入）

在干净基线树 `C:\git_work\cw-deploy\callwarden`（detached `13ce667`，与本卡改动无关）逐一复现同样失败：

| 测试 | 失败现象 |
| --- | --- |
| `daemon::route_matrix::tests::test_coverage_is_248` | `left: 257, right: 248`（route 表条数与断言不一致） |
| `daemon::route_matrix::tests::test_meta_tools_length` | meta tools 数量断言不一致 |
| `daemon::handlers::graph_model_migration::tests::compare_uses_governance_baseline_and_tolerance` | governance baseline 比较断言失败 |
| `daemon::task_collab::tests::governance::test_task_handoff_stepless_adjudicator_arms_and_step_guard` | handoff 无步骤裁决分支断言失败（基线同样失败） |

本卡未修改上述文件，也未改动 route 表/迁移/handoff 逻辑；按「相邻缺陷不越权修复」原则只登记，不在本卡处理。

## 4. 兼容性

- `CALLWARDEN_HOME` 未设置时：`data_root::user_home()`、`default_codegraph_db_path()`、daemon.toml 探测结果与改动前完全一致；
- 三来源全缺失时：`data_root::user_home()` 仍返回 `None`（fail-closed），`config_path()` 仍返回 `None`（fail-soft）；
- 未改变 `CW_DAEMON_DATA_ROOT` / `CW_DAEMON_CONFIG` 的既有优先级。

## 5. 数据安全

未读写、移动或删除任何 `*.db`；测试全部使用 `tempfile` 临时目录或既有内存夹具。
