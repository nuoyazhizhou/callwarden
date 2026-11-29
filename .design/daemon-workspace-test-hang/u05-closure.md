# U-05 结清与计划修订（R4 追加）

- **feature**: `daemon-workspace-test-hang`
- **R 阶段**: R4 追加修订（主理人回执后）
- **生成时间**: 2026-11-29 22:05 +0800
- **依据 HEAD**: `dc33318`（本卡设计工件提交）
- **被修订对象**: 卡 `T-1795956932379-8a5cda68` 的 description 中「T6-02 计数引用不自洽」一段；以及 U-05 的三态归属
- **追溯唯一落点**: [`task-map.md`](./task-map.md)

---

## 1. 修订事由

我在建设阶段把 T6-02 的 `1863 / 2188 / 324 / 47` 判为「引用不自洽、原件不可解析」，登记为 `assumption U-05`。**这个判定是错的**——不是数字有问题，是我查找路径漏了目录。

主理人指出原件在 `docs/evidence/t6-02-card-fix/`。我查过的是 `evidence/T-1795911337314-9cb49918/`（不存在）与 `.design/t6-02-card-fix/`（只有分阶段记录）。

## 2. 我的独立复核（未采信转述，实跑复现）

```
F=docs/evidence/t6-02-card-fix/step2-cargo-output.log.txt     # 215,566 B, mtime 2026-11-29 11:45
grep -c  '^running 2188 tests'                   $F  -> 1        # 收集数 2188
grep -cE '\.\.\. ok$'                            $F  -> 1863
grep -cE '\.\.\. FAILED$'                        $F  -> 0
grep -cE '\.\.\. ignored$'                       $F  -> 1
grep -c  'has been running for over 60 seconds'  $F  -> 47
2188 - 1863 - 0 - 1                              -> 324      # 未执行
grep -c  '^test result:'                         $F  -> 0        # 从未产出结果行
```

五个计数与主理人给的值**逐一吻合**，四数算术闭合。

### 2.1 我另外找到的、比计数更强的铁证

`docs/evidence/t6-02-card-fix/step2-summary.json` 原文关键字段：

| 字段 | 值 | 意义 |
|---|---|---|
| `cmd` | `cargo test --lib -- --skip snapshot_state` | **该轮是过滤跑**，收集 2188 而非全量 2253 |
| `killed` | `true` | 进程被外部杀死，不是自然结束 |
| `returncode` | `1` | 无成功退出 |
| `kill_reason` | `test 阶段墙钟 901.3s > 900.0s 上限` | 900s 看门狗 |
| `test_duration_s` | `905.187` | 测试阶段实际时长 |

→ 「T6-02 未跑完」现在有三重独立证据：**无结果行**（日志）+ **killed/returncode=1/kill_reason**（json）+ **324 的算术缺口**（计数）。不再是任何人的转述。

### 2.2 一个必须防住的口径陷阱（我原稿没有）

T6-02 收集 **2188**（`--skip snapshot_state`）；本卡全量要求 `0 filtered out`，收集 **2253**。
**两者差 65 个 snapshot_state 测试。** AC-3-2 的 2253 基线**不得**用 2188 顶替，否则 ACL 会在"少要求 65 个测试"的情况下通过——正是 E8 假绿的变体。

已写进 `ac-map.md` 红线 R2 与 `design-gate.md` U-06。

## 3. 我的错误定性（不是「数字不实」，是「路径推断」）

我用的是「目录名像证据的地方」这条启发式：查 `evidence/<task_id>/`、查 `.design/<feature>/`。
正确做法是「来源卡里出现过的文件路径字符串，逐条实查是否存在」。

本仓的结构性原因：**证据目录两套并存**
- `evidence/<task_id>/`（按任务卡组织）
- `docs/evidence/<feature>/`（按 feature 组织，T6-02 用这套）

且同一 feature 在 `.design/<feature>/` 与 `docs/evidence/<feature>/` 下**有同名目录**，加剧误判。

→ 已立为 `design-gate.md` 异常矩阵 **E10**，规则为硬性：**先按卡里出现过的路径实查，`ls` 命中后再 `grep` 复算数值，不得按目录惯例推断存在性，不得采信转述**。

## 4. 本修订对卡片的影响

| 项 | 修订前 | 修订后 |
|---|---|---|
| U-05 三态 | `assumption` | **`confirmed`（转 C-13）** |
| 证据强度 | 「派工转述」 | 原件 + 六条复算命令 + `step2-summary.json` 的 kill 三字段 |
| AC-3-2 基线 | 「collected ≥2253」但未说明与 2188 的关系 | 明确 2188/2253 差 65 个 snapshot_state，**禁止混用** |
| 异常矩阵 | E1–E9 | E1–E11（+E10 路径推断、+E11 实验未还原） |
| 门禁项 | 方案对比 / 否决理由 / 矩阵 8 类 / 三态 / 基线 | 全部维持 ✅；三态变为 confirmed 13 / assumption 4 / open 5 |

**对 AC 判据无任何放宽**：本次修订只把「一个原本存疑的外部事实」升级为可验证事实，并把口径陷阱显式化。AC-3-2 的算术闭合判据本身不变。

## 5. 卡片 description 的写入限制（须主理人知晓）

`cw task` 无「更新 description」子命令（`--task-id` 在 `create` 上是**创建时指定 id**，非 patch）。可选的两条写入路径我都不具备执行条件：

| 路径 | 阻塞原因 |
|---|---|
| `cw task contract-revise` | 要求 `--role adjudicator` + `--lease-token` + `--fencing-counter` + `--expected-previous-hash` + envelope 文件。**我是 planner，无 adjudicator 角色、无 lease**，越权即违反 identity policy |
| `cw task supersede` + 重建 | 会丢失 `task_id` 与已有 4 个 step，代价远大于收益 |

→ 因此本修订**落在设计工件与本文件**（planner 的合法交付面），卡片 DB 内 description 的原文保留未动。若主理人要求把更正写进卡 DB，应由 **adjudicator 持 lease 走 `contract-revise`**，或由主理人决定接受「设计工件为准 + 卡片 description 保留原文并指向本文件」。

**主理人裁决（2026-11-29 22:20）：不 revise。** 理由：①成本远超收益（为改一句旁注要拉 adjudicator 持 lease + `expected-previous-hash`）；②那句话不改变任何可执行内容（step 合同 / AC / 白名单 / target_file 全在 DB 且完好，已复读 `Progress: 0/4`、4 step 全 pending）；③对账责任由主理人**直接告知执行方**承担，而非改 DB 原文。

> **⚠️ 请后来人注意（本行按主理人要求写入）**：
> **卡 DB 的 `description` 保留了一条过期旁注**——其中「T6-02 计数引用不自洽，交主理人对账」一句**已失效**。
> **权威口径见本文件与 `ac-map.md` 红线 R2。** 那四个数（`1863 / 2188 / 324 / 47`）是**真的、可复现的**，不要再去找原件——原件路径就在 §2。
> 若只读卡片 DB 而未读本文件，会误以为这处证据缺陷没人发现。

**给 executor 的即时说明**：开工时请以 **本文件与 `design-gate.md` C-13** 为准，不要以卡片 description 里「引用不自洽」那句为准——那句已被本修订取代。

**执行方实例更正**：主理人派的是新实例 `callwarden-alm-executor-hang`，而非我先前进发的 `callwarden-alm-executor`。我已于 2026-11-29 22:25 向正确实例补发指针（见 `task-map.md` §4a 末行）。

## 6. 未被本次修订改变的内容

- H1/H2/H3/H4 四候选与主因判定要求不变。
- 性能 AC 的相对降幅口径（现为 ≥2.5× / ≥2×，v2.1）与 fresh baseline 三要素（revision / 命令含 `--test-threads=16` / 宿主负载说明）不变。
- 白名单、排除项、红线 R3（不复验泄漏、不下泄漏结论）不变。
- 卡 `T-1795956932379-8a5cda68` 的 `task_id`、4 个 step、action 类型、target_file 全部不变。

## 7. 顺带确认：本卡与 T6-02 不重复劳动
T6-02 的 `step1-candidate-ranking.md` 三个候选——`summary_read_file_normalized`（`query_compat_handlers.rs:7228`）、`fs_handlers` 读线程无上限 `fs::read`、`job_runner` 全局 `jobs` map——**全部是内存（RSS 增长）假设**；本卡 H1/H2/H3 全部是**延迟/串行**假设。**零重叠。**

该文件另记了两条独立缺陷线索（`job_runner` 的 `jobs` map 对长跑 daemon 无界增长；`query_compat_handlers.rs:7228` 在超大文件下可瞬时吃 3~4× 文件大小）。二者均属 T6 范围、**不在本卡白名单**，此处只记录不认领，避免扩卡。

---

## 8. 指纹（供 reviewer / tester 对齐复核对象）

| 对象 | size | sha256 |
|---|---|---|
| `docs/evidence/t6-02-card-fix/step2-cargo-output.log.txt` | 215,566 B | `d08ab810a64a22e95cb9376ad1a70964316728b3b281f611a5bd92b7a4c2e95c` |
| `docs/evidence/t6-02-card-fix/step2-summary.json` | 1,596 B | `b301a1e67c3b1c1f91b59bd2402a4646f1615fec95c099d7f5581207cdab0f7c` |
| 本文件（`u05-closure.md`，本节加入前） | — | `2c5804b83b1d3a6cb884dfda76cbabef8a82f9a4d71dc07ce667311f4565ce2b` |

> 本文件自身的哈希在追加本节后必然变化；上表第三行仅供确认「追加前版本」与主理人回执一致，不作为自我指涉校验。
