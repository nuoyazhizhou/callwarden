# R2 复评证据 — migrate-reviewer-r2-resume

- 任务：T-1795331166364-09564dc0「server/cli/main.py:cmd_workspace_migrate 新建 cw workspace migrate 子命令」
- 整改 commit：a72624c（fix(cli): workspace migrate help 补三要素文案+对账表标签订正）
- remediation step：S-c8b006061e9dcaeac20d9a68（#1 fix_defect）
- reviewer：agent_id=migrate-reviewer-r2 / instance=migrate-reviewer-r2-resume / model=hunyuan-hy / role=reviewer
- 复评时间：2026-12-01（lease L-5316616a0e78bb8d，fencing_counter=5）

## 1. diff 复核（git show a72624c，逐 hunk）

- cli/main.py:8929 / 8957：`_workspace_snapshot_metadata` → 公有名 `workspace_snapshot_metadata` 导入与调用，与整改说明一致。
- cli/main.py:8977-8978：对账表 `'identity groups'` 单行改为 `total groups`（report.get('total_groups')）+ `merged groups`（report.get('groups')）两行，列对齐与其他行一致。
- cli/main.py:9042-9049：migrate add_parser help 补三要素文案；--dry-run help 补 "(dry-run skips the backup)"。
- server/daemon_client.py:369：新增公有别名 `workspace_snapshot_metadata = _workspace_snapshot_metadata`，私有名保留供内部与既有测试。

## 2. help 实测

- `python cw.py workspace --help`：migrate 条目显示 "One-shot migration: merge legacy checkout-scoped workspace identities into repo-level identity. Idempotent (safe to re-run); auto-backup before migration."
- `python cw.py workspace migrate --help`：子命令级同文案；--dry-run 显示 "Preview the migration report without writing (dry-run skips the backup)"。
- 三要素（一次性迁移 / 幂等可重跑 / 迁移前自动备份）语义正确，MIG-R1-001 关闭。

## 3. 字段来源核验

- `total_groups`：rust_ext/src/daemon/workspace_migration.rs:65 `pub total_groups: usize`、:85 to_json 输出 `"total_groups": self.total_groups`，CLI `report.get('total_groups', 0)` 键名匹配。
- `groups`（merged groups）：Rust MigrationReport 既有字段，R1 时已在用。

## 4. 私有导入核验

- grep 全仓：cli/main.py 已无 `_workspace_snapshot_metadata` 引用；私有名仅剩 server/daemon_client.py 内部（:429/:603/:1424/:1428/:3290/:3314）与 tests/ 既有引用，属预期保留。MIG-R1-004 关闭。

## 5. 回归测试

- pytest tests/test_workspace_identity.py tests/test_cli_072_http_rpc.py tests/test_worktree_identity_e2e.py tests/test_workspace_write_rpc_http.py tests/test_workspace_rpc_http.py tests/test_snapshot_identity_roundtrip.py -q
- 结果：70 passed，0 failed（退出码 0）。

## 6. 结论

R1 findings 全部核销（1 blocker + 2 nit），R2 无新增 🔴/🟡。overall=pass。

## 未覆盖路径（如实披露）

- 真实迁移（非 dry-run）写库路径由 daemon RPC 侧既有单测覆盖，本轮未做端到端人工迁移演练。
- a72624c 之后 HEAD 又前进（b1576ec、7f36ecb），本次复核基于 a72624c hunks + 当前工作树文件状态（均包含整改内容），未审 7f36ecb 的内容（非本任务范围）。
