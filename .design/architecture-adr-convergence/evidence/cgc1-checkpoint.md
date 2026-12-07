# CG-C1 checkpoint：正文三级回源交付审计（T-1796655776892-f5505fa0 / step 4）

## 交付提交

| 项 | 值 |
| ---- | ---- |
| 代码+证据提交 | `b624f6a55a8a5ac3e9ac843224e27cfc34a94b36`（message 含 task_id `T-1796655776892-f5505fa0`） |
| 变更规模 | 6 files changed, 877 insertions(+), 51 deletions(-) |
| 生产文件 | `rust_ext/src/daemon/fs_body_read.rs`（新增）、`rust_ext/src/daemon/fs_handlers.rs`（改） |

## 与卡口径逐条对账

| 卡要求 | 落地 | 证据 |
| ---- | ---- | ---- |
| graph.db blobs 不新增 content 列 | 未改任何 schema/DDL | `git show --stat b624f6a` 仅 2 个代码文件 |
| 读取顺序 ① 磁盘 → ② git show <commit>:<path> → ③ CAS | `read_file_body_tiered` 固定顺序；显式 `commit` 跳过① | `cgc1-three-tier-read.md`、8 项单测 |
| 符号正文 = 文件正文 + [start_line,end_line] 重切 | `read_symbol_body_from_graph` + `slice_lines`（1-based 闭区间） | `graph_symbol_body_uses_file_slice` |
| 正文读取与旧库逐字节相等 | ① 级同 `read_to_string` 语义；真实仓 50/50 磁盘 vs HEAD blob 一致；git 级零漂移 | `cgc1-byte-equality.md` |
| 禁止在卡内重开方案选项 | 未改口径；CAS 文件正文结构性 miss 按 precheck 事实约束如实报告 | `cgc1-precheck.md` |

## 验证摘要

- `cargo test --lib body_read`：8 passed / 0 failed。
- `cargo test --lib daemon::fs_handlers`：72 passed / 1 ignored / 0 failed。
- `cargo check --lib`：通过（仅存量告警）。
- dispatch 签名与 `daemon/mod.rs` 未改；响应字段纯加性；无新增依赖；禁项扫描 0。

## 披露 / 遗留

1. **CAS 文件正文结构性 miss**：`cas_file_cache`（legacy 与 graph 两版 DDL）无正文列，
   也无 path→content_hash 映射。文件正文第③级不可逐字节重建，代码如实报错并列出三级
   原因；符号正文第③级可命中 `cas_symbol_contents`（`symbol_hash` 同口径）。
2. **`fs_handlers.rs` 存量超 3000 行**：本次以 `#[path]` 新增模块挂载（同 build_flight
   先例），未继续膨胀；整体拆分不属本卡白名单，另立任务。
3. 无 adjacent_defect；未触碰其它 RPC 语义；未修改任何冻结设计文档。

## 状态

executor 侧 5/5 步骤完成，交付待独立 Reviewer 盲审（PASS/BLOCKED）→ Adjudicator 裁决。
