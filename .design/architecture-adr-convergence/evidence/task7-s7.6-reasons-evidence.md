# [ADR-S2] 任务 7 step 7.6 证据：tombstone reason 单元测试（tasks.md 7.6，可选）

- 任务：T-1796109655764-397e91c8
- step：#5 / S-1796109655777-3a45eafc（tasks.md 7.6 [可选]，不阻塞核心实现）
- 交付提交：64f8de147e922406e21815fbff2cdcbe4ea69608（master）
- 执行身份：executor-adr-s1 / executor-adr-s1-inst1 / executor-adr-s1-20261202（DeepSeek-V4.1-Flash）
- 日期：2026-12-02

## 触碰文件

| 文件 | 性质 |
| --- | --- |
| rust_ext/tests/workspace_merge_reasons.rs | 新增（step 白名单目标文件） |

## 验收对照（Requirements 17.4、17.5、17.6、17.9、17.10、17.11）

与 props（随机属性）互补的**逐原因定点用例**，8 个用例对应各 WHEN/THEN：

1. **relative_path**（Req 17.9）：`.` 无 cwd → tombstone 且 canonical=None；
   有 recorded_cwd 时按 cwd 解析（`/cwd/.`、`/cwd/sub/dir` 不存在 → path_missing，
   不再误标 relative_path）。
2. **path_missing**（Req 17.9）：不在探测表的 git 根与未知根 → path_missing；
   治理绑定保留标记（referenced_by_governance=true）。
3. **nested_scope 容器**（Req 17.9）：plain 目录 `/plainworld` 有子根 → nested_scope
   tombstone；子根行缺失 → path_missing；无子根的 plain 目录是正常 view（repo_kind=plain），
   不误判容器。
4. **test_residue**（Req 17.6）：`*_ws` 命名 / temp / 数据根内部 / 程序目录（无关安装
   目录）四类 → test_residue；M-09 清单 + referenced_by_governance 标记（治理行原样
   保留，Req 17.7）。
5. **dangling_reference**（Req 17.5）：两源都不存在的 id 1769 → tombstone（source=None、
   canonical=None、alias_of=None、referenced=true），引用 id 全映射。
6. **worktree 两分支**（Req 17.10）：目录存在 → 独立 view（worktree=true、同
   identity_key=gitmain）；目录不存在 → path_missing tombstone 且治理绑定保留。
7. **testcode 分支**（Req 17.11）：`/repo/testcode/third` → repo_data_class=external +
   external_repo_identity_keys；主仓 production；testcode 行不是 test_residue。
8. **alias_of 承接**（Req 17.4）：同根三行合并 → 非存活 2 行 alias_tombstones
   （alias_of=存活 61、canonical=/repo/main）+ aliases（path_alias），治理外键无需改写。

## 测试证据

命令：`cargo test --manifest-path rust_ext/Cargo.toml --no-default-features --features
sqlite-bundled --test workspace_merge_reasons`

```
test result: ok. 8 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out
```

全量回归：`cargo test --no-default-features --features sqlite-bundled`（结果随 report 上报）。
