# CG-D1P-GOV-1-M2 rollback：切库回滚演练

- 任务：`T-1796784656200-02ad6114`
- 步骤：`S-1796784656220-03e0ec54`（rollback-drill，序号 3）
- Executor：`executor-adr-s3`
- 日期：2026-12-09
- 脚本：`cgd1pgov1_m2_switch.py`（`--target governance|callwarden`，失败自动还原）

## 1. 演练序列

| # | 动作 | 旧 PID | 新 PID | 配置 sha256 | 增量同步 | 就绪 | 耗时 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | 切至 `governance.db`（`--sync`） | 36564 | 13356 | `ee02040f → 54d4f534` | 75/5 | 1 次 | 3.6s |
| 2 | **回滚**至 `callwarden.db` | 13356 | **21692** | `54d4f534 → e4d62031` | — | 1 次 | 7.0s |
| 3 | 再切至 `governance.db`（`--sync`） | 21692 | **49760** | `e4d62031 → 54d4f534` | **0/0** | 1 次 | 3.2s |

配置备份：`m2-20261209_105157/`、`m2-20261209_105305/`、`m2-20261209_105323/`（各含 `daemon.json`；
第 1/3 次另含 `sync-before-switch.json`）。

## 2. 回滚窗口验证（A 侧视图）

daemon 切回 `callwarden.db` 后：

```
$ cw task show T-1796784656200-02ad6114     # 本卡
  #0 [done] precheck
  #1 [in_progress] switch        ← A 侧停留在切库前状态
  #2 [pending] verify
  #3 [pending] rollback-drill
  #4 [pending] audit

$ cw task show T-1796108999469-6b442af4-sub-1   # B-only 卡
  ✗ E_TASK_BINDING_MISSING（A 中不存在该卡）
```

结论：回滚后 daemon 确实回到 `callwarden.db`；B 侧的 `switch/verify` 结果未被 A 覆盖。

## 3. 恢复前向验证（B 侧视图）

再次切回 `governance.db` 后：

```
  #0 [done] precheck
  #1 [done] switch
  #2 [done] verify
  #3 [in_progress] rollback-drill
  #4 [pending] audit
```

- B-only 卡恢复可见；`graph-model workspace list --json` 正常；
- 第 3 次切库前同步结果 **inserted 0 / updated 0** → 回滚窗口内 `callwarden.db` 未产生新任务写入，
  冻结状态成立；
- 库计数稳定：`governance.db` tasks=2031、FK=433；`callwarden.db` tasks=1975。

## 4. 可逆性结论

| 判据 | 结论 |
| --- | --- |
| 回滚可执行 | PASS：一次配置改动 + 重启，7.0s 内恢复服务 |
| 回滚不丢 B 侧数据 | PASS：B 侧步骤状态、verdict 历史保持；同步 0/0 |
| 前向恢复可执行 | PASS：3.2s 内回到治理库，配置 hash 与首次切库一致（`54d4f534`） |
| 数据一致性 | PASS：FK 违例 433 与基线一致，任务计数无漂移 |

## 5. 红线核对

- 未删除任何数据；未改 `graph_db_path`/`toolchain_db_path`/`audit_db_path`；
- 未执行 `cw refresh --all`；未触碰 EPIC 与 CG-D1 其它卡；
- 演练期间无任务写入（第 3 次同步 0/0 佐证）。
