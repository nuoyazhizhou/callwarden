# 14.1 register_workspace.rs 证据（T-1796110275038-6920d428 / step#0 S-1796110275056-6a307be8）

## 交付物

- `rust_ext/src/daemon/identity/register_workspace.rs`（新增，step 白名单）：
  `register_workspace(conn, args, policy)` — design §6.4 程序落库：
  - Req 5.3/5.4：canonicalize → 资格/容器判定（`decide_registration`）→ 事务内
    upsert `repos`（owner_key+identity_key 唯一键，记录 kind/origin_key/hash_algo/data_class）
  - Req 5.6/10.1：`workspaces` 插入 active 视图（canonical_root/scope_prefix/git_dir/
    head_ref/workspace_instance_id/kind），`(canonical_root, scope_prefix)` 幂等键
  - Req 10.2：instance id 沿用三级公式（remote → 主仓 root → 自身路径），**占用即跳级**；
    全部撞唯一约束时 INSERT 以 `E_WORKSPACE_REGISTER_FAILED` fail-closed
  - Req 10.9：容器拒绝（候选 plain root 内含同 owner 已登记 repo → `E_WORKSPACE_CONTAINS_REPOS`，
    表不变）；active 视图唯一性由 partial UNIQUE 索引兜底
  - Req 5.5/17.11：`data_class` 由 `classify_repo_data_class`（`testcode` 段 → external）
  - 幂等三分支：有 instance id 只刷新 display_root/is_active/last_active_at；NULL 补齐；无则插入
- `rust_ext/src/daemon/identity/mod.rs`（模块接线，白名单外已披露）

## 设计决策披露（模块文档头部）

1. 主仓 root 内部派生 = git common dir 父目录（与客户端 `_workspace_snapshot_metadata`
   的 `git_main_root` 约定字节一致，普通仓即自身）
2. 不写 `workspace_aliases`（迁移专用表，legacy_source CHECK 只认迁移来源）
3. `ViewKind::Plain` 入库为 `checkout`（plain 根 toplevel=自身 → §6.4 程序按 checkout
   落表；repo 种类由 `repos.kind='plain'` 区分）
4. `pick_instance_id` 按公式文档本地重建候选（`normalize_remote_url` 不幂等，已归一化
   origin_key 不能回传 `compute_workspace_instance_id`）；字节兼容由
   `registers_git_checkout` 与该函数交叉断言钉住
5. `load_registered_repos` 以 `MIN(canonical_root)` 近似 toplevel（主仓视图最短、最保守），
   空串语义由 decide 侧 `is_under` 空串防护处理
6. `EligibilityPolicy` 由调用方注入（生产 `from_env`；测试注入空 temp_dirs 防 tempdir 被拒）

## 验收

```
cargo test -p callwarden-core --lib identity::register_workspace
→ running 10 tests
→ test result: ok. 10 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out
```

10 测试覆盖：git checkout 登记（含 instance id 与 `compute_workspace_instance_id`
交叉断言）、重复注册幂等、主仓/worktree 共享 repo 各得视图、子目录 scoped_view、
plain 根登记 plain repo、容器拒绝（先注册 inner 再注册外层 outer →
`E_WORKSPACE_CONTAINS_REPOS` 且表不变）、同 remote 双 clone id 互异、
testcode 根标 external、缺 schema fail-closed、数据根内 root 拒绝。

## 提交

见 commit ledger `T-1796110275038-6920d428:s14.1`（commit cc286e1）。
