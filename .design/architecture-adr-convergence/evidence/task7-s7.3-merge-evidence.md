# [ADR-S2] 任务 7 step 7.3 证据：dedupe_legacy_workspaces（tasks.md 7.3）

- 任务：T-1796109655764-397e91c8
- step：#2 / S-1796109655777-3a44de3c（tasks.md 7.3）
- 交付提交：78f207911ec1daa301a6fd4d33da0980e5ac99b9（master）
- 执行身份：executor-adr-s1 / executor-adr-s1-inst1 / executor-adr-s1-20261202（DeepSeek-V4.1-Flash）
- 日期：2026-12-02

## 触碰文件

| 文件 | 性质 |
| --- | --- |
| rust_ext/src/daemon/migration/workspace_merge.rs | 新增（step 白名单目标文件） |
| rust_ext/src/daemon/migration/mod.rs | 追加 `pub mod workspace_merge;`（声明接线，机械必要） |

## 验收对照（Requirements 17.1、17.3、17.4、17.5、17.6、17.7、17.9、17.10、17.11）

1. **纯函数**（design §6.4）：只读输入、输出计划、不写库、不改写治理行（Req 17.7 前提）。
   真实 FS/git 探测经 `MergeEnvironment` 注入（生产接线 S1 `canonicalize_root` /
   `identify_repo` / `EligibilityPolicy`；测试用固定闭包）。
2. **每行恰好一个桶**（Req 17.1 / CP-20）：view 成员或终局 tombstone；`contains_row` +
   计数断言；治理引用 id 全部映射（`unmapped_referenced_ids` 为空）。
3. **存活 id**（Req 17.3）：治理引用最多者，并列取最小 id（再并列按来源
   main_db_workspaces < daemon_registry，确定性）。
4. **非存活行**（Req 17.4）：`aliases()` 派生 `workspace_aliases` 条目（reason
   path_alias/nested_scope/worktree_of）+ `alias_tombstones()` 派生 `alias_of` 指向存活 id
   的 tombstone 行。
5. **dangling_reference**（Req 17.5 / M-09）：两源都不存在的治理引用 id → tombstone，
   source=None、canonical=None、referenced=true。
6. **test_residue**（Req 17.6）：temp/program/data_root 不合格或 `*_ws` 命名 → tombstone
   test_residue；`test_residue_ids` 清单记入迁移证据（M-09）；`referenced_by_governance`
   标记治理行原样保留。
7. **tombstone reason 五值**（Req 17.9）：relative_path（相对且无 cwd）、path_missing
   （不存在且非容器）、nested_scope（容器目录，容器优先于 exists 判定）。
8. **worktree**（Req 17.10）：目录存在 → 独立 view（worktree=true，与主仓同
   identity_key）；不存在 → path_missing tombstone 且保留治理绑定标记。
9. **testcode/**（Req 17.11）：路径含 `testcode` 分量 → `external_repo_identity_keys` +
   该 view `repo_data_class=external`。
10. **确定性**（CP-21 / Req 17.2）：输出全排序（views 按 canonical_root/prefix、
    tombstones 按 source/id、aliases 派生排序）；排列不变性单测实测 reverse+swap 相等。

## 容器判定语义（实现决策，已在模块文档披露）

- git 仓根永不判容器（其下嵌套行走 scoped_view，§8.3 rust_ext 案例）；
- 非 git 仓根/不可探测根，且存在其他行根严格位于其下 → 容器（§8.3 `C:\git_work` 案例，
  用户需要时改建 project）；
- 不存在的容器根 → nested_scope（Req 17.9：path_missing 只给「不存在且**非容器**」的根）。

## 测试证据

命令：`cargo test --manifest-path rust_ext/Cargo.toml --no-default-features --features
sqlite-bundled --lib daemon::migration`

```
test result: ok. 42 passed; 0 failed; 0 ignored; 0 measured; 2437 filtered out
```

（含本 step 9 个新用例：CP-20 完备、CP-21 排列不变、存活 id 规则、别名+tombstone 派生、
dangling、relative/test_residue、worktree 存在/缺失、testcode external、嵌套 scoped_view。）

## 披露

- `migration/mod.rs` 声明接线不在 step 白名单内（机械必要，S1 先例）。
- `Path::is_absolute` 在 Windows 会把 `/repo` 这类根相对路径误判为相对，实现改用
  `has_root()`（盘符路径与 `/` 开头路径均视为绝对），已在代码注释说明。
- identify 探测失败的已存在根 fail-closed 归 path_missing tombstone（保留治理绑定），
  由 7.4 计划呈现层列入需人工核对项；design §6.4 未覆盖该分支，本实现取保守方向。
