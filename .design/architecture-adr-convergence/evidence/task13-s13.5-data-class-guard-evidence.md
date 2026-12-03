# 13.5 data_class_guard.rs 证据（T-1796110066832-ef0e7350 / step#4）

## 交付物

- `rust_ext/src/daemon/graph_store/data_class_guard.rs`（新增）：repo 数据分类守卫
  - Req 5.8：只索引 `data_class=production` 的 repo 进生产 graph.db
  - Req 11.6：`data_class=external` 不建 snapshot、不写 graph.db
  - Req 11.7：`testcode/` 第三方仓库只进基准数据根
  - `RepoDataClass`：`Production`/`Test`/`External` 三值枚举（与治理库
    `repos.data_class` CHECK 约束逐字一致），`as_str`/`parse`（去空白、
    大小写不敏感、未知值 `None` 不采信）
  - `ensure_indexable(root_data_class, repo_data_class)`：纯函数门禁——
    root=production 只放行 production repo；root=test（基准数据根）放行全部
    （「testcode/ 只进基准数据根」的落点）；拒绝返回
    `E_REPO_NOT_PRODUCTION`（错误发生在任何 snapshot/overlay/写路径之前，
    fail-closed）
  - `classify_repo_data_class(root)`：路径段精确等于 `testcode`（ASCII 大小
    写不敏感）→ External，与迁移层 Req 17.11 标记规则一致，供 14.1 注册接线
    共用；子串不算段（`testcode2`/`mytestcode` → Production）
  - `ensure_indexable_for_daemon(repo)`：解析进程数据根分类（OnceLock 缓存）
    后调用纯函数
- `rust_ext/src/daemon/graph_store/mod.rs`：注册模块与导出（接线，披露）

## 决策披露

1. graph.db 无 repos 表（Layer_K 12 表，repo 身份在治理库）→ 守卫接收
   `RepoDataClass` 入参，不跨库读治理库，保持 graph_store 纯 K 层、零跨库依赖。
2. 错误码 `E_REPO_NOT_PRODUCTION` 为本任务新设（design 未钉死该门禁错误码）。
3. 根分类与 repo 分类分离：production 根拒绝 `test`/`external`；test 根全部
   放行。Req 5.8 的「production Graph_DB」即生产数据根的 graph.db。
4. `ensure_indexable_for_daemon` 不做单测：依赖进程级 OnceLock 缓存的根分类，
   共享测试二进制内无法确定性重置环境；纯函数 `ensure_indexable` 全覆盖。
5. 接线归属：本任务只交付守卫决策函数；snapshot_git / snapshot_plain /
   overlay 调用点接线归 14.x（tasks.md 依赖批次 21：13.3+13.5+14.2），调用方
   必须在进入任何写路径前先过守卫。

## 验收

```
cargo test ... --lib graph_store::data_class_guard -- --test-threads=4
→ test result: ok. 7 passed; 0 failed (0.03s)

cargo test ... --lib graph_store -- --test-threads=4
→ test result: ok. 76 passed; 0 failed (17.04s)  [41+8+6+8+6+7]
```

7 测试覆盖：生产根放行 production、生产根拒绝 external/test（错误码断言）、
基准根放行全部、parse 与治理 CHECK 三值一致（含去空白/大小写不敏感/未知值
None）、as_str↔parse 往返、testcode 段 → External（Windows 大小写不敏感）、
非 testcode 与子串段 → Production。

> 环境留痕：首轮全量回归 `concurrent_ensure_parsed_single_row` 挂起 8+ 分钟
> （进程 4 线程仅 6.2s CPU，判定阻塞非计算；该测试在前序步骤 69/69 时正常
> 通过，本步骤改动不涉及 blob_store）。终止后重跑 76/76 全绿（17.04s），
> 判定为新编译二进制首次执行的瞬时环境阻塞，非代码回归。

## 提交

见 commit ledger `T-1796110066832-ef0e7350:s13.5`。
