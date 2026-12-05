# T-1796109870881-4f757208 / S-1796109870896-506292b0（10.4 delta_roundtrip_props.rs）执行证据

- Executor: executor-adr-s1 / executor-adr-s1-inst1 / executor-adr-s1-20261202
- Commit: c7423906b23c7f8200a5991a2b51b5e46c9630aa
- 白名单: rust_ext/tests/delta_roundtrip_props.rs（新增）；整改披露 rust_ext/src/daemon/migration/delta_export.rs（10.1 交付缺陷修复）

## Property 23（CP-23）合同对照（tasks.md 10.4 / Req 18.4、18.6、18.7、19.5）

| 合同要求 | 实现 |
| --- | --- |
| 增量导回后治理表摘要一致（CP-23） | 逐场景断言每表 `governance_table_digest(old) == digest(cur)`（除 workspaces 走投影） |
| 迭代 ≥100（Req 19.5） | `for seed in 1..=100`，LCG 固定 seed 可复现 |
| 场景覆盖 18.4（键语义） | 主键表（`tasks`/`task_steps`，声明 FK 依赖）+ 无主键多重集表（1-2 张）+ `workspaces`（治理全形态 vs 旧七列，窗口内 tombstone 新增） |
| 18.6（单事务、拓扑顺序、原主键保留、sqlite_sequence） | 导入报告 passed 隐含单事务成功；断言插入行按原主键存在于旧库（按排序列名定位 id 列） |
| 18.7（摘要、workspaces 投影、FK 空） | 三项断言逐一显式化：digest 相等 / `workspaces_check.matched == Some(true)` + tombstone_skipped==1 / `foreign_key_check_empty` |
| 18.4 排除表 | 防御断言排除表绝不进增量 |

## 修复的既有缺陷（同任务 s10.1 交付，provenance：CP-23 首轮迭代抓出）

- `delta_export.rs compare_table`：多重集键在两侧都存在但 `count_cur > count_base` 时，
  超出份数未记入 `inserted`，违反行集合守恒（被 `E_DELTA_INVARIANT` 兜底拦下）。
  修复：该分支补记 `(count_cur − count_base)` 份插入；新增单测
  `multiset_count_increase_is_inserted` 钉住。
- 这正是 10.4 属性测试的设计目的（Validates 18.4/18.6/18.7）。

## 披露（跨任务线，归属并行会话）

- 工作区并行会话对 `rust_ext/src/daemon/task_collab_lease.rs`（v62 manual_gate
  waiting 改动，未提交）存在两处 `map_err` 多余右括号语法错误，导致整个 lib
  无法编译、阻塞本步验收。本会话仅平衡两处括号使其可编译（逻辑零改动），
  **未纳入本提交**，文件归属并行任务线（其 report/commit 时随其白名单提交）。

## 验收命令与结果

1. `cargo test ... --test delta_roundtrip_props` → **1 passed**（100 迭代，77s）
2. `cargo test ... --lib delta`（delta_export + delta_import）→ **38 passed / 0 failed**
3. 全量 `cargo test ... -j 2` → **2553 passed / 5 failed**（5 个失败全部为已披露外部归属：
   stepless adjudicator 1 项 + role_worker schema 61/62 4 项；与本步零交集）

## 测试覆盖映射

| 场景维度 | 覆盖 |
| --- | --- |
| 表形态 | 主键（含 FK 依赖对）/ 无主键多重集 / workspaces 专项 |
| 值类型 | INTEGER / TEXT / REAL / BLOB / NULL 混合 |
| 窗口操作 | 插入 / 更新 / 删除（父子级联）/ 份数增减 / tombstone 新增 |
| 断言 | 摘要一致 + 投影一致 + FK 空 + 原主键保留 + 排除表隔离 |
