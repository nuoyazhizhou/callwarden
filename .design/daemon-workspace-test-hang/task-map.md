# 任务图与建单回执（R4）—— daemon-workspace-test-hang

- **feature**: `daemon-workspace-test-hang`
- **R 阶段**: R4（建单回执；本文件是**唯一** REQ ↔ 契约 ↔ AC ↔ task_id 追溯映射表，其他工件只引用不复制）
- **生成时间**: 2026-11-29 21:40 +0800
- **依据 HEAD**: `e0c1ff3`（executor 开工须重读，见 §5）
- **workspace 配对**: `workspace_id=1`（daemon 权威 task DB id；**1193 是 registry 注册 id，传 1193 报 `E_WORKSPACE_PROJECT_MISMATCH`**）/ `workspace_instance_id=4baea3ff12c2ea5c`
- **建单通道**: `cw task create` CLI，经 `payloads/_create_card.py` 的 subprocess 传参（沿用 `daemon-liveness/payloads/_create_card.py` 先例，规避 PowerShell 5.1 多行参数拆断）
- **需求编号**: `REQ-GAP`（无既有 REQ 覆盖；关联治理线 REQ-RG 只覆盖资源治理，不含测试 hang）
- **承接关系**: 承接定位卡 `T-1795895017560-df957d88`（已 closed，3 个 audit step 全 done）。该卡 `docs/evidence/t8r01-step2-findings.md` §「修复建议（单独立卡）」原文写「修复单另立」——**本卡即该「另立」单，是新单，不 supersede、不重开原卡**。

---

## 1. 批次与任务表（1 张，4 steps）

| # | task_id | REQ | 卡片（符号锚定 title） | steps | blocked-by | 批次 |
|---|---|---|---|---|---|---|
| T1 | `T-1795956932379-8a5cda68` | REQ-GAP | `[ROOT FIX] daemon::workspace 并行测试 hang：WorkspaceRegistry::read_conn conn Mutex / validate_owned_path 属主 SID 探测 / 临时 DB 文件 IO 三候选插桩定因后最小修复（T8-R-01 定位卡 T-1795895017560-df957d88 的『修复单另立』，解锁 T6-02 泄漏复验）` | 4（audit×1 / fix×1 / test×2） | 无（外部） | 1 |

> 建单回执见 §4。本卡单卡保留、不拆：理由见 §3。

## 2. Steps ↔ 契约 ↔ AC ↔ target_file 白名单

| step | action | 契约（contracts.md） | AC（ac-map.md） | target_file 白名单（精确） |
|---|---|---|---|---|
| #0 | audit | C1 + C2 | AC-0-1 / 0-2 / 0-3 / 0-4 / 0-5 | `rust_ext/src/daemon/workspace.rs`（三锚点默认关闭的计时插桩）+ `docs/evidence/wshang-step0-attribution.md`（new：归因表 + 主因判定 + 缩放比 + 反事实结论 + fresh baseline） |
| #1 | fix | C3 | AC-1-1 / 1-2 / 1-3 | `rust_ext/src/daemon/workspace.rs`（只动主因那一个锚点，锚点集合在 contracts.md C3 预先固定） |
| #2 | test | C4 + C5 | AC-G1 / G2 / 2-1 / 2-2 / 2-3 | `rust_ext/src/daemon/workspace.rs`（护栏测试必要时的 `#[cfg(test)]` 内辅助）+ `docs/evidence/wshang-step2-module-acceptance.md`（new） |
| #3 | test | C6 | AC-3-1 / 3-2 / 3-3 / 3-4 / 3-5 | `docs/evidence/wshang-step3-full-suite-acceptance.md`（new：全量结果行 + 计数闭合 + T6-02 解锁三要素） |

**附带产物（不占 step target_file，但属白名单）**：
`docs/evidence/wshang-step0-baseline-module.log`、`docs/evidence/wshang-step0-baseline-full.log`、`docs/evidence/wshang-step1-fix-note.md`。

**串行理由（放行条件，主理人派工前必须逐项核）**：

| 放行边 | 前提 | 核实方式 |
|---|---|---|
| #0 → #1 | **#0 的 AC-0-2 必须判 PASS**（主因单一且份额 ≥60%）。若 FAIL → 触发 `design-gate.md` N6 自动切换：#1 **不得开工**，回 planner 拆卡 | 读 `wshang-step0-attribution.md` 的归因表份额 |
| #0 → #1 | #0 主因锚点必须在 `workspace.rs` 内。若在白名单外 → `design-gate.md` E7，回 planner 扩 scope | 对照 `contracts.md` C3 锚点集合 |
| #0 → #1 | #0 的 AC-0-5（插桩开/关差 ≤10%）必须 PASS，否则插桩设计失败须重做 | 读 attribution 的 AC-0-5 段 |
| #1 → #2 | #1 的 AC-1-1/1-2/1-3 三条全 PASS | 读 `wshang-step1-fix-note.md` + `git status --short` |
| #2 → #3 | #2 的 AC-2-1（`grep -c == 0`）与 AC-2-3（计数闭合）全 PASS。**长尾未消时不得用 AC-2-2 降幅达标抵消** | 读 `wshang-step2-module-acceptance.md` 的结果行原文 |
| #2、#3 内部 | AC-G1 / AC-G2 护栏 6 项全绿（`--exact` 定向 + 全量结果行双向印证） | 护栏对照表 |

> ⚠️ `blocked-by:` 只是 description 里的**文本约定，daemon 不强制**。上面这张表才是真实放行依据。抢跑（#1 在 #0 判 PASS 前开工）会产出「无主因依据的盲改」，正是 `design-gate.md` N2 被否决的原因。

## 3. 文件所有权与并行纪律

| 文件 | 归属 | 冲突风险 |
|---|---|---|
| `rust_ext/src/daemon/workspace.rs` | **本卡独占**（step#0 / #1 / #2 均触及，故三步严格串行，不可并行派发） | 无其他活跃卡触及该文件（last-gasp 卡在 `cw_daemon.rs` / `last_gasp.rs` / `mod.rs`） |
| `docs/evidence/wshang-step*.md` / `*.log` | 本卡独占（new 文件） | 无 |
| `docs/evidence/t8r01-*` | **只读**，属已 closed 卡 `T-1795895017560-df957d88` | 写入即越界 |
| `deliverables/software-company/server_authority_residue_audit.json` | 归属不明（工作树 modified，非本卡） | 本卡**不得** add / stash / 提交 |

**为什么不拆卡（对 `role-protocol` §2「超 45 分钟先拆分」的显式偏离说明）**：

1. **拆卡的代价**：定因与修复共用同一批长度量级的长测（单轮 baseline 45–52 分钟）。拆成「定因卡 + 修复卡」会让每张卡各跑一遍 fresh baseline，成本翻倍。
2. **拆卡收不回目标**：定位卡已明确「修复单另立」，而这张「另立的修复单」至今不存在。再拆成两张等于把缺口往后推一格 —— **这正是本轮要关闭的欠账**。
3. **风险已有对冲**：`design-gate.md` N6 写明「若 AC-0-2 判 FAIL（主因分散），自动切到拆卡路径，step#1 不得开工」。也就是说**最可能触发拆分的那条路径已经预先分流了**，不需要现在就拆。
4. 建单时 daemon 未报 `task_split` soft warning（4 steps / 5 files），见 §4。

## 4. 建单回执

- **task_id**: `T-1795956932379-8a5cda68`
- **建单时间**: 2026-11-29 21:38 +0800
- **状态**: `open`，`step_count=4`，`cw task show` 已复读确认
- **通道**: `cw task create --workspace-id 1`（daemon 存活；未重启）
- **权威配对（daemon 回执原文）**：
  - `workspace_id: 1`
  - `workspace_instance_id: 4baea3ff12c2ea5c`
  - `workspace_binding_id: tb-T-1795956932379-8a5cda68-4baea3ff12c2ea5c`
  - `workspace_capture_id: wc-4baea3ff12c2ea5c-2334469732`
  - `assignment_id: A-d163556567dd69325144e386`
- **Step List（daemon 回执原文）**：
  1. `[audit] rust_ext/src/daemon/workspace.rs+docs/evidence/wshang-step0-attribution.md`
  2. `[fix] rust_ext/src/daemon/workspace.rs`
  3. `[test] rust_ext/src/daemon/workspace.rs+docs/evidence/wshang-step2-module-acceptance.md`
  4. `[test] docs/evidence/wshang-step3-full-suite-acceptance.md`
- **role_contracts**: 未显式传 → daemon 注入 A' 三角色默认模板（executor / reviewer / adjudicator），与 CLI 说明一致
- **identity_policy**: 未传（不传即由 daemon 按 governed create 处理，不回退隐式默认）
- **soft warning**: 无（未触发 `task_split` 提示）
- **G6 自检（建单脚本内断言，全部通过）**：
  - `description` 首行 = `REQ-GAP | finding=T8-R-01 | ...` ✅
  - `check_items` 全部为**字符串**（4/4）✅
  - `action` 全部 ∈ `{implement, fix, test, audit}`（audit×1 / fix×1 / test×2）✅
  - `steps` 非空（4 条，每条有 `target_file` 与 `target_symbol` 或明确文字定位）✅
  - `title` 用**符号名**定位（`WorkspaceRegistry::read_conn` / `validate_owned_path`），无行号 ✅
- **建单工具留痕**: `payloads/card-desc.txt` / `payloads/card-steps.json` / `payloads/_create_card.py`
- **设计工件提交**: `0a042fc`（`docs(daemon-workspace-test-hang): 立项七件套 + 建卡回执`），11 files / +1114，**只含本卡 `.design/` 文件**；同级工作树仍有 `M deliverables/software-company/server_authority_residue_audit.json` 与 `M rust_ext/src/bin/cw_daemon.rs`，均属其他卡，未 add、未 stash、未提交

## 4a. 计划修订记录（R4 追加，2026-11-29 22:05）

**修订类型**：事实更正 + 口径显式化。**未改** `task_id`、step 数量、action 类型、target_file 白名单、AC 判据强度。
**详见** [`u05-closure.md`](./u05-closure.md)。

| 项 | 修订前 | 修订后 | 依据 |
|---|---|---|---|
| U-05（T6-02 计数） | `assumption`，判「引用不自洽」 | **`confirmed` → C-13** | 原件 `docs/evidence/t6-02-card-fix/step2-cargo-output.log.txt`（215,566 B）；我实跑六条命令一次复现 `2188 / 1863 / 0 / 1 / 47 / 324`；`grep -c '^test result:'` → **0**；`step2-summary.json` 记 `killed:true` / `returncode:1` / `kill_reason:"900s 上限"` |
| 口径陷阱 | 未记录 | 新增 U-06：T6-02 是 `--skip snapshot_state` 收集 **2188**，本卡全量 `0 filtered out` 收集 **2253**，**差 65 个**，AC-3-2 不得混用 | 同上 |
| 异常矩阵 | E1–E9 | **E1–E11**：+E10（证据路径推断错误，本卡已发生一次）/ +E11（定因实验环境设置未还原） | 主理人指出我在 E10 上踩了坑，已固化为硬规则 |
| AC-0-3 | 要求「含宿主负载说明」 | **三要素硬要求**：完整 commit hash 逐字符校验 + 命令显式含 `--test-threads=16` + 宿主负载说明；缺一即 FAIL，不得作分母 | 主理人要求 |
| H3 插桩优先级 | 列为候选之一 | **与 H1 同级，必须各出独立读数**；H3 拆三个子计时器（`owner_canonicalize` / `owner_admin_probe` / `owner_sid_lookup`） | 主理人指令 |
| 反事实实验 | 「只测不修」 | 增加**还原义务**：实验前后各记设置快照，结束后恢复并复读确认；未留还原证据则 C2 判未完成 | 主理人提醒 |
| 异常矩阵 | E1–E9 | **E1–E12**：+E10（证据路径推断错误，本卡已发生一次）/ +E11（定因实验环境设置未还原）/ +E12（口径混用：跨运行测试集合差异，U-06 形态） | 主理人提议 E12 并认可 E10/E11 |

**修订 2（2026-11-29 22:25，主理人裁决后）**

| 项 | 内容 |
|---|---|
| 卡片 description | **主理人裁决「不 revise」**。三条理由：成本远超收益 / 那句话不改变任何可执行内容 / 对账责任由主理人直接告知执行方承担。→ 卡 DB 保留过期旁注，权威口径在 `u05-closure.md` 与 `ac-map.md` R2 |
| 防误导补注 | 按主理人要求，`u05-closure.md` §5 已加显式提示块：「卡 DB description 保留过期旁注，权威口径见本文件与 `ac-map.md` R2；那四个数是真的、别再去找原件」，避免后来人只读卡 DB 而误判「这处证据缺陷没人发现」 |
| E12 入矩阵 | `design-gate.md` 新增 E12 + `ac-map.md` R2 加执行规则（同时核 `running N tests` 与 `filtered out` 两字段；只看 `passed` 会漏） |
| 执行方实例更正 | 主理人派的是 **`callwarden-alm-executor-hang`**，非我先前进发的 `callwarden-alm-executor` → 已向正确实例补发指针 |

## 4b. 计划修订记录 3（E7 scope 修订，2026-11-29 23:00）

**修订类型**：**scope 扩白名单 + AC 重写（AC-v1 → AC-v2）+ 修复方案全替换（N1–N6 → M1–M3）**
**详见** [`scope-revision-e7.md`](./scope-revision-e7.md)
**触发**：`design-gate.md` **E7** —— step#0 归因指认主因 = **H5「夹具构造期对 task DB 全量 SHA-256」**，锚点在 `dispatch.rs`，**不在原白名单**（原白名单只有 `workspace.rs`）。

### 4b.1 白名单变更

| 文件 | v1 | **v2** |
|---|---|---|
| `rust_ext/src/daemon/workspace.rs` | ✅ | ✅（构造函数侧，D+） |
| `rust_ext/src/daemon/dispatch.rs` | ❌ | **✅ 新增（核心，M1）** |
| `rust_ext/src/daemon/snapshot_state.rs` | ❌ | **⚠️ 可选**（`:113`/`:123` 生产包装 + `:9402` 测试同样付费；走 M1 则自动覆盖，可不动） |
| `rust_ext/Cargo.toml` | ❌ | ❌ **仍禁止**（AC-1-4 禁止构建剖面逃逸） |

### 4b.2 主因与修复方案变更

| | v1 | v2 |
|---|---|---|
| 主因 | H1–H4 之一（全部围绕「等待」） | **H5**（CPU 密集：每夹具 2 次全量哈希 × 1.595 GiB ÷ 8.7 MB/s） |
| 方案 | N1 插桩优先 → N2–N6 | **D+**（`workspace.rs` 改构造函数 + `#[cfg(test)]` 兜底，主理人裁决）；M1（`dispatch.rs` 缓存）**不可达**，M3 出本卡属 O-06（详见 `scope-revision-e7.md` §2.1 / §2.1bis / §3.1） |
| 关键设计约束 | — | **不得用裸 `OnceLock`**：`config.rs:695` 在 `DAEMON_ENV_LOCK` 内改 `CW_DAEMON_TASK_DB`，进程级一次性缓存会让 `default()` 返回值**依赖测试执行顺序** |

### 4b.3 AC 变更（AC-v1 作废 → AC-v2）

| AC | 变更 |
|---|---|
| AC-0-1 / 0-2 | 归因从「四类等待份额 ≥80%」→ **H5 单点核算，份额 ≥99%**（99.97%） |
| AC-0-3 | 三要素 → **四要素（+ DB size 指纹：路径 + 主库字节数 + `-wal` 字节数 + 两文件 mtime）** |
| AC-0-4 | 缩放实验 → **N/A 作废**（根因是每夹具固定 CPU 成本，与并发模型无关） |
| AC-0-5 | 保留，但插桩若移除则判 N/A |
| **AC-0-6** | **新增**：验证手段不得依赖 ambient DB 大小（干净 CI 上本 hang 不复现，跑现有套件无法证明修好） |
| AC-1-1 | 改为触及 H5 两个修复点 |
| **AC-1-4 / 1-5 / 1-8** | **新增**：禁止构建剖面逃逸 / 修正 `dispatch.rs:4020` 错误注释（**注：`dispatch.rs` 不可达 ⇒ AC-1-5 改为「若可达则必须修，本卡判 N/A 并移交 O-06」**） / `cfg(test)` 隔离验证 |
| **AC-1-7 / 1-9** | **新增（v2.5）**：防 MASKING（须留指纹契约测试）/ 防测试与生产行为分叉（须声明占位值） |
| **AC-1-6** | **N/A（v2.5）**：本卡不引入缓存，键化要求移交 O-06 |
| **AC-G3 / G4** | **新增**：`config.rs` env 隔离测试、`dispatch` authority 测试全绿 |
| AC-2-2 | ≥10× → **降为参考值，不参与判决**（v2.2 终裁；曾写 ≥50× → ≥2.5×，均因档位依赖作废） |
| AC-3-4 | ≥10× → **降为参考值，不参与判决**（v2.2 终裁） |
| AC-2-1 | **升为唯一 PASS/FAIL 判据**（`over 60 seconds` == 0，档位无关） |

### 4b.4 我对自己两处判断的更正（留痕）

| # | v1 我写的 | v2 更正 |
|---|---|---|
| 1 | `requirements-brief.md` §1「**非 CPU、非内存**」 | **错的**。实测 CPU 100% 满转。因该错前提，H1–H4 全按「等待」设计、全部被否。已在 brief §1 显式更正并注明理由（E13） |
| 2 | 事实 F3「两数据集吞吐差 14× → **争用放大**」 | **数字对，解释错**。正确：同一笔固定成本（84×375s≈31,500 线程秒）主导两次运行，故测试数多 12 倍而墙钟只差 14%。**U-01 判 refuted** |

第 3 条自我更正（更重要）：**我曾用 F3 的错解释「预先排除」了「每测试固定开销」模型——而 H5 恰恰就是那个形态**。若当时真做 AC-0-4 的缩放实验，`R≈16` 会直接指向正确答案。→ 已入 `design-gate.md` **G13** 第三条：冻结实验规则的价值在于让数据说话，不能用推理替代实验后就把实验取消。

### 4b.5 卡片写入限制（同前，未变）

`cw task` 无更新 `description` / `steps` 的子命令；`contract-revise` 要求 adjudicator 角色 + lease。→ **本次 scope 修订同样落在设计工件与本记录**，卡 DB 的 step target_file / AC 文本保持不变。**执行方以 `ac-map.md`（AC-v2）与 `scope-revision-e7.md` 为准。**

## 4c. 🔴 step#1 执行阻塞：卡 DB 的 `target_file` 无法更新（需主理人裁决，2026-11-30 01:15）

**事实（我实读代码确认，非推断）**：

`task.report` 的 changes 白名单校验，源码在 `rust_ext/src/daemon/task_collab_lifecycle.rs`：
```
let allowed: Vec<String> = target_file.split([',', ';']) ...   // target_file 支持多文件
if file_path.is_empty() || ... || !allowed.iter().any(|item| item == &file_path) {
    return Err(E_CHANGE_PATH_NOT_ALLOWED)                      // 逐项精确匹配
}
```
且整段包在 `if !changes.is_empty() { ... }` 内。

**卡 DB 现状**：step#1 的 `target_file` = `rust_ext/src/daemon/workspace.rs`（单文件，建卡时写的）。
**→ 改 `dispatch.rs` 并带 changes 报 step，必被 `E_CHANGE_PATH_NOT_ALLOWED` 拒绝。**

**我查遍了，无合法路径更新 `task_steps.target_file`**：
- 所有 `UPDATE task_steps` 语句只改 `status` / `result` / `completed_at`（`rust_ext/src/cli/task.rs:503`、`db/db_tasks.py:991/1361/1730...`）
- `cw task contract-revise` 改的是 Task Contract envelope，且要求 **adjudicator 角色 + lease + fencing-counter**（planner 无此权限）
- `cw task create --task-id` 是**创建时指定 id**，非 patch
- `cw task reopen` 只改 status

**四个选项（我给对比，主理人裁决）**：

| 选项 | 做法 | 合法性 | 审计影响 | 卡结构影响 |
|---|---|---|---|---|
| **A（我推荐）** | executor **不带 changes** 报 step（代码确认 `if !changes.is_empty()` 才校验 ⇒ 合法） | ✅ 合代码逻辑 | `change_audit` 无该 step 记录 → **审计缺口**，须以 `git show <commit>` + `wshang-step1-fix-note.md` 的「diff↔锚点」对照代替 | 无变化 |
| **B** | `cw task create --parent-id T-1795956932379-8a5cda68` 建子卡，子卡 `target_file` 含 `dispatch.rs`，step#1 实做落在子卡 | ✅ 需建单授权 | 完整（子卡正常记 changes） | 父卡 step#1 空心化，追溯链变长 |
| **C** | 请 **adjudicator 持 lease 走 `contract-revise`** 改 envelope | ✅ 但需确认它能否改 `task_steps.target_file`（我只确认它能改 envelope，**未确认能改 step**） | 完整 | 无变化 |
| **D** | 只做「夹具改造」（仅改 `workspace.rs` 三夹具） | ✅ | 完整 | 无变化，**但覆盖不到 `snapshot_state.rs:9402`** ⇒ AC-2-1 可能 FAIL。**注：此「D」≠ 最终方案 D+** —— D+ 是「改构造函数」形态，覆盖面完全不同（见 `scope-revision-e7.md` §2.1ter） |

**为什么我不推荐 D**：`snapshot_state.rs:113`（`SnapshotStateDaemon::new`）与 `:123` 是**生产包装构造函数**，测试 `:9402` 经它们调 `WorkspaceDaemonState::with_data_root`。只改 `workspace.rs` 的三个夹具 ⇒ **`snapshot_state` 那条测试仍付全量哈希**，AC-2-1（`over 60 seconds` == 0）**可能仍 FAIL**。**M1 是必需的，不是可选的**（主理人 2026-11-29 已确认此结论）。

**为什么我仍推荐 A 而非 B**：
1. 代码已确认「不带 changes 报 step」是**合法**的（不是绕过，是 API 设计允许）
2. 降幅已降为参考，**判决只靠 AC-2-1**，不依赖 `change_audit`
3. `git commit` 本身是不可篡改的改动记录；`wshang-step1-fix-note.md` 承载「diff ↔ 主因锚点」映射
4. B 会让卡结构变复杂（父卡 step#1 空心），且子卡的 REQ 追溯需重新挂

**⚠️ 选项 A 的前置条件（须主理人确认）**：**reviewer 必须接受「git diff + 证据文件」作为 `change_audit` 的等价证据**，不得因缺 `change_audit` 记录判「无法验证越界」→ BLOCKED。这条我会写进 `contracts.md` C3 的校验归属。

**未决**：等主理人裁决 A/B/C/D。**在裁决前 step#1 不得开工**（否则要么被 daemon 拒、要么产生无审计改动）。

---

## 5. 认领与验收流程

1. **executor 开工第一步**：`git rev-parse HEAD` 实读，把开工 HEAD 写进 `wshang-step0-baseline-module.log` 的头部；`git status --short` 快照留档。**不得沿用本文件的 `e0c1ff3`**（其他卡持续提交，见 `design-gate.md` E4）。
2. executor 认领 #0 → 插桩 + baseline + 缩放 + 反事实 → 出归因表 → 报 step#0。**若 AC-0-2 FAIL 或主因越界，立即停步回 planner，不改口径、不扩白名单。**
3. 主理人核 §2 放行边通过后，才派 #1（fix）。#1 完成后走 reviewer 独立 verdict。
4. #2 / #3 由 tester 按 `ac-map.md` 与六条件判据验收；`wshang-step3-full-suite-acceptance.md` 的解锁三要素是本卡对下游（泄漏复验卡）的唯一交付物。
5. 最终 `task.apply` + `task.close` 按 governance 流程，由 adjudicator 按本人身份与投影指定的 lease role 处理。

## 6. 明确不做（防扩卡）

- 不重开 / 不 supersede 定位卡 `T-1795895017560-df957d88`（closed）。
- 不重开 / 不 supersede 泄漏定位卡 `T-1795911337314-9cb49918`（closed）。本卡只产出其**前置放行证据**，不复验泄漏、不下泄漏结论。
- 不改 `docs/evidence/t8r01-*` 任何原件。
- 不碰 last-gasp 卡 `T-1795945067436-04adf1c4` 的在途改动（`rust_ext/src/bin/cw_daemon.rs`、`rust_ext/src/daemon/last_gasp.rs`、`rust_ext/src/daemon/mod.rs`）；不 `git add .` / `-A` / `stash`。
- 不改 `rust_ext/Cargo.toml`（插桩用 env 开关 + `AtomicU64` 承载；若判断必须新增 cargo feature → 停步回 planner，见 `contracts.md` U-04）。
- 不做环境级「修复」（Defender 排除项 / RAM disk / 全局提 `RUST_TEST_THREADS` / `#[ignore]` 屏蔽慢测试）。
- 不改测试断言语义、不减测试数量。
- 不重启 daemon。

## 7. 交付工件清单（绝对路径）

| 工件 | 路径 |
|---|---|
| 需求简报（R0） | `C:\git_work\callwarden\.design\daemon-workspace-test-hang\requirements-brief.md` |
| 思维导图（R1） | `C:\git_work\callwarden\.design\daemon-workspace-test-hang\mindmap.md` |
| 流程图（R1，含异常分支） | `C:\git_work\callwarden\.design\daemon-workspace-test-hang\flowchart.md` |
| 符号锚定（R2） | `C:\git_work\callwarden\.design\daemon-workspace-test-hang\symbol-anchor.md` |
| Contract 卡片（R3） | `C:\git_work\callwarden\.design\daemon-workspace-test-hang\contracts.md` |
| 设计门禁四件套（R3） | `C:\git_work\callwarden\.design\daemon-workspace-test-hang\design-gate.md` |
| AC 映射 | `C:\git_work\callwarden\.design\daemon-workspace-test-hang\ac-map.md` |
| 任务图与回执（R4，本文件） | `C:\git_work\callwarden\.design\daemon-workspace-test-hang\task-map.md` |
| 建单载荷 | `...\payloads\card-desc.txt`、`card-steps.json`、`_create_card.py` |
