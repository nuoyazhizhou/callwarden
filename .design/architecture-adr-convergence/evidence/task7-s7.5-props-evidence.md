# [ADR-S2] 任务 7 step 7.5 证据：合并计划属性测试（tasks.md 7.5，可选）

- 任务：T-1796109655764-397e91c8
- step：#4 / S-1796109655777-3a45ae0c（tasks.md 7.5 [可选]，不阻塞核心实现）
- 交付提交：bd8ad7a7361bd1cc5cd5eea663b42c7ffc2f0081（master）
- 执行身份：executor-adr-s1 / executor-adr-s1-inst1 / executor-adr-s1-20261202（DeepSeek-V4.1-Flash）
- 日期：2026-12-02

## 触碰文件

| 文件 | 性质 |
| --- | --- |
| rust_ext/tests/workspace_merge_props.rs | 新增（step 白名单目标文件） |

## 验收对照（Property 20 CP-20、Property 21 CP-21；Requirements 17.1、17.2、17.3）

沿用 `digest_props.rs` 模式：固定种子 LCG（seed 0xC0FFEE 系）确定性伪随机 + 多轮迭代，
失败可按种子与迭代号复现；不引入 proptest 依赖（Cargo.toml 不在本 step 白名单）。
FS/git 探测用固定闭包表（`Box::leak` 固定 'static 策略，覆盖 §8.3 全类别根池 12 个）。

1. **Property 20 合并计划完备（CP-20 / Req 17.1）**：64 个随机场景（每场景 8–15 行、
   随机来源/引用数/dangling），逐行断言恰好一个桶（`contains_row` + 成员/tombstone
   总数 = 行数）、`unmapped_referenced_ids` 为空、view 键 (canonical_root, scope_prefix)
   无重复。
2. **Property 21 合并计划确定（CP-21 / Req 17.2）**：同 64 场景，每场景 12 个 LCG
   Fisher–Yates 随机排列，计划两两相等（含存活 id 选择与输入顺序无关）。
3. **Req 17.3 存活 id 规则**：独立期望函数（引用最多 → 最小 id → 来源次序）与计划逐
   view 对照，64 场景全过（防止实现与断言同源）。
4. **典型场景全量不变式**：12 行覆盖根池全部类别（主仓 3 行别名组、嵌套 scoped_view、
   worktree 存在/缺失、plain 容器+缺失子根、`*_ws`、temp、testcode external、
   path_missing、数据根 test_residue、dangling 555），逐项断言处置正确。

## 测试证据

命令：`cargo test --manifest-path rust_ext/Cargo.toml --no-default-features --features
sqlite-bundled --test workspace_merge_props`

```
test result: ok. 4 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out
```

（property_20_merge_plan_is_complete / property_21_merge_plan_is_deterministic /
property_survivor_selection_follows_requirement_17_3 /
property_merge_plan_invariants_hold_for_canonical_fixture）

## 披露

- 根池的 `/repo/mirror`（toplevel=/repo/main）语义为独立 scoped_view 而非路径别名——
  路径别名只在同一 canonical_root 的多行间产生；典型场景以 `/repo/main` 三行验证
  别名派生（初版断言误解已修正）。
- 容器判定需要子根行存在才触发（plainworld 场景补 `/plainworld/gone` 行）。
