# CG-G6K：git_repo.rs 拆分证据（T-1796474504501-30dd8620）

## 目标与动机

单文件 3353 行实测超过 3000 行灾难线（agent-lessons §6.8 规则 47）。按职责拆为三个模块，
每个 <1500 行；不改变任何 git 语义、不新增依赖、不调整 RPC 契约；外部引用路径通过再导出保持稳定。

## 拆分结果

| 文件 | 拆前 | 拆后 | 职责 |
| ---- | ---- | ---- | ---- |
| `rust_ext/src/daemon/git_repo.rs` | 3353 行 | 1079 行 | 仓库与对象探针（open_repo/toplevel/head_oid/read_tree/read_blobs/location_to_string 等）+ 再导出 |
| `rust_ext/src/daemon/git_repo_history.rs` | — | 1395 行 | 历史语义（log_with_changes/last_change_per_path/changed_paths_between/commit_log/merge_base_between/name_status_between/commit_numstat/changed_line_ranges） |
| `rust_ext/src/daemon/git_repo_diff.rs` | — | 975 行 | worktree diff 语义（worktree_diff/file_diff/行相似度/路径规范化/unified diff 组装） |

- `daemon/mod.rs` 增加 `pub mod git_repo_history;` 与 `pub mod git_repo_diff;` 声明。
- git_repo.rs 内 `pub use` 再导出 11 个公开函数（history 8 + diff 3），`external.rs` 等
  调用方继续使用 `crate::daemon::git_repo::X` 路径，零调用点改动。
- 测试按边界迁移到各自 `#[cfg(test)]` 子模块（repo 25 项 / history 18 项 / diff 6 项），
  断言未改；history/diff 测试通过 `crate::daemon::git_repo::tests::git` 共享 git 子进程 helper。

## 验证记录（2026-12-05）

- `cargo build`：0 error（phase 0 与 phase 1 各验证一次）。
- `cargo test --lib git_`：`test result: ok. 68 passed; 0 failed; 0 ignored; 2738 filtered out`。
- 行数门禁：1079 / 975 / 1395，全部 <1500。
- RPC 契约：拆分前后对 `git.log` / `git.last_change` / `git.name_status` / `git.worktree_diff` /
  `git.file_diff` / `git.merge_base` / `git.changed_paths` / `git.commit_numstat` /
  `git.changed_line_ranges` 共 11 个探针 JSON 做字节级对拍（部署新 runtime 后执行，见 §对拍）。

## 方法

机械脚本按符号 def 行号做括号感知整块搬移（find_span 向前吞 `///`/`#[...]`、向后数大括号，
处理字符串/字符字面量转义），避免手抄 3000 行的转录误差；分两 phase 保持每步可编译：
phase 0 拆 history（blob_bytes/looks_binary 暂留 repo 并 pub(super)），phase 1 拆 diff 并更新
history 导入。禁止全局 cargo fmt / 单文件 rustfmt，拆分后保持原有排版。

## 边界与留痕

- `daemon/mod.rs` 的两行模块声明属任务级白名单、不在任何步骤白名单内，随本任务 commit 捕获
  （步骤 report 的 changes-json 受步骤白名单 fail-closed 限制，仅含各自主文件）。
- 无 adjacent_defect；未触碰 RPC 契约、未新增依赖、未改任何 git 语义。

## RPC 字节对拍结果（2026-12-05，部署新 runtime 后）

部署回执：`C:\Users\wanpi\.callwarden\runtime\evidence\20261205-231156-0cdf1776075f-0bc87615.json`
（daemon 新实例 PID 40056）。对拍方法：拆分前基线（HEAD=5fbbb72）与拆分后部署各跑一次
`cg_g6k_probe.py`，11 个探针 JSON 以 `json.dumps(ensure_ascii=False, sort_keys=True, indent=1)` +
`newline='\n'` 规范化后逐文件字节比对。

| 探针 | 结果 | 说明 |
| ---- | ---- | ---- |
| git.changed_lines / changed_paths / commit_numstat / file_diff(plain) / file_diff(rename) / last_change / merge_base / name_status | **字节级一致**（8/11） | 全部锚定固定 SHA（RENAME_C=63f47b1），无任何差异 |
| git.log | 仅 HEAD 漂移 | 基线窗口（HEAD=5fbbb72）与拆分后窗口（HEAD=0cdf177）相差本任务两个提交；锚点提交 5fbbb72 条目在两次输出中逐字段一致（oid/author/email/subject/timestamp） |
| git.worktree_diff（clean） | 仅 `base` 字段漂移 | count=0/files=[]/diff 哈希 `sha256:4f53cda1…` 完全一致 |
| git.worktree_diff（暂存重命名变体） | 仅 `base` 字段漂移 | files 载荷（status=R/score=99/old_path/new_path/oid/sha256）与 diff 哈希 `sha256:ece8920…` 完全一致 |

结论：**RPC 契约字节对拍通过**——3 个 DIFF 均为预期 HEAD 漂移（`base`/日志窗口随新提交移动），
零语义变化。备注：daemon 刚重启后首次探针在 `git.last_change` 上遇一次读取超时（冷启动），
重试后 11/11 全部成功；两次采集间工作树均由探针断言干净并 finally 回滚。

证据文件哈希演进：step #2 report 时为 `2864a6395e1d82fa85ca07da8b5ea11b0a1fb15668d42160808d959616aa3cc4`；
本节追加对拍结果后更新为最终哈希（见 handoff evidence_hash 字段），差异仅为本节追加，前文未改。
