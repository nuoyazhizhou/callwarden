# Evidence Manifest · T-1795331166364-09564dc0（C-07 cw workspace migrate 子命令）

> 用途：contract-bootstrap 治理证据清单（bootstrap 专用，不含 verdict）。
> 实现证据锚点：提交 `dc6d060aa069a4849f61af5d0ce7cd76f11dde2b`（feat(ws-identity): 仓库级 workspace 身份派生与存量迁移 REQ-01..04）中 `cli/main.py` 部分（+86 行）。
> 说明：dc6d060 横跨多卡（C-01..C-08），本卡仅取其中 cli/main.py 新增的 cmd_workspace_migrate 部分。

## 1. diff 摘要（dc6d060 · cli/main.py，+86 行）

三处新增：

1. `cmd_workspace_migrate(args, db) -> bool`（dc6d060 时位于 cli/main.py:8839 起，当前 HEAD 位于 cli/main.py:8917）：
   - root 收集：`db.list_workspaces()` 全量 `root_path`/`host_real_root` + `--root` 追加项，normcase/normpath 去重；
   - 逐 root 调 `server.daemon_client._workspace_snapshot_metadata(root)` 本地解析 `git_remote_url` / `git_main_root`，解析失败按空字符串上送（daemon 侧三级派生 fail-open）；
   - 经 `route_rpc("workspace.migrate", {"entries": entries, "dry_run": dry_run}, "PROTECTED_MUTATION")` 调 daemon RPC，CLI 不做任何本地写库/回退；
   - `--json` 打印原始 JSON 报告；默认打印对账表：scanned / identity groups / merged rows / pl06 cleaned / rewired <table> / grant conflict / backup，dry-run 加 `[dry-run]` 前缀；
   - 无 root 时打印 `No workspace roots to migrate.` 并返回 True。
2. `migrate` 子解析器挂到现有 `cw workspace` 命令组（`_handle_workspace` 内，dc6d060 时 :8961，当前 HEAD :9039）：参数 `--dry-run`（预览不写）、`--root`（可重复追加）、`--json`（原始报告）。
3. 路由接线：`if opts.action == "migrate": return cmd_workspace_migrate(opts, db)`（当前 HEAD :9070-9071）。

## 2. 功能点核对（AC → 实现证据）

| AC | 实现证据 | 位置（当前 HEAD cli/main.py） |
|---|---|---|
| AC-1 子命令挂载 + --dry-run | `migrate_p = sub.add_parser("migrate", ...)` 挂在 `_handle_workspace` 的 subparsers；`opts.action == "migrate"` 路由到 `cmd_workspace_migrate`；`dry_run = bool(getattr(args, "dry_run", False))` 仅作 RPC 入参、CLI 本地无写入 | :9039-9046, :9070-9071；函数 :8917 起 |
| AC-2 对账表 + exit 0 | root 来源 `db.list_workspaces()`（= workspace.list 同源 root_path）+ `--root`；`_workspace_snapshot_metadata` 解析 remote/main_root；`route_rpc("workspace.migrate", ...)`；打印 scanned/groups/merged_rows/pl06_cleaned/rewired/grant_conflicts/backup_path；函数 `return True` → exit 0 | :8917-9003 |
| AC-3 fail-closed | 函数体无任何本地 SQLite 写路径；daemon 不可用/RPC 报错时 `route_rpc` 直接抛出，由上层统一非 0 退出（docstring 明示「禁止本地写库…CLI 不做任何本地回退」） | :8917-8929（docstring）, :8964-8968 |
| AC-4 help 文案 | 子命令 docstring 首句「一次性迁移：把按 checkout 派生的历史 workspace 身份收敛为仓库级身份。」；argparse help 为英文「Migrate legacy checkout-scoped workspace identities to repo-level identity」；幂等/备份语义由 daemon 侧迁移实现保证（dc6d060 中 workspace_migration.rs 4 项单测：幂等、dry-run 无副作用、备份文件存在） | :8918（docstring）, :9039-9041；.design/ws-identity/evidence/AC-04.md |

## 3. 关联证据（同提交、他卡范围，仅作背景）

- `rust_ext/src/daemon/workspace_migration.rs`（+1103）：迁移实现与 4 项单测（merge/rewire、幂等、dry-run 无副作用、备份）。
- `rust_ext/src/daemon/workspace.rs`（+660 内 migrate 薄壳 + handler 6 用例）、`dispatch.rs`（+13 路由）。
- `server/daemon_client.py`（+155）：`_workspace_snapshot_metadata` 与三级身份派生。
- 证据文件：`.design/ws-identity/evidence/AC-01..05.md`（其中 AC-04 覆盖迁移 task-DB 侧 rewire/append-only/幂等/dry-run/备份）。

## 4. 范围声明

- 本 manifest 仅记录实现证据，供 contract-bootstrap 建立治理合同使用；评审与 verdict 由后续独立 reviewer 出具。
- 卡面 step#0 File 记 `server/cli/main.py`，实际实现路径 `cli/main.py`（dc6d060 提交时即此路径），已在合同 risks 中注明。
