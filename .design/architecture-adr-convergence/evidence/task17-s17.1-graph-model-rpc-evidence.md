# 任务 17.1 交付证据：daemon 图模型 RPC 薄适配层

- 任务：T-1796110548799-26828ea0（[ADR-S3] 阶段 3：RPC、CLI、MCP 适配与文档）
- 步骤：S-1796110548834-2898ebe4（17.1 实现 daemon RPC 处理器）
- 提交：8de3f15e09ba697cea62c251c6056f85d4ac5fd1
- 日期：2026-12-04
- 需求：Req 1.5、5.3、5.7；设计：design §5 组件 1/2、§8.1 阶段 3

## 交付物

- `rust_ext/src/daemon/handlers/graph_model.rs`（新增，白名单内，667 行含测试）
- `rust_ext/src/daemon/handlers/mod.rs`（新增，模块声明）
- `rust_ext/src/daemon/mod.rs`（+3，`pub mod handlers;`）
- `rust_ext/src/daemon/dispatch.rs`（+19，路由 9 个方法 + Protected_Mutation 4 个写方法）

## RPC 清单（`graph_model.*`）

| 方法 | 类型 | 委托服务 |
| --- | --- | --- |
| `graph_model.repo.identify` | 只读 | `identity::git_probe::identify_repo`（先 `canonicalize_root`，Req 5.3） |
| `graph_model.repo.list` | 只读 | governance `repos` 查询（可按 `data_class` 过滤） |
| `graph_model.workspace.register` | 写 | `identity::register_workspace::register_workspace`（幂等 upsert） |
| `graph_model.workspace.resolve` | 只读 | `governance_store::resolve::resolve_workspace` |
| `graph_model.workspace.list` | 只读 | governance `workspaces` 查询 |
| `graph_model.project.create` | 写 | `identity::project_store::create_project`（按 name 幂等） |
| `graph_model.project.list` | 只读 | governance `projects` 查询 |
| `graph_model.snapshot.build` | 写 | `graph_store::snapshot_git::build_snapshot` |
| `graph_model.snapshot.refresh_overlay` | 写 | `graph_store::overlay::refresh_overlay` |

## 设计要点

1. **薄适配**：模块内无路径规范化/去重/忽略规则算法，全部委托既有服务；
   只做参数校验（`req_str`/`req_i64`/`opt_i64`）、错误码透传与 JSON 组装。
2. **路径来源**：governance = `DaemonConfig::default().resolve_task_db_path()`
   （阶段 2 后即治理库权威路径，`CW_DAEMON_TASK_DB` 可覆盖）；graph =
   `CW_DAEMON_GRAPH_DB`，缺省 `<data_root>/graph.db`。
3. **不变量（design §1）**：治理方法不因图谱库缺失而失败；`snapshot.*` 在图谱库
   不可用时返回 `E_GRAPH_DB_UNAVAILABLE`。只读方法不创建图库，写方法才
   `BlobStore::open_with_schema` 初始化 schema。
4. **Protected_Mutation（Req 14.6）**：`workspace.register` / `project.create` /
   `snapshot.build` / `snapshot.refresh_overlay` 已登记，经唯一串行化点执行。
5. **owner 隔离（Req 5.1）**：`dispatch_rpc(method, params, peer.uid, peer.owner_key())`
   传入 owner，注册走 `EligibilityPolicy::from_env(data_root)` 资格策略。
6. **响应形状**均显式字段化（无 `{:?}` 泄漏），客户端可直接格式化；
   workspace 解析状态映射为 `live`/`alias_resolved`/`tombstoned`/`missing`。

## 白名单外披露

- `handlers/mod.rs` 为 Rust 模块声明必需；`daemon/mod.rs` 一行 `pub mod handlers;`
  为编译接线；`dispatch.rs` 为 RPC 路由唯一入口与 Protected_Mutation 唯一清单。
  三者均属「新模块接线」，与 16.1/16.2 `migration/mod.rs` 先例一致。

## 验收

- `cargo test -p callwarden-core --lib --no-default-features --features sqlite-bundled handlers::graph_model`
  → 7/7 passed（2704 filtered out）；
- `… protected` → 3/3 passed（Protected_Mutation 清单无回归）；
- `rustfmt` 通过（handlers/graph_model.rs、handlers/mod.rs）；
- 提交仅 4 文件、纯新增 694 行（`git diff --cached --numstat` 核验；提交前已把
  dispatch.rs 中并发会话遗留的 fmt 噪声还原，确保只含本 step 的 19 行新增）。

## 测试覆盖（7 例）

方法集合完整性 + 未知方法稳定错误码、plain repo 身份识别（含 `identity_key`
= canonical root）、相对/空路径 fail-closed、workspace 注册幂等 + 解析 + 列表闭环、
project 创建幂等 + 空名拒绝 + 列表、图谱库缺失时两个 snapshot 方法
`E_GRAPH_DB_UNAVAILABLE`、repo 列表按 `data_class` 过滤。
