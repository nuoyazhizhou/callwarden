# O-06 独立评审报告 · T-1795994945584-2df14b8c（验证期技术债收口）

| 项 | 值 |
|---|---|
| 结论 | **PASS**（0 blocker / 2 suggestion / 5 nit，全部非阻塞） |
| verdict_id | `V-f5b575cfbdd17624a6fb8a21`（event 966，`replayed:false`） |
| phase | `blind_first_pass` |
| view_manifest_hash | `535a5fa7ab0eee3a00f16cc7be78fcbac38a601813b8f65b27a673f1e40e879d`（`get_role_view` 现场取得，stage=blind） |
| snapshot_id | `9eedbc31935f4605`（`workspace.list` 现场重取；证据文档所引 `41d0c644f6146662` 为上一卡旧值） |
| lease | `L-736e4ba91a752ce2`（reviewer，fencing=1，已释放 @1796024757） |
| 评审身份 | agent-wshang-reviewer / inst-wshang-reviewer-20261130-o06-r1 / sess-wshang-reviewer-20261130-o06-r1 / claude-sonnet-4-5 / reviewer（与 executor `callwarden-alm-executor-hang` / `cwalm-exec-inst-hang-s0-01` / `cwalm-exec-sess-hang-s0-01` 零交集，`check_session_separation`=OK） |
| 评审基线 | git HEAD `4e6a968`（`git rev-parse` 实读）；基线 `d028e60` |
| 提交链 | O-06 七提交：`1a1c2b6`→`4844632`→`c4845e0`→`145d0a9`→`8dec861`→`f32ff90`→`4e6a968`；交错 3 个非本卡提交（`10c2012`/`b444ccf`/`c120d91`，其他角色证据/矩阵文件，未触本卡白名单） |
| 治理终态 | `workflow_status=adjudication_pending`、`review.state=passed`（findings_count=7）、next_role=adjudicator；apply/close 属 adjudicator 职权（本评审 forbidden path） |

## 一、独立复算证据（不采信任何报告结论）

1. **逐提交 diff 逐 hunk 核对**（7 提交全部只触白名单文件）：
   - step#0 `1a1c2b6`：`task_collab_lifecycle.rs:286` split 集合 `[',',';']`→`[',',';','+']`，注释同步；`:311` 精确相等与 `E_CHANGE_PATH_NOT_ALLOWED` 未动；测试 +208（5 例）。
   - step#1 `4844632`：`next_action.rs` 规则 11 分支内豁免（`active_lease_role` 前置检查），`wait_if_active_lease`/`active_lease_role` 函数本体零改动；测试 +85（4 例）。
   - step#2 `c4845e0`：`config.rs` 锁上移为 `#[cfg(test)] pub(crate) mod test_env_lock` 内 `pub(crate) static`；`workspace.rs` `TempTaskDbEnv` 增 `_lock` 字段 RAII + 双向顺序获取单测。
   - step#3 `145d0a9`：`dispatch.rs` `default()` 经 `authority_and_fingerprint_from_env` 单次哈希；`authority_id_from_fingerprint` 保持 pin 短路逐位同原实现；`:198-201` 注释订正 O(size)；+3 测试。
   - step#4 `8dec861`：`workspace.rs` −292 行，逐 hunk 核对删除行均为插桩行与注释（`read_conn`/`open_with_flags`/`CheckTokenMembership` 等业务行原样）。
   - step#5 `f32ff90`：ac-map v2.7 勘误，仅两处测试名 + 版本头 + 勘误节。
   - step#6 `4e6a968`：证据文档追加。
2. **全量日志独立复算**（`%TEMP%/wshang/o06_s6_full_suite.log`，192,960 B）：`running 2278 tests`；`test result: ok. 2277 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out; finished in 76.84s`；行级 `... ok` 计数 **2277 == passed**（排除「watchdog==0 但测试没跑」的假绿）；`FAILED`=0；watchdog `grep -c` = **0**；唯一 ignored 为既有 `daemon::fs_handlers::tests::r2_full_build_probe`；**13 个新测试（step#0 五 + step#1 四 + step#2 一 + step#3 三）全部在日志中且 ok**。
3. **计数算术闭合**：上一卡 closed 时 2264 passed / 1 ignored（2265 collected）；本卡新增 13 测试 ⇒ 2277 passed / 1 ignored（2278 collected），与日志逐位一致。
4. **产物 grep 独立重跑**（`%TEMP%/cw_o06_s0_target/debug/`，rlib 构建于 15:17:50，晚于全部源码 mtime）：
   - `wshang_probe`：rlib **0**、cdylib **0**；
   - `DAEMON_ENV_LOCK`：rlib **0**、cdylib **0**；
   - `ZZZ_CFG_TEST_MARKER`：rlib **0**；
   - 正向对照：`base_for_test_or_prod`=**4**、`callwarden`=**605819** —— 证明上述 0 是真零而非 grep 失效。
5. **源码零残留**：`grep -rn "wshang_probe\|CALLWARDEN_WSHANG" rust_ext/src/` = 0 命中。
6. **env 改写点全仓审计（U-08 闭合）**：`set_var/remove_var` 全部站点中，指纹相关键（`CW_DAEMON_TASK_DB`/`HOME`/`USERPROFILE`）的改写点只有三处——`config.rs::IsolatedDaemonEnv`、`workspace.rs::TempTaskDbEnv`、`dispatch.rs::TempTaskDbEnvGuard`——**全部持共享锁**；`last_gasp.rs`/`session_store.rs` 改的是无关键；`cw_daemon.rs` 属独立 bin 编译单元不与 lib 测试同进程。
7. **白名单一致性**：`git status` 本卡零残留（唯一 M 为其他会话的 `deliverables/...audit.json`，本卡未触碰）；7 提交触及文件 ⊆ 卡片白名单。
8. **建单侧一致性（额外发现）**：`task_collab.rs:684` `task_create_contract_envelope` 基线即按 `[',',';','+']` 拆分 target_file——即建单侧早已认 `'+'`，只有 report 侧校验不认；step#0 修复后两侧一致。全仓仅此两处 target_file split 站点，无漏改。

## 二、覆盖矩阵

| step | 改动点 | 调用方/影响面 | 覆盖 | 缺口 |
|---|---|---|---|---|
| #0 | split 加 `'+'`（:286） | report 白名单校验（全部 task report 流） | 5 单测走真实建单→claim→report 链：逗号正例、`'+'` 本体、单文件无回归、文件名含 `+` 已知限制钉、白名单外精确拒绝钉；全量 2277 含 5 例 | 单文件名含 `+` 为方案 A 既定代价（测试钉住，仓内 0 个此类文件） |
| #1 | 规则 6 豁免（applied+adjudicator） | next_action 规则 11 分支（applied→close 引导） | 4 例覆盖全部可达行为变化；多 lease 分歧不可能（豁免与等待同用 `active_lease_role`，`ORDER BY id ASC LIMIT 1`） | applied+adjudicator+合同缺失边经生命周期不可达（fail-closed BLOCKED，未单测） |
| #2 | F9 锁共享 | config/workspace/dispatch 三模块测试 env 改写 | 全量套件实证无死锁（2277 passed / watchdog 0）；rlib/cdylib 双零残留；双向顺序单测 | 嵌套获取死锁未测（Mutex 非重入语义保证） |
| #3 | default() 2→1 + :198 注释 | 生产启动路径 + 全部 `DaemonState::default()` 调用 | 2 个逐位等价测试（pin/unpin）+ include_str 结构断言（恰好一次）；dispatch 98→101 | 无（pin 态/unpinned 态均覆盖） |
| #4 | wshang_probe 移除 | 14 个生产调用点（read_conn/init_conn/属主探测等） | 逐 hunk 核对删除行；源码/rlib/cdylib 三层零残留（正向对照）；D+ 分支保留确认；workspace 187 ≥ 185 | 无 |
| #5 | ac-map v2.7 勘误 | AC-1-7 判据引用 | 旧名仅存勘误原值引用；判据强度不变；历史版本零改动 | 无 |
| #6 | 全量回归 | 全 crate | 日志独立复算（见上）；算术闭合；新测试全在日志 | 日志缺命令行/cwd 头部（F7） |

## 三、Findings（7 条，全部非阻塞）

- 🟡 **F1 [adjacent]** `rust_ext/src/daemon/workspace.rs:2054-2057`（`base_for_test_or_prod` doc）——注释仍写 `default()` 每次被调「**2 次**」（`authority_id_from_env` 内一次 + 字段一次）；step#3 后实为 **1 次**。证据：`dispatch.rs:210-232` 实读 + diff。executor 已自报；因 step#4 禁区「不动 D+ 分支」未改属正确取舍。建议：docs-only 微提交或并入 OPEN-1 算法卡时顺手订正。
- 🟡 **F2 [adjacent]** `rust_ext/src/daemon/workspace.rs:4781-4783`（AC-1-7 契约测试 doc）——称 `task_db_fingerprint_from_env()`「在本 crate 内**再无测试覆盖**」；step#3 后 dispatch 3 个等价测试已覆盖 `default()`→指纹路径。与 F1 同源，一并订正。
- 💭 **F3 [in_scope]** `workspace.rs:4801-4808`——旧 AC-1-7 测试的 L2 grace-skip 在共享锁落地后**实质不可达**（IsolatedDaemonEnv 与 TempTaskDbEnv 同锁，竞态窗口闭合）；doc 仍以进行时描述该竞态。无害纵深防御，保留合理，doc 可补一句「C-O6-3 后已由共享锁闭合」。
- 💭 **F4 [adjacent]** `ac-map.md:430`——行内「v2.7 更正」标注在基线 `d028e60`/`0594d07` 即存在（上游卡时代），早于本卡正式 v2.7，一名两义。pre-existing、非本卡引入，不阻塞。
- 💭 **F5 [in_scope]** `dispatch.rs:5470-5496`——`PinEnvGuard` 不自带锁，正确性靠 doc 约定「须在 TempTaskDbEnvGuard 锁窗口内使用」；当前两测试用法正确（先 `_env` 后 `_pin`）。类型不强制，未来误用会 flaky；建议加 `_lock` 字段。
- 💭 **F6 [in_scope]** `workspace.rs:5118-5151`——顺序锁测试为双向各**一次**顺序获取，无压力循环、无显式超时（靠 libtest 60s watchdog 兜底）。对「顺序获取不死锁」命题充分；「嵌套获取死锁」由 Mutex 非重入语义保证、未测（也不易测）。
- 💭 **F7 [adjacent]** `%TEMP%/wshang/o06_s6_full_suite.log`——日志以 `running 2278 tests` 开头，缺 cargo 命令原文与 cwd 头部。计数已独立复算，证据强度可接受；建议后续沿用上一卡 `wshang-*.log` 惯例附命令与环境。

## 四、未覆盖路径

1. applied + adjudicator lease + adjudicator lineage contract 缺失的组合：经正常生命周期不可达（applied 必经 adjudicator accept，accept 需合同）；若人工造库进入该态，新行为为 fail-closed `BLOCKED`（原为 WAITING）——方向安全，未单测。
2. 多 active lease（同任务同时存在 implementer+adjudicator lease）：`active_lease_role` 取 `id ASC LIMIT 1`，豁免与等待同源，无分歧面；未单测（需要违反 lease 互斥才能构造）。
3. Mutex 嵌套获取死锁：由语义保证，未测。
4. 单文件名含 `+` 的白名单声明：已知限制，测试 #4 钉住拒绝行为；仓内 0 个此类文件，零实际影响。
5. 生产 1.6 GiB 真库的启动耗时实测：本卡未重测（等价测试用临时小库）；收益推断自「2→1 次 O(size) 哈希」，属参考值。
6. `cw_daemon.rs` bin 的 env 改写（NOTIFY_SOCKET 等）：独立编译单元，不与 lib 测试同进程，未纳入审计面。
7. daemon workspace 行 `git_head_commit_sha` 停在 `4844632`（陈旧捕获）而 git HEAD 为 `4e6a968`：快照代数标记不携带文件内容，本评审以 git HEAD 直接核验代码，未依赖该字段。

## 五、3 处 executor 自报不确定点裁定

1. **锁为 mod 包裹而非裸 static**：属实且**必要**——裸模块级 `#[cfg(test)] pub(crate) static` 的符号名会进生产 rlib 的 rmeta 符号名表（executor 以 `ZZZ_CFG_TEST_MARKER` 对照实验定位；我独立复验 `DAEMON_ENV_LOCK`/`ZZZ_CFG_TEST_MARKER` 均 0、正向对照非零）。接受。
2. **D+ 分支 doc 注释过时**：属实（`:2057` 仍写「2 次」）。因禁区「不动 D+ 分支」未改是正确取舍；记 F1，非阻塞。
3. **等价测试无 grace-skip**：**不需要**——测试自设 `CW_DAEMON_TASK_DB` 指向临时小文件（L1 模式，无 HOME 回退路径），且共享锁已闭合跨模块竞态（我全仓审计确认指纹相关键改写点全部持锁）；若锁异常，watchdog 60s 兜底可见失败而非静默。接受。

## 六、5 个评审重点核验

1. **plus_sep_fixture 语义**：夹具走真实链路（建单声明 target_file → register executor → claim → handle_task_report），断言落 `change_audit` 行数与 `E_CHANGE_PATH_NOT_ALLOWED` 负向钉——不是绕过校验的空壳测试。通过。
2. **五测试覆盖完整性**：step#0 交 5 测试（任务书要求 3 例，超出）；step#1 交 4 测试（任务书要求 4 例）。第 5 场景分析：过期 lease ≡ 无 lease（例 4 覆盖）；多 lease 分歧不可能（同源查询）；合同缺失边不可达且 fail-closed。无覆盖缺口。通过。
3. **`_lock` 命名**：Rust 惯例（保留 RAII guard 且压制 dead_code lint），字段实际承载锁生命周期，doc 已说明。接受。
4. **rmeta 符号泄漏实验沉淀**：已沉淀两处——证据文档 §step#2「rlib 零残留验证（含一次方案修正）」全记录 + `config.rs` `test_env_lock` mod doc 注释。通过。
5. **step#2 双向各一次无压力循环**：属实的测试形态；对命题充分（F6 记 nit）。接受。

## 七、需 planner/adjudicator 判的事项（不阻塞本卡）

1. OPEN-1（指纹算法 O(size)→O(1) 语义决策）——维持 open，独立卡。
2. OPEN-2（windows-wsl-daemon-coexistence-contract.md 文档债）——维持 open。
3. F1/F2 两处注释陈旧——建议随 OPEN-1 卡或 docs-only 微提交处理。
4. daemon workspace 行 git_head 陈旧（`4844632` vs HEAD `4e6a968`）——快照轮换机制问题，非本卡范围，供主理人参考。

## 八、评审独立性声明

本评审由 `callwarden-alm-reviewer-hang`（agent-wshang-reviewer / inst-wshang-reviewer-20261130-o06-r1 / sess-wshang-reviewer-20261130-o06-r1）独立完成，与 executor（callwarden-alm-executor-hang / cwalm-exec-inst-hang-s0-01 / cwalm-exec-sess-hang-s0-01）会话与实例零交集（`check_session_separation`=OK）。全程未修改任何生产/测试/设计文件，未 apply/close，未建整改单；报告为本文件（派工指定的结构化评审交接产物）。
