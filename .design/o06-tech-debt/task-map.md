# O-06 验证期技术债收口 — 任务图（R4）

| 项 | 值 |
|---|---|
| feature | o06-tech-debt |
| R 阶段 | R4（建单） |
| 生成时间 | 2026-11-30 02:35 +0800 |
| 依据 HEAD | d028e60 |
| task_id | 建卡后回填（见 §6 映射表） |

## 1. 步骤总表（7 步）

| step | action | target_file 白名单（逗号分隔） | target_symbol | 一句话目标 | blocked-by |
|---|---|---|---|---|---|
| #1 | fix | rust_ext/src/daemon/task_collab_lifecycle.rs, rust_ext/src/daemon/task_collab_tests_core.rs | handle_task_report | 白名单 split 加入 `'+'` + 三例单测 | — |
| #2 | fix | rust_ext/src/daemon/task_loop/next_action.rs, rust_ext/src/daemon/task_loop/next_action_test.rs | evaluate_next_action_inner | 规则 6 对 applied+adjudicator 豁免 + 四例单测 | — |
| #3 | fix | rust_ext/src/daemon/config.rs, rust_ext/src/daemon/workspace.rs | DAEMON_ENV_LOCK | F9：锁 pub(crate) 共享，TempTaskDbEnv 持有 | — |
| #4 | fix | rust_ext/src/daemon/dispatch.rs | DaemonState::default | 指纹 2→1 去重 + :198 注释订正（第 3+4 项合并） | #3（共享 env 锁） |
| #5 | fix | rust_ext/src/daemon/workspace.rs | wshang_probe | 探针整体移除（模块 + 14 调用点 + 后台线程） | #3（同文件串行） |
| #6 | fix | .design/daemon-workspace-test-hang/ac-map.md | AC-1-7 | adj-01：v2.7 版本化勘误冻结名 | — |
| #7 | test | docs/evidence/o06-acceptance.md（new） | DaemonState::default | 全量回归 + 六步证据汇总 | #1..#6 全部 |

文件所有权（相交范围串行放行）：
- `workspace.rs`：#3 与 #5 相交 → 串行（#3 先）
- `dispatch.rs`：仅 #4
- `task_collab_lifecycle.rs` / `task_collab_tests_core.rs`：仅 #1
- `next_action.rs` / `next_action_test.rs`：仅 #2
- `config.rs`：仅 #3
- `ac-map.md`：仅 #6
- `docs/evidence/o06-acceptance.md`：#1-#6 各自追加段落，#7 汇总（追加型共享，无冲突）

## 2. 步骤契约（每步验收标准，可测）

### step#1 — C-O6-1 白名单分隔符（第 1 项）

方案已按证据冻结：split 集合 `[',', ';']` → `[',', ';', '+']`。证据：DB 37 行 `+` 声明（22 closed 任务）/ 0 混用 / 0 单文件名含 `+` / 仓 0 `+` 文件名。

验收标准：
1. task_collab_lifecycle.rs:285-286 split 集合含 `'+'`；:311 精确相等语义不变。
2. 新增单测（task_collab_tests_core.rs，沿用 handle_task_report 夹具）三例：
   - `a.rs,b.rs` 声明 → 两文件 report 均通过；
   - `a.rs+b.rs` 声明 → 两文件 report 均通过（缺陷修复本体）；
   - 单文件常规名声明 → report 通过（无回归）。
3. 已知限制钉测试：单文件名含 `+`（如 `c++.rs`）会被拆分导致不匹配——测试注释 + 证据写明。
4. `cargo test --lib daemon::task_collab` 全绿。
5. 产物 docs/evidence/o06-acceptance.md：diff + 测试原文。

禁区：不改 :311 匹配语义（不得放宽为前缀/通配）；不动其他校验分支；不改 E_CHANGE_PATH_NOT_ALLOWED 错误码。

### step#2 — C-O6-2 applied_pending_close 豁免（第 2 项）

机制（实读）：next_action.rs:1763-1770 规则 6 先于规则 11；applied + active lease → WAITING/WAIT；而 close 需要 adjudicator 持有该 lease → 被引导等自己的 lease，next_action 永远循环（直接 close RPC 可绕过，上一卡即手工 close）。

验收标准（豁免条件收窄为**两条件同时成立**：`task_status=="applied"` 且 `active_lease_role=="adjudicator"`）：
1. 新增单测（next_action_test.rs）四例：
   - applied + adjudicator lease → 规则 11 结果（非 WAITING）；
   - applied + 非 adjudicator lease → 仍 WAITING；
   - 非 applied（如 in_progress）+ adjudicator lease → 仍 WAITING（规则 6 对非 applied 不变）；
   - applied + 无 lease → 规则 11 结果（原路径不变）。
2. 若既有测试断言旧行为（applied+lease→WAITING）：属行为变更本意，改测试须在证据中逐条声明。
3. `cargo test --lib daemon::task_loop` 全绿。
4. 产物：diff + 四例原文 + 豁免条件说明。

禁区：豁免不得放宽到非 applied；不改 wait_outcome / active_lease_role 语义；不动 lease 过期逻辑。

### step#3 — C-O6-3 F9 锁共享（可选第 1 项，step#4 前置）

现状（实读）：config.rs:536 `static DAEMON_ENV_LOCK` 在 `mod tests`（:520 起）内，模块私有；workspace.rs TempTaskDbEnv 无法持有 → 跨模块 env 竞态（U-08）。

验收标准：
1. DAEMON_ENV_LOCK 移至 `#[cfg(test)] pub(crate)` 可达位置；IsolatedDaemonEnv 与 TempTaskDbEnv 共用。
2. TempTaskDbEnv 持锁覆盖 guard 全生命周期（RAII）。
3. 两处 doc comment 写明「不可嵌套获取」（Mutex 非重入，嵌套死锁）；新增单测：两 guard 顺序（非嵌套）获取不死锁。
4. config.rs 既有 IsolatedDaemonEnv 测试全绿（含 test_apply_env_overrides_task_db）；`cargo test --lib daemon::config` 与 `daemon::workspace` 全绿。
5. 纯 test 改动：`cargo build --lib` 后 rlib `grep -a DAEMON_ENV_LOCK | wc -l` == 0。
6. 产物：diff + 锁所有权说明。

禁区：不改 IsolatedDaemonEnv 语义；不引入生产可见锁；不引入 OnceLock 指纹缓存（U-08 已否决，属算法卡决策面）。

### step#4 — C-O6-4 指纹 2→1 去重 + 注释订正（第 3+4 项合并）

现状（实读）：dispatch.rs:209-221 `default()` → `authority_id_from_env()`:216（内部 :3070）+ `task_db_fingerprint_from_env()`:218 各一次全量 SHA-256；`authority_id_from_env` 全仓仅 `default()` 一个调用者。1.6 GiB 生产启动实测 187s。

验收标准：
1. `default()` 内 `task_db_fingerprint_from_env()` **恰好 1 次调用**；authority 从算出的指纹构造；保留 `CW_DAEMON_AUTHORITY_ID` pin 短路——pin 态改前 1 次 / 改后 1 次；unpinned 态 2→1。
2. :198-199 注释订正为与实现一致：sha256(主库与 -wal 规范路径、存在标志、长度与**全文件内容**)（O(size)），删去 O(1) 表述。
3. 行为等价测试（临时**小** task DB 文件，防 1.6 GiB 撞 watchdog；必须在 step#3 共享锁内）：`default().task_db_fingerprint == task_db_fingerprint_from_env()` 且 `default().authority_id == authority_id_from_env()`，有/无 pin 各一轮。
4. 结构证据：diff 显示 default() 路径仅一次指纹调用。
5. `cargo test --lib daemon::dispatch` 全绿（62 既有测试不降）。
6. 产物：diff + 等价测试原文。

禁区：不改指纹算法与 authority_id 派生格式（host/platform/user/fingerprint 逐位不变）；不改 pin 短路；不动 :3093-3148 实现；不引入 OnceLock/全局缓存。

### step#5 — C-O6-5 wshang_probe 整体移除（第 5 项）

定性（实读）：:596 `pub mod wshang_probe` 非 cfg 门控；14 调用点 :860/:879/:941/:969/:974/:978/:990/:1630/:1671/:1829/:1935/:2373/:2394/:2484 全在非 test 编译路径（`mod tests` 起于 :5010）→ cfg(test) 门控**编译不可行**，修复 = 整体移除。

验收标准：
1. 删除模块全部代码（含后台输出线程与 CALLWARDEN_WSHANG_PROBE env 读取）、14 调用点及其专用注释。
2. 上一卡 D+ 修复 `base_for_test_or_prod`（:2349-2366）**保留不动**。
3. docs/evidence/ 历史证据只读不删。
4. 源码 `grep -rn wshang_probe rust_ext/` == 0。
5. `cargo build --lib` 成功；重建 rlib `grep -a -o wshang_probe | wc -l` == 0（附命令原文与重建时间戳；同时闭合 OPEN-3 的 143 存疑）。
6. `cargo test --lib daemon::workspace` 全绿且 passed ≥ 185（不新增 #[ignore]）。
7. 与 #3 相交本文件，串行（blocked-by #3）。
8. 产物：删除清单 + rlib 验证原文。

禁区：只删插桩行，不顺带改 read_conn/init_conn/属主探测业务语义；不动 D+ 分支；不改 docs/evidence。

### step#6 — C-O6-6 adj-01 勘误（可选第 2 项）

事实（实读）：ac-map.md:294/:463 冻结名 `test_task_db_fingerprint_contract` 不存在；实际名 `task_db_fingerprint_is_nonempty_hex_when_env_set`（workspace.rs:5076）。

验收标准：
1. 按该文件 v2.x 惯例加**版本化勘误**（v2.7+）：两处测试名改为实际名；勘误段注明原冻结名、理由（从未存在，实读 :5076）、时间。
2. v2.3-v2.6 历史原文保留，不篡改版本记录。
3. grep ac-map.md 中 `test_task_db_fingerprint_contract` 仅允许出现在勘误「原值引用」。
4. 纯文档：git status 仅 ac-map.md；零源码变更。
5. 产物：勘误 diff。

禁区：不改其他 AC 判据强度；不改 task_id/verdict 引用；不动其他段落语义。

### step#7 — C-O6-7 全卡收口回归

验收标准：
1. `cargo test --lib` 全量：filtered out == 0、failed == 0、计数闭合 passed+failed+ignored == 收集数；结果行原文整行摘录。
2. `grep -c 'has been running for over 60 seconds'` == 0（上一卡已清零，不得回退）。
3. 全量墙钟与上一卡 closed 基线同阶或更优，附宿主负载说明。
4. C-O6-1..C-O6-6 逐项 PASS/FAIL 汇总表 + 证据指针，统一落 docs/evidence/o06-acceptance.md，无空值无孤值。
5. blocked-by #1..#6 全部有回执才可开工。

红线：不做指纹算法语义变更；不重验内存泄漏；不对 T6-02 泄漏下结论。全量出现新 fail 判 FAIL 回 planner，不得以「与本项目无关」豁免。

## 3. 门禁四件套

### 3.1 方案对比（每处有分叉的 step ≥2 案）

**step#1（第 1 项）**：
- **方案 A：split 加入 `'+'`（采纳）**。优点：向后兼容 37 行历史声明；零文件名冲突（四重证据）；改动一行 + 三例测试。缺点：未来单文件名含 `+`（如 `c++.rs`）声明会被拆分——已知限制，测试钉住。失效模式：若未来出现大量 `+` 文件名，该方案退化 → 届时改显式报错方案。
- **方案 B：逗号唯一分隔符 + `'+'` 显式报错指引（否决）**。优点：不引入 `+` 分隔语义、保留 `+` 文件名支持。缺点：37 行历史声明若 reopen 仍不可用；报错只在 report 时（卡已建）才暴露；与「`+` 是既成历史写法」的实证相悖（历史用法被永久判死）。否决理由：方案 A 有四重证据支撑且兼容存量，B 的收益（`+` 文件名支持）在当前仓为纯理论（0 个此类文件）。

**step#5（第 5 项）**：
- **方案甲：整体移除（采纳）**。优点：真代码卫生；rlib 零残留可验证；诊断使命已归档。缺点：diff 触及 11 个生产函数（虽只删插桩行）；须全量回归。失效模式：若删除引入编译错误 → 逐点回查 14 调用点清单。
- **方案乙：`#[cfg(test)]` 门控（否决，不可行）**。14/14 调用点在生产编译路径，门控直接编译失败——实读否决，非权衡否决。
- **方案丙：cargo feature 门控（否决）**。为一个已归档的诊断工具引入长期 feature 维护面，收益为零。

**step#4（第 3+4 项）**：
- **方案甲：default() 内单次计算 + 参数化 authority 构造（采纳）**。见 §2 step#4。失效模式：pin 短路语义被破坏 → 行为等价测试两态覆盖。
- **方案乙：OnceLock 全局缓存（否决）**。U-08 已论证：裸 OnceLock 跨模块竞态、永久污染错路径指纹；键化缓存的两条判据（键含路径、键不含 size/mtime）属算法卡（OPEN-1）决策面。
- **方案丙：算法改 O(1)（拆出，不进本卡）**。语义决策（指纹含义 + authority_id 碰撞面），主理人已裁单独立卡。

### 3.2 被否决方案汇总

| 方案 | 否决理由 | 证据 |
|---|---|---|
| step#1 方案 B（逗号唯一 + 报错） | 存量 37 行 `+` 声明被永久判死；收益纯理论 | DB 直查 37/0/0/0 |
| step#5 方案乙（cfg 门控） | 编译不可行（14/14 生产调用点） | 实读 :596-:2484 vs mod tests :5010 |
| step#5 方案丙（feature 门控） | 为归档工具引入长期维护面，零收益 | 同上 |
| step#4 方案乙（OnceLock 缓存） | 跨模块竞态永久污染（U-08） | ac-map.md U-08 / config.rs:694 |
| step#4 方案丙（O(1) 算法） | 语义决策，超派工范围 | §8bis.3、派工单第 3 项 |

### 3.3 异常场景矩阵（8 类）

| # | 场景 | 影响 | 防线 |
|---|---|---|---|
| E1 | step#1 后含 `+` 文件名单文件声明 | 白名单拆分 → report 被拒 | 已知限制，测试钉住 + 证据写明；错误信息回显整串 |
| E2 | step#2 豁免误伤非 applied 状态 | 规则 6 失效 → 并发抢跑 | 豁免双条件（applied + adjudicator）；四例单测含反例 |
| E3 | step#2 既有测试断言旧行为 | 测试红 | 行为变更本意，证据逐条声明，非偷改 |
| E4 | step#3 Mutex 嵌套获取 | 死锁 | doc 约束 + 顺序获取单测；IsolatedDaemonEnv/TempTaskDbEnv 不嵌套使用 |
| E5 | step#4 新测试撞 1.6 GiB 真库 | 单测 30-60s 撞 watchdog | 临时小文件（沿用上一卡 AC-1-7 L1 设计）+ step#3 共享锁 |
| E6 | step#4 破坏 pin 短路语义 | authority_id 行为分叉 | 两态（有/无 pin）行为等价测试 |
| E7 | step#5 删除波及 D+ 分支 | 上一卡修复回退 → hang 复现 | D+ 分支（:2349-2366）白名单保护 + passed ≥185 基线 |
| E8 | step#7 全量新 fail | 回归 | 判 FAIL 回 planner；不得豁免；60s 计数必须保持 0 |

### 3.4 未决项三态

见 requirements-brief.md §6（OPEN-1/2/3 = open；A-1 = assumption；C-1..C-5 = confirmed）。摘要：
- OPEN-1（算法选型）：不阻塞本卡；后续独立卡。
- OPEN-2（契约文档债）：不阻塞；建议后续文档卡。
- OPEN-3（143 计数）：step#5 重建 rlib 时闭合。
- A-1（closed 任务不 reopen）：方案 A 已覆盖 reopen 场景，assumption 降级不影响。

## 4. 回滚与 owner

- 每步独立 commit， revert 单步不影响其他步（唯一耦合：#3→#4/#5 的锁与文件相交，回滚 #3 须同时回滚 #4/#5）。
- 设计 owner：callwarden-alm-planner-hang；执行 owner：建卡后由主理人派工。
- 证据位置：docs/evidence/o06-acceptance.md（各 step 追加段落）+ 各 step 产物原文。

## 5. 基线

- 设计依据 HEAD：d028e60（0594d07 + 2 docs commits）。
- executor 开工纪律：`git rev-parse HEAD` 重读并把开工 HEAD 写进证据；pin baseline + 独立 worktree 或树外 CARGO_TARGET_DIR（上一卡纪律沿用）。

## 6. 追溯映射（唯一映射表，其他文件引用此处）

| 设计元素 | step | task_id | 状态 |
|---|---|---|---|
| O-06（整卡） | #1-#7 | **T-1795994945584-2df14b8c** | 已建（2026-11-30 02:4x，workspace_id=1，instance 4baea3ff12c2ea5c） |

> 回填纪律：建卡回执中的 task_id 回填此处；后续任何文件引用 task_id 一律指向本表，不另建副本。
> 建卡回执要点：step_count=7；workspace_binding_id=tb-T-1795994945584-2df14b8c-4baea3ff12c2ea5c；daemon 软提示「7 steps / 7 files 可考虑 task_split 父子树」——不阻断，本卡各步即单一债务项，保持平铺。
