# 任务 17 Reviewer 独立复审记录

- 任务：T-1796110548799-26828ea0（[ADR-S3] 阶段 3：RPC、CLI、MCP 适配与文档）
- Reviewer 身份：reviewer-adr-s3 / reviewer-adr-s3-inst1 / reviewer-adr-s3-20261203
- 日期：2026-12-04
- 复审方式：只读；复核提交内容 + 独立复跑测试（未修改任何实现、证据或任务状态）
- 合同：TC-T-1796110548799-26828ea0 / rev 1 / sha256:76eee510…46f513
- 角色合同：rcr-T-1796110548799-26828ea0-reviewer-r1 / rev 1 / sha256:3e8debc9…ef34f0b
- snapshot：efd47e492d7dd543；view manifest：sha256:92059502012ec6…f48709

## 提交核查

| 提交 | 对应 step | 文件 | 变更 | 结论 |
| --- | --- | --- | --- | --- |
| 8de3f15 | 17.1 | handlers/graph_model.rs（新增）+ handlers/mod.rs + daemon/mod.rs + dispatch.rs | +694 | 白名单 + 已披露接线 |
| 9d9560d | 17.2 | cli/graph_model_commands.py（新增）+ cli/main.py | +211 / -1 | 白名单 |
| 8b269b4 | 17.3 | tools_graph_model.py（新增）等 10 文件 | +323 / -45 | 白名单 + 已披露接线 |
| 6afedf4 | 17.4 | cli_reference.md / mcp_tools.md / architecture.md | +358 / -16 | 白名单 |
| 14ba670 | 17.5 | tests/convergence/test_graph_model_adapters.py（新增） | +307 | 白名单 |

## Verdict（blind_first_pass，overall=pass，findings=[]）

| step | verdict_id | findings |
| --- | --- | --- |
| S-1796110548834-2898ebe4（17.1） | V-1ce3d4a620fca64b2ce09459 | [] |
| S-1796110548834-28a37014（17.2） | V-ecea9e5c84c3ddd3faec82c8 | [] |
| S-1796110548835-28a61e68（17.3） | V-56ec72f6c9d1c73911f1a4ea | [] |
| S-1796110548835-28ac20b0（17.4） | V-b9ea86dbdd96977a15cefb9e | [] |
| S-1796110548835-28ae6780（17.5） | V-e05034da28fed57dd0cf347b | [] |

## 复审要点

- **17.1**：`GRAPH_MODEL_METHODS` 9 方法与 tasks.md/design §5 一致；`dispatch_rpc` 只做参数
  校验与错误码透传，路径规范化统一走 `canonicalize_root`（Req 5.3 客户端不做规范化）；
  治理方法不因图谱库缺失失败、`snapshot.*` 在图库不可用时 `E_GRAPH_DB_UNAVAILABLE`
  （fail-closed，无静默降级）；4 个写方法已登记 `PROTECTED_MUTATION`；owner 经
  `PeerCredential` 传入且 `EligibilityPolicy::from_env` 生效（Req 5.1）。
- **17.2**：`_collect` 仅 argparse → `(method, params)`，`_format` 仅展示；无 SQLite/无本地
  路径解析；daemon 不可用直接 `DaemonUnavailableError` 上抛，不降级；9 命令与 RPC 一一对应，
  读写 OP 与 daemon 清单一致。
- **17.3**：9 个 `graph_model_*` 工具全部 `_route("graph_model.*", params, op)` 纯透传；
  路由矩阵 `verify_route_matrix.py` 三向一致（KNOWN_DRIFT=0），`tool_migration_matrix.json`
  与 `route_matrix.rs` mirror 均为 257；分类/CLI 映射门禁通过。
- **17.4**：`docs/cli_reference.md` 9 子命令四段式齐全（用法/参数/退出码/示例）；
  `docs/mcp_tools.md` 计数 244→257 与 `rust_native 214 + task_rpc 43` 事实源一致，
  生成块由脚本写回、无手改；`docs/architecture.md` 新增章节含 9 RPC 表、不变量、
  切换与回退（Req 15.8/15.9）。
- **17.5**：`TestClientPurity` 用 AST 解析 import 白名单并禁 `resolve()`/`realpath(`/
  `canonicalize`/`git rev-parse`（与 17.1/17.2 的薄适配边界互为印证）；
  `test_rpc_method_set_matches_client_surface` 锁定 CLI 集合 == MCP 集合 == daemon 9 方法集合。

## 独立复跑

- `python -m pytest tests/convergence/test_graph_model_adapters.py tests/test_category_source.py
  tests/test_route_matrix_generation.py tests/test_cli_reference_sections.py -q` → 69 passed；
- `python scripts/verify_route_matrix.py` → 三向一致、KNOWN_DRIFT=0；
- `cargo test -p callwarden-core --lib --no-default-features --features sqlite-bundled handlers::graph_model`
  → 7/7 passed（2704 filtered out）。

## 非阻断观察（不构成 finding）

1. **白名单外接线**：17.1/17.3 在 target_file 之外修改了模块声明、dispatch 路由、MCP/CLI 注册、
   路由矩阵生成器与生成物、审计测试计数。这些是既有硬门禁（`verify_route_matrix.py`、
   `tests/test_category_source.py`）的必需接线，已在各 step result 与证据文件逐项披露，
   与 16.1/16.2 `migration/mod.rs` 先例同构，不构成越界业务实现。
2. **17.3 证据文件 step-id 笔误**：`task17-s17.3-mcp-adapter-evidence.md` 头部写作
   `S-1796110548834-29026b57`，该 ID 在 `task_steps` 中不存在；正确 step 为
   `S-1796110548835-28a61e68`（task.report 与本次 verdict 使用的均为正确 ID）。
   证据文件已随提交固化为证据哈希输入，事后修改会破坏 provenance 绑定，故仅登记不修改；
   建议后续文档修订中统一（不影响 17.3 交付物、实现与验收结论）。
3. **并发工作树噪声**：提交前已按逐路径白名单 capture，还原了其他会话遗留的 rustfmt
   噪声与预暂存的 `docs/handoff-2026-12-03.md`，五次提交均只含本任务白名单文件。
