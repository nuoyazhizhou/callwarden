# T-1796090376982-888a4f2c · Phase 4 验收取证汇总（contract r3，AC-1..AC-6）

- 取证角色：tester（agent_id `tester-supersede-accept-01`，session `sess-tester-888a4f2c-7514b525`）
- 取证时间：2026-12-01 04:25–05:00 +0800（epoch 1796099100–1796100800）
- 基线：contract r3（`TC-T-1796090376982-888a4f2c` rev 3）；实施提交链 7971fdb/1e9c11d/e513e5b/2e8d991（HEAD `2e8d991a67d56cd183947b2f1e19dface4a0ed08`）
- 总判定：**AC-1..AC-6 全部 PASS；GAP 1 条（info 级，不阻塞）；BLOCKED 0 条**

## 一、逐 AC 六条件判定结论表

六条件：① run/code revision 一致 ② required nodeid 全 passed ③ skip/xfail=0 ④ 无 deselect ⑤ rc=0 ⑥ collected 数校验

| AC | 条款要点 | 判定 | 证据通道 | ① | ② | ③ | ④ | ⑤ | ⑥ |
|---|---|---|---|---|---|---|---|---|---|
| AC-1 | 指针命中 → COMPLETE/superseded/finalize/[]/[]，reason 含 superseding_task_id | **PASS** | live 投影（两笔 12-01 实例）+ 单测 | ✓ | ✓ | ✓ | ✓ | ✓ | ✓（next_action 51） |
| AC-2 | DB 失败上抛；无指针裸卡仍 governance_blocked；NONE+none 优先 | **PASS**（附 GAP-OBS-2a info） | 单测 + 代码核对 | ✓ | ✓ | ✓ | ✓ | ✓ | ✓（51） |
| AC-3 | closed/reverted 短路与 review+WAIT 臂不变，测试集全绿 | **PASS** | 单测三套件 | ✓ | ✓ | ✓ | ✓ | ✓ | ✓（51/123/273） |
| AC-4 | 查询失败上抛/成环不递归/非 ASCII 透传 | **PASS** | 单测 + 实现核对 | ✓ | ✓ | ✓ | ✓ | ✓ | ✓（51） |
| AC-5 | 版本与消费方：锚点全为 HEAD 祖先，相邻单语义未覆盖 | **PASS** | git merge-base 对账 + 只读代码核对 | ✓ | — | — | — | — | — |
| AC-6 | 防重领双防线：executor claim/写全拒；reviewer 放行；裸卡零变化 | **PASS** | daemon 部署 2e8d991 后 live 复验（两卡四拒一放行一释放）+ 单测 | ✓ | ✓ | ✓ | ✓ | ✓ | ✓（lease 123） |

## 二、测试输出摘要（cwd=干净 worktree `/c/git_work/cw-wt-888a4f2c` @ 2e8d991，0 未提交文件）

| 套件 | passed | failed | ignored | filtered out | rc |
|---|---|---|---|---|---|
| `cargo test --lib next_action` | 51 | 0 | 0 | 2268 | 0 |
| `cargo test --lib lease` | 123 | 0 | 0 | 2196 | 0 |
| `cargo test --lib task_loop` | 273 | 0 | 0 | 2046 | 0 |

均与派工预期一致（51 / 123 / 273+）。日志原件 + sha256 见 §五。

## 三、重建 + 部署回执与版本

1. **预检**：无在途部署进程；上一维护窗口（executor step#2）已于 2026-12-01T03:41:10Z 关闭；0 条未过期 active lease（510 条历史 active 行均早已过期）。
2. **构建**：从干净 worktree 构建（避开 canonical 仓库他人会话在途未提交改动 `task_collab_contract.rs`——其为本单范围外并行工作，取证基线不受其影响）。MSVC env 注入成功（VS2022 14.44.35207 / SDK 10.0.26100.0）。
3. **维护窗口**：`-MaintenanceWindow -MaintenanceReason "T-1796090376982-888a4f2c Phase4 tester 验收取证：…"`（授权可追溯）；daemon PID 2872 经 shutdown RPC 优雅排空后停机，新实例 PID 36704 WMI 直启。
4. **部署回执**：`~/.callwarden/runtime/evidence/20261201-123424-2e8d991a67d5-b9005203.json`（status=**passed**，git_head=2e8d991a67d5…，runtime_version=`20261201-123424-2e8d991a67d5-b9005203`，cw-daemon.exe sha256=24801136…d30ca）。
5. **部署后核对**：`daemon ping` ok（PID 36704）；`daemon health` https_mtls_v1、schema 61、cert 352 天。

## 四、AC-6 端到端 live 验证回执原文（拒绝 + 放行两侧）

拒绝侧（executor/implementer，两卡四尝试全拒，零意外成功）：

```
A1  lease.acquire executor 卡1 → [REJECTED] E_TASK_SUPERSEDED_WRITE_FORBIDDEN（CLI 附加防线）
A2  task next implementer  卡1 → E_TASK_SUPERSEDED_CLAIM_FORBIDDEN: Task T-1795513182788-09a23f38 已被 T-1795513761767-d77a6c10 supersede（权威终态），禁止 claim（daemon 权威防线）
A1' lease.acquire executor 卡2 → [REJECTED] E_TASK_SUPERSEDED_WRITE_FORBIDDEN
A2' task next implementer  卡2 → E_TASK_SUPERSEDED_CLAIM_FORBIDDEN: Task T-1795451985855-842b3b64 已被 T-1795466935294-3433ca6c supersede（权威终态），禁止 claim
```

放行侧（reviewer 前置票回归守卫）：

```
B   lease.acquire reviewer 卡1 → ok:true, L-f6f21a1fa04d8c25, fencing 4, acquired_at 1796100539.0
B'  lease.release reviewer 卡1 → Lease released @1796100560.0（持锁 21 秒）
    lease status 复核 → status: released
```

闭合 executor 证据 §8-1 遗留：**daemon claim 守卫 live 复验已完成**（部署版本 2e8d991 含 e513e5b）。

## 五、证据文件清单 + sha256

目录：`.design/supersede-terminal-state/evidence/T-1796090376982-888a4f2c/`

| 文件 | sha256 |
|---|---|
| evidence-AC-01.md | b697e1e4b5d71f12eb2bd1b2ee573fde12c6524ea5aeafea06ff587a0a72e63d |
| evidence-AC-02.md | f0873596c70474e04c23dfead5f8a154b3e8da1db65566bf7f0c499948d50de5 |
| evidence-AC-03.md | f7a313038d99912c6f15efc47d89bae375a4023cc7ac8c34d4b18adeabcca890 |
| evidence-AC-04.md | c023fcfc47833815ee41902dde3a8665f2dfba8b948a73f4ce1ab7188724ec09 |
| evidence-AC-05.md | 4f4c4febd5608f6f2cb9926e13bb006fac0504443a0790155e1bee02eeceaaa4 |
| evidence-AC-06.md | c3f6189c541a29e290854909c5782df777c0701c260b54d324c874449c1de45e |
| test-next_action-2e8d991.log | 3bf2ef71f6eafd6e2f4289626a2d37fecdad096fa0e4bc2a18ab217d22b248eb |
| test-lease-2e8d991.log | 78954b5192331278d8cc402fa3466c982bbf8088605c91c34cf9ec7900eb43e0 |
| test-task_loop-2e8d991.log | a1fcbda4b79ad98f71a7dc7538861447933480b27000194fee7ddb55507ece47 |
| ac1-next-action-T-1795513182788-09a23f38.json | 33dbb96e102a6f715847f452c2d38a28b498bd26b1987806f948460a2811667d |
| ac1-next-action-T-1795451985855-842b3b64.json | d40c93e537814e7321945dbb3bc88f5f436e3ac0ad86b3873f37def17bc8d862 |
| ac1-superseded-query-T-1795513182788-09a23f38.txt | a991a6364f7af5f98d7cbf216e8402c7040663e3c05ed42144e30c4c9c3e1b3b |
| ac1-superseded-query-T-1795451985855-842b3b64.txt | 5c38e3968ddc56f81972639eb28d738480fddd82e31404622ec47be283165b3c |
| SUMMARY.md（本文件） | 见最终 sha256 清单 |
| （外部）部署回执 `~/.callwarden/runtime/evidence/20261201-123424-2e8d991a67d5-b9005203.json` | 6c35aa2916e84bcdc9c9eef46743a582c0ea2d22217b55550a11ee6ff318f0ef |

## 六、GAP / BLOCKED 登记

**BLOCKED：0 条。**

**GAP：1 条（info 级，不阻塞关单，供裁决裁量）**

- **GAP-OBS-2a**：`workflow_status_for("superseded","NONE","none") → governance_blocked` 组合无直接命名单测（evidence-AC-02.md）。风险有界：该组合在 evaluator 流中不可达（指针命中即 superseded_outcome，action=COMPLETE/finalize；未命中卡不带 superseded 标签），属防御性死分支。建议后续单（如 CLI gate 单测文件入 scope 时）补 1 条直接用例。

**受限取证说明（如实登记，不弱化）**

1. CLI gate 单测文件 `tests/test_cli_gauge.py` 不在 r3 allowed_edit_scope（沿 executor §8-2 偏差口径），以本报告 §四 live 拒绝原文替代单测取证。
2. canonical 仓库存在他人会话在途未提交改动（`rust_ext/src/daemon/task_collab_contract.rs` 格式化+P0-L 字段调整），本取证未触碰、未纳入基线；测试与部署全部来自干净 worktree 2e8d991，run/code revision 一致性不受影响。
3. daemon 部署会中断共享 daemon 上在途 RPC——部署前已核实 0 条未过期 active lease，实际无 worker 受影响。

## 七、收尾状态

- 部署后投影回归抽查：`task list` 正常（20 tasks）；相邻单 T-1796033483311（review → REVIEW/review_current_step）与并行单 T-1796091515334（ADJUDICATE/adjudication_pending）投影行为不变。
- 两旧卡 lease 终态均 released，无残留；本 tester 身份注册已恢复 tester 角色与会话。
- 干净 worktree `/c/git_work/cw-wt-888a4f2c` 保留（daemon cwd 已固定于 ~/.callwarden，删除不影响运行；是否清理由主理人决定）。
