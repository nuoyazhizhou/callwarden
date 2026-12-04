# CG-G3：快照构建的对象读取切到进程内 gix —— 交付证据

- 任务：`T-1796400643985-330e4bfc`
- 前置：CG-G2（`T-1796397355504-8a4c48e8`，元数据探针切 gix）
- 规格：`.design/architecture-adr-convergence/codegraph-cutover-plan.md` 的 CG-G 系列
- 目标：把 `graph_store/snapshot_git.rs` 的 `rev-parse^{tree}` / `ls-tree` / `cat-file --batch`
  三处 git 子进程换成 `daemon::git_repo` 的进程内 gix 对象读取

## 1. 调用点与归属

| # | 位置 | 旧调用 | 本卡处理 |
| - | ---- | ------ | -------- |
| 1 | `snapshot_git.rs::build_snapshot` | `git rev-parse <commit>^{tree}` | **替换** 为 `git_repo::resolve_tree` |
| 2 | 同上 | `git rev-parse --show-object-format` | **替换** 为 `resolve_tree` 返回的 `object_hash` |
| 3 | 同上 | `git ls-tree -r -z --full-tree <tree>` | **替换** 为 `git_repo::list_tree` |
| 4 | 同上（两处） | `git cat-file --batch` | **替换** 为 `git_repo::read_blobs` |

`snapshot_git.rs` 内仅剩 `run_git`（供 `overlay.rs` 的 `git status --porcelain=v2` 使用，属 CG-G4/G5 范围外的 status 能力）。

## 2. `git_repo` 新增能力

| API | 语义等价 | 实现要点 |
| --- | -------- | -------- |
| `resolve_tree(path, commit) -> (tree_sha, object_format)` | `rev-parse <commit>^{tree}` + `--show-object-format` | `rev_parse_single("<commit>^{tree}")` + `repo.object_hash()`；拆成独立轻量调用以保留“同 tree 直接复用、不重复扫描” |
| `list_tree(path, tree_sha) -> Vec<TreeLeaf>` | `ls-tree -r -z --full-tree` | 自实现递归：`Object::into_tree().decode()` 取 `TreeRef.entries`，tree 递归、其余按 `format!("{:06o}", mode.value())` 输出；**不启用 `blob-diff` feature**（`Tree::iter()` 需要它，`decode()` 不需要） |
| `read_blobs(path, oids) -> Vec<(oid, Vec<u8>)>` | `cat-file --batch` | `find_object` + `detach().data`；输入去重、缺失对象 fail-closed |

Cargo feature **无变化**（仍是 `revision, sha1, sha256`）：这是本卡最关键的体积结论——用 `decode()` 绕开了
`blob-diff`（会连带 `gix-diff`/`gix-attributes`/`gix-pathspec`/`gix-filter`/`gix-submodule`）。

## 3. 语义保持与披露

1. **复用优化不变**：仍先解析 tree、查 `(repo_id, tree_sha, ignore_rules_hash)`，命中即返回，不列举 tree；
2. **symlink / submodule**：`list_tree` 原样返回 `120000`/`160000` 条目，过滤仍在 `build_snapshot`（Req 7.5），
   与旧 `ls-tree` 后过滤完全同源；
3. **路径分隔符**：统一按 `/` 拼接（不用 `PathBuf`），与 git 输出一致；
4. **非 UTF-8 文件名**：仍按 lossy UTF-8（旧 `ls-tree -z` 解析同口径，精确保留归 13.3 fs-scan）；
5. **错误码**：`GitRepoError` 在 `build_snapshot` 内统一映射为 `E_SNAPSHOT_GIT_FAILED`，
   非仓库目录的对外错误码不变（`non_repo_dir_errors` 用例守护）；
6. **缺失对象由“跳过”改为“报错”**：旧 `cat-file --batch` 对 `missing` 行静默跳过，随后仍因
   “未返回对象”报错，净效果一致。

## 4. 验收：单元测试

| 命令 | 结果 |
| ---- | ---- |
| `cargo test --no-default-features --features sqlite-bundled --lib git_repo::` | **19 passed / 0 failed** |
| `cargo test --no-default-features --features sqlite-bundled --lib snapshot_git::` | **7 passed / 0 failed** |
| `cargo test --no-default-features --features sqlite-bundled --lib graph_store::` | **90 passed / 0 failed** |

对拍用例（gix 输出 vs git plumbing，同一夹具）：

| 用例 | 断言 |
| ---- | ---- |
| `resolve_tree_matches_git_rev_parse` | tree sha、object format 与 `rev-parse` 逐字相等 |
| `tree_listing_matches_git_ls_tree` | 含嵌套目录 + symlink + gitlink 的树，`(mode, oid, path)` 排序后与 `ls-tree -r -z` **完全一致** |
| `read_blobs_matches_git_cat_file` | 每个 blob 内容与 `git cat-file blob <oid>` 相等；重复 oid 去重 |
| `missing_object_fails_closed` | 不存在 / 非法 oid ⇒ `E_GIT_REPO_CORRUPT` |
| `unresolvable_spec_is_corrupt` | 未知 rev ⇒ `E_GIT_REPO_CORRUPT` |

## 5. release 产物体积

命令：`cargo build --release --no-default-features --features sqlite-bundled --bin cw-daemon`

| 指标 | 值 |
| ---- | -- |
| CG-G2 基线（本机 `target/release/cw-daemon.exe`） | 52,512,768 字节 |
| 本卡产物 | **54,011,904 字节**（构建 10m08s，2 warnings） |
| 净增 | **+1,499,136 字节 ≈ +1.43 MiB（+2.86%）** |
| 门禁 | ≤ +3 MB ⇒ **通过** |

口径披露：本卡**未新增 gix feature**（`Tree::iter()` 需要 `blob-diff`，本卡改用不设 feature 门的
`Tree::decode()` 以避开 `gix-diff`/`gix-attributes`/`gix-pathspec`/`gix-filter`/`gix-submodule`）。
因此上述 +1.43 MiB 不是 gix 对象读取的边际，而是**工作树中他人未提交漂移 + 本卡改动**的合计；
与 CG-G2 证据 §5.1 的口径一致，纯边际仍以 CG-G1 的独立探针（+1.47 MiB）为上限参考。

## 6. 提交卫生

工作树存在大量他人未提交漂移，本卡改动文件：`rust_ext/src/daemon/git_repo.rs`、
`rust_ext/src/daemon/graph_store/snapshot_git.rs`、本文件。三者均按 hunk 白名单选择性暂存。

## 7. 回滚

纯代码回滚：`git revert <本卡提交>`。无 schema / 数据迁移；`git_oid_cache` 的
`canon_rules_version` 未变，缓存语义不变。

## 8. 遗留

- `overlay.rs` 的 `git status`（需 gix `status` feature，体积代价大）：不在 CG-G3/G4 承诺范围，单独评估；
- CG-G4：`job_runner` 的 `git log --name-status` / blame、`semgrep_handlers` 的 `git diff`；
- CG-G5：CLI + Python 侧 git 子进程。
