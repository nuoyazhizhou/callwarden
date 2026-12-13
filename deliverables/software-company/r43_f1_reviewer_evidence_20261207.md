# R43-F1 Reviewer 复核证据（2026-12-07）

- task_id: `T-1794968026471-f10805d8`
- 仓库: `c:\git_work\TokenSlim`
- 任务: compression_pipeline 并行臂行提取只认 LF —— CR-only 段携带 CR 违反 ADR-001 LF 契约 + 块末尾裸 CR 丢字节（P2）
- reviewer: `trae-reviewer` / `inst-1793414579172-rev` / `sess-1796648500-rev` / `deepseek-v4.1-flash`
- 结论: **PASS**
- 复核基线 snapshot: `83fdbcf3453ab265`

## 1. 实现核验（只读）

| 项 | 位置 | 观测 |
| --- | --- | --- |
| helper 定义 | `src/core/compression_pipeline/methods.rs:2404` | `fn split_chunk_lines_multi_eol(s: &str) -> Vec<(&str, bool)>`：`\n` 分行并剥紧邻前驱 `\r`；剩余无 `\n` 时按裸 `\r` 分行；行中间 `\r` 保留；`has_line_break = start + end < bytes.len()` |
| 调用点 | `src/core/compression_pipeline/methods.rs:1781-1786` | 并行臂循环改用该 helper，`chunk_last_has_break = has_line_break` 沿用 |
| 旧逻辑移除 | 同文件并行臂 | `split_inclusive('\n')` + `strip_suffix('\r')` 已删除（grep 无残留调用） |

与串行臂 `LineIterator`（`src/core/stream_reader/types.rs:211-283`）三行尾口径一致。

## 2. 测试核验（本地实跑）

```
cargo test --lib r43_f1_parallel
```

结果（本机 2026-12-07 实跑，`Finished test profile in 18m 36s`）：

```
running 2 tests
test core::compression_pipeline::test::tests::r43_f1_parallel_trailing_cr_byte_not_lost ... ok
test core::compression_pipeline::test::tests::r43_f1_parallel_cr_only_segment_normalized_to_lf ... ok
test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 1825 filtered out; finished in 0.07s
```

测试内容核验（`src/core/compression_pipeline/test.rs:2362-2485`）：

- `r43_f1_parallel_cr_only_segment_normalized_to_lf`：构造 60 行重复 + CR-only 尾部进度段（断言无 `\r\n` 干扰），串行基线先断言自身不含 `\r`，再断言并行产物不含 `\r`——判据有基线防伪。
- `r43_f1_parallel_trailing_cr_byte_not_lost`：末行裸 `\r` 收尾，先断言 `DictRef` 确实命中（防假阴性），再断言产物以 `...XXXXXXXXXXXXXXXX\n` 结尾，失败信息带尾部 64 字符诊断。
- 两测试均 `parallel_threshold=2048` 强制并行，`usize::MAX/2` 强制串行对照，路径隔离有效。

## 3. 提交与范围核验

提交 `2d95d60e`（`R43: compression_pipeline 并行臂行提取只认 \n ...`）变更 3 文件：

- `src/core/compression_pipeline/methods.rs`（+60/-8）
- `src/core/compression_pipeline/test.rs`（+132）
- `docs/reports/R43 compression_pipeline 并行臂 CR-only 段 LF 契约修复 审查报告（TokenSlim · 2026-11-18）.md`（+90）

范围与任务卡一致，无越界改动。

## 4. 契约先例核验

- `src/core/compression_pipeline/test.rs:1335-1359` `p3_244_short_input_bypass_canonicalizes_crlf`：旁路产物必须去 CRLF。
- `test.rs:1793-1802` `build_deadline_fallback_output` 同口径。
- `src/core/utils/roi.rs:340`：明示产物含 `\r` 违反 ADR-001。

三处先例确立「产物含 `\r` 即违约」，R43-F1 与之同族。

## 5. 历史步骤证据可用性缺口（adjacent finding，不影响判定）

step 3 记录的门禁日志路径 `target/dbg/r43/*.log`（`lib_full.log`/`bin_full.log`/`usability.log`/`f1_fail.log`/`f1_pass.log`）在当前磁盘**已不存在**（`c:\git_work\TokenSlim\target\dbg\r43\` 未创建），疑为 cargo clean 或构建目录清理。

不影响本 PASS 判定：关键结论已由 reviewer 本机独立复跑 `cargo test --lib r43_f1_parallel`（2 passed）与提交内容比对直接取证，未依赖上述日志。建议后续任务将门禁日志归档到仓库内持久路径（如 `.design/**/evidence/`）而非 `target/`。

## 6. Findings

无 blocking finding。1 条 adjacent（§5，证据归档路径不可持久，归 executor 后续整理，不影响本单验收）。
