# M2-API：query.status 路径观测面实现（CG-D3 前置缺口）

- 卡：`T-1796787491999-45783a50`
- 步骤：step 2 `S-1796787492018-4699cd2c`
- 执行时间：2026-12-09
- 变更文件：`rust_ext/src/daemon/metrics_handlers.rs`（唯一生产代码文件）
- 决策依据：`cgd1p-gov1-decision.md` 相邻缺口 M2-API（当前无 RPC 报告任务库路径）

## 变更内容

### 1. `handle_status`（query.status handler）新增 2 个观测字段

| 字段 | 来源 | 语义 |
| --- | --- | --- |
| `task_db_path` | `config::resolve_authority_task_db_path()` | daemon 当前生效的任务库路径（`CW_DAEMON_TASK_DB` env > 配置声明 > 默认） |
| `toolchain_db_path` | 新增 `observed_toolchain_db_path()` | daemon 当前生效的 toolchain.db 路径 |

- 只读零副作用：不打开任何 SQLite 连接，纯字符串字段，不影响既有 8 字段
  契约与 `codegraph_source` 观测字段（向后兼容追加）。
- 用途：D3 移库前后路径比对、运行时诊断（M3 观察期与 CG-D1 矩阵均消费）。

### 2. 新增私有 helper（3 个）

- `observed_toolchain_db_path()`：配置显式声明的 `toolchain_db_path` 优先，
  回退权威默认 `~/.callwarden/callwarden.db` —— 与
  `DaemonConfig::resolve_toolchain_db_path` 语义对齐（L508-520）。
- `configured_toolchain_db_path()`：读 daemon.json 的 `toolchain_db_path`
  JSON 键（空值/键缺失视为未声明；文件不可读/JSON 非法 fail-soft 回退）。
- `observed_daemon_config_path()` / `observed_bare_config_root()`：复刻
  `config::candidate_config_path` 的 env 推导分支（`CW_DAEMON_CONFIG` >
  `CW_DAEMON_DATA_ROOT`/`CALLWARDEN_HOME` 推导 > 平台默认数据根）。

### 3. 已知观测限制（登记）

进程登记的 `--config` OnceLock 路径（`config::CONFIG_PATH`，模块私有）无法
从本模块读取。生产 daemon 由 `daemon_autostart._start_daemon_windows()` 以
默认路径启动（`~/.callwarden/daemon/daemon.json`），与 helper 推导一致；
以自定义 `--config` 启动时观测面可能偏差 —— 该差异不阻塞本卡验收，
登记为后续观测面增强项。

### 4. 不修改的相邻面

- `get_db_path_for_daemon`（`_mcp_common_handlers.rs`）：回归测试
  `test_does_not_follow_task_db_env` 钉死其「固定返回代码图谱库」语义，
  不复用为任务库观测面。

## 验收核对（check items）

1. ✅ `cargo test --lib metrics_handlers`：17 passed / 0 failed，其中新增
   4 个单测全过：
   - `test_status_includes_db_path_observation_fields`（字段存在性 +
     非空，fail-closed）
   - `test_observed_toolchain_db_path_explicit_declaration_wins`（显式声明优先）
   - `test_observed_toolchain_db_path_falls_back_to_authority_default`（未声明回退默认）
   - `test_observed_toolchain_db_path_unreadable_config_falls_back`（配置非法 fail-soft）
2. ✅ 环境变量操作持 `config::test_env_lock::DAEMON_ENV_LOCK` +
   `SingleEnvGuard`（Drop 恢复原值，panic 也恢复），不污染并行测试。
3. ✅ 不修改 `get_db_path_for_daemon` 与任何既有字段/函数签名。
4. ✅ 首轮 cargo 曾报 249 个 bin 编译错误，重跑后消失（编辑写入与 cargo
   并发读取的瞬态；最终连续 3 次编译/测试全绿），已留痕于此。

## 红线核对

- 未删除任何库/数据行；未改任何配置路径字段（本步只改 Rust 源码，未触
  daemon.json、未重启 daemon）；未执行 `cw refresh --all`；未触碰 EPIC 与
  CG-D1/D2 卡；未吸收无关 untracked 文件。

## 后续

step 3 部署：`cargo build --release` 产出新 exe（同时包含 G-D3-3/3b/4 的
停写拦截与回退埋点），备份旧 exe 后替换并重启，经 `cw status`（query.status
RPC）验证新字段与 daemon.json 一致。
