# O-06 验证期技术债收口 — 需求简报（R0）

| 项 | 值 |
|---|---|
| feature | o06-tech-debt |
| R 阶段 | R0（澄清已完成，范围由派工单冻结） |
| 生成时间 | 2026-11-30 02:35 +0800 |
| 依据 HEAD | d028e60（0594d07 之上叠两个 docs commit；executor 开工须 `git rev-parse HEAD` 重读） |
| 上游卡 | T-1795956932379-8a5cda68（daemon::workspace 并行测试 hang 修复，已 closed 并 push @0594d07） |
| 派工 | team-lead 2026-11-30：5 项必收 + 2 项可选，只建卡 + 设计文档，不改源码 |

## 1. 范围（派工单冻结，本轮逐条实读复核）

5 项必收 + 2 项可选，全部**实读代码/数据复核**，非转述：

| # | 事项 | 锚点（实读确认） | 定性 |
|---|---|---|---|
| 1 | 多文件 target_file 白名单失效 | task_collab_lifecycle.rs:285-286 `split([',', ';'])` 无 `'+'`；:311 精确相等 | 治理正确性（过严拒绝型） |
| 2 | applied_pending_close 死锁诱导 | next_action.rs:1763-1770 规则 6 先于规则 11；phase 名 `applied_pending_close`（:992） | 治理可用性 |
| 3 | 生产启动 2× 全量哈希 | dispatch.rs:209-221 `DaemonState::default()` → `authority_id_from_env()`:216（内部 :3070）+ `task_db_fingerprint_from_env()`:218，各一次主库+-wal 全量 SHA-256 | 性能 |
| 4 | :198 字段注释与实现不符 | 注释 `sha256 of task_db realpath + size`（O(1)）vs 实现 :3093-3148 全量内容哈希（O(size)） | 文档债 |
| 5 | wshang_probe 未门控 | workspace.rs:596 `pub mod wshang_probe` 非 `#[cfg(test)]`；14 个调用点 :860-:2484 全在非 test 编译路径（`mod tests` 起于 :5010） | 代码卫生 |
| F9（可选） | DAEMON_ENV_LOCK 模块私有 | config.rs:536 `static DAEMON_ENV_LOCK` 位于 `mod tests`（:520 起）内 | 测试基建 |
| adj-01（可选） | 冻结 AC 测试名不符 | ac-map.md:294/:463 `test_task_db_fingerprint_contract` vs 实际 `task_db_fingerprint_is_nonempty_hex_when_env_set`（workspace.rs:5076） | 文档勘误 |

## 2. 本轮新增实证（修正派工单的两处口径）

1. **第 1 项方案证据（决定性）**：task DB 直查（只读）——`target_file LIKE '%+%'` 共 **37 行**，属 **22 个 closed** 任务（含上一卡自身步骤、T6-02）；**0 行**混用分隔符；**0 行**单文件名含 `+`；`git ls-files` **0 个** `+` 文件名。→ `+` 是历史既成写法而非孤例，且无任何文件名冲突。方案冻结为 **split 集合加入 `'+'`**（向后兼容 + 零回归），逗号仍为新卡指定规范。
2. **第 5 项修复形态更正**：派工单假设「先确认无生产代码引用」后可 cfg 门控。实读结果：14/14 调用点在生产编译路径（Timer 在 read_conn/init_conn/属主探测等热路径，ForcedTimer 在 `WorkspaceDaemonState::new`/`with_data_root`）。→ **cfg(test) 门控不可行（编译失败），修复 = 整体移除**（模块 + 14 调用点 + 后台线程）。探针的诊断使命已完成并归档于 docs/evidence。
   - 注：派工单的「生产 rlib 143 处命中」本轮**未独立复现**——本机 rlib 构建于 11-29 20:47，早于探针引入 commit 6768d11（11-30 00:25），产物过期。源码级事实（未门控 + 14 调用点）已足以定案；rlib 计数留作 step#5 重建后验证。
3. **第 3 项去重重构面**：`authority_id_from_env` 全仓仅 `default()` 一个调用者（grep 实证）→ 去重收敛在 dispatch.rs 单文件，语义保持重构。

## 3. 第 3 项并入/拆出判断（派工要求交付）

**并入（与第 4 项合并为 step#4），但仅并入「2→1 去重」；O(size)→O(1) 算法变更不进本卡。**

理由：
1. 去重是**语义保持**重构：`default()` 内指纹恰好算一次、authority 从算出的值构造；单调用者使重构面收敛。
2. 第 4 项（:198 注释订正）与去重**同文件同函数簇**，合并 = 一次 review 一次回归；拆开则两卡改同一注释区域。
3. 算法变更（scope-revision-e7.md §8bis.3 甲/乙/丙/丁）改指纹含义与 authority_id 碰撞面，主理人已裁「单独立卡、语义决策」→ 留 open，不进本卡。
4. 收益：生产启动 2 次全量哈希 → 1 次（1.6 GiB ≈ 187s → ~93s 量级），零语义风险。

## 4. 可选项处理建议

- **F9：并入**（step#3）。理由：step#4 的新等价测试要操作 `CW_DAEMON_TASK_DB` env，必须与 config.rs `IsolatedDaemonEnv` 共用同一把锁才无跨模块竞态（U-08：裸竞态会永久污染指纹）→ F9 是 step#4 的**前置**。纯 test 改动，生产零风险。
- **adj-01：并入**（step#6）。纯文档勘误，按 ac-map.md 既有 v2.x 版本化惯例加勘误记录，零代码风险。

## 5. 明确排除

- 不改指纹算法语义（O(size)→O(1) 留后续语义决策卡）。
- 不改 `docs/design/windows-wsl-daemon-coexistence-contract.md`（:357 O(1) 描述与 :350 `verify_authority`「已落地」声称的订正属另一文档债，§8bis.5-#4 有案，**不在本轮派工 5 项内**，登记 open 不扩围）。
- 不删不改 `docs/evidence/` 任何历史证据（只读）。
- 不重启 daemon；cw 操作一律 `--workspace-id 1`（task DB 权威 id，已实查 `workspaces.id=1 = callwarden`；非 registry ROWID）。
- 不做 `git add . / -A / stash`。

## 6. 未决项（三态）

| 编号 | 状态 | 说明 | 阻塞 |
|---|---|---|---|
| OPEN-1 | `open` | 指纹算法 O(size)→O(1) 选型（§8bis.3 甲/乙/丙/丁），语义决策 | 后续独立卡，不阻塞本卡任何 step |
| OPEN-2 | `open` | 契约文档 windows-wsl-daemon-coexistence-contract.md :357/:350 与实现分歧（verify_authority 全仓 0 处） | 不阻塞本卡；建议后续文档债卡 |
| OPEN-3 | `open` | 「生产 rlib 143 处 wshang_probe」未独立复现（产物过期）；step#5 重建 rlib 后按实测数登记 | 不阻塞建卡；step#5 验证时闭合 |
| A-1 | `assumption` | 假设 closed 任务的 37 行 `+` 声明不会被 reopen 后 report（若 reopen，加入 `'+'` 后正好可用——方案 A 已覆盖） | 无 |
| C-1 | `confirmed` | 第 1 项方案 = split 加入 `'+'`（37/0/0/0 四重证据） | — |
| C-2 | `confirmed` | 第 5 项修复 = 整体移除（14/14 生产路径调用点实读） | — |
| C-3 | `confirmed` | 第 3+4 项合并、算法变更拆出 | — |
| C-4 | `confirmed` | F9 / adj-01 均并入 | — |
| C-5 | `confirmed` | workspace id=1 = callwarden（DB 直查） | — |

## 7. 设计工件

- `task-map.md`：步骤契约、依赖、门禁四件套、O-06 ↔ task_id 映射（唯一追溯表）
- `payloads/`：card-desc.txt / card-steps.json / _create_card.py（建卡输入，可复验）
