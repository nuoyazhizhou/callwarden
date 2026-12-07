# CG-C1 verify：编译/RPC 契约/变更边界复核（T-1796655776892-f5505fa0 / step 3）

## 编译与测试

```
cargo check --lib
warning: `callwarden-core` (lib) generated 271 warnings   ← 均为存量警告
Finished `dev` profile [unoptimized + debuginfo] target(s) in 17.60s

cargo test --lib daemon::fs_handlers
test result: ok. 72 passed; 0 failed; 1 ignored; 0 measured; 2651 filtered out
```

新增文件无任何告警（`fs_body_read.rs` 未被点名）。

## RPC 契约边界

- `daemon/snapshot_state.rs` 的 dispatch 调用未改：
  - L4121 `"workspace.file.read" => fs::handle_file_read(&self.base.registry, &peer, params)`
  - L4124 `"workspace.file.symbol_content" => …`
  两者函数签名与参数个数保持不变，`daemon/mod.rs` 未改动。
- 响应字段仅加性：`file_read` 增加 `content_source`（disk/git/cas）；`file_symbol_content`
  增加 `content_source`（legacy/file_body/cas）。既有字段（`file_path/offset/limit/
  total_lines/content`、`qualified_name/content/start_line/end_line`）全部保留。
- 分页语义保持 `str::lines()` + `offset/limit` 夹取，未改。

## 变更边界

```
 M rust_ext/src/daemon/fs_handlers.rs      (74 insertions, 51 deletions)
?? rust_ext/src/daemon/fs_body_read.rs     (新增，含 8 项测试)
```

- 删除项仅为因改造后不再被引用的私有 helper `resolve_owned_path`（全仓唯一引用点即
  `handle_file_read`，已由 `body_read::resolve_read_relative` 取代且安全语义更严格）。
- 未触碰 `Cargo.toml`、未新增依赖（git 读取复用既有 `git_repo` gix 通路）。
- 禁项扫描：新文件中 `TODO/FIXME/XXX/println!/dbg!` 计数为 0（存量 `eprintln!` 位于
  无关 handler/测试，未新增）。

## 安全性复核

- 已存在路径：`validate_owned_path_any`（canonicalize + owner ACL）→
  `ensure_root_containment` → 相对化，行为与 `file.remove/file.grep` 同源。
- 不存在路径（历史版本）：词法根内前缀 + 拒绝空段/`.`/`..`，越根返回 `path_escape`。
- 显式 `commit` 不读磁盘当前态（测试 `explicit_commit_skips_disk_current_state` 钉住）。

## 遗留与披露

- 文件正文第③级为结构性 miss：`cas_file_cache` 无正文列、无 path→content_hash 映射
  （legacy/graph 两版 DDL 一致）。已在 precheck 冻结为事实约束，不伪造成正文；
  符号正文第③级可真实命中 `cas_symbol_contents`。
- `fs_handlers.rs` 存量规模已超 3000 行（本次以新增模块挂载避免继续膨胀）；整体拆分
  不属于本卡白名单，另立任务处理。
