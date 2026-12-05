# Task Map: daemon build_graph 流水线化（jsonl 中间产物 + 批量导入）

- **Feature**: daemon-build-graph-jsonl-pipeline
- **R 阶段**: R4 建单（Phase 3 评审回路整改建单，loop_count=1）
- **生成时间**: 2026-11-27 11:31
- **依据 HEAD**: f0d9c73544951dbe54b2f2bf2ff19466fcaf4906（整改对象提交：4e3f09e）
- **执行权威 plan**: [.trae/documents/daemon-build-graph-jsonl-pipeline.md](../../.trae/documents/daemon-build-graph-jsonl-pipeline.md)
- **评审 verdict**: V-51c49119edd37a85a80d4f79（BLOCKED：2🔴 / 4🟡 / 6💭）

---

## 1. 原计划任务映射（历史行，不改动）

原 plan R4 建单方向（plan §R4）→ 主任务单 **T-1795682155369-08477048**（6 步骤，REQ-01~06）。

| REQ | 内容 | daemon 步骤落点 | 状态 |
|---|---|---|---|
| REQ-01 | build_journal.rs：BuildEvent schema + ShardWriter/ShardReader + 分片清理 | build_journal.rs :: build_journal | done（commit 4e3f09e） |
| REQ-02 | parse_and_store_symbols 拆分 parse_file_to_events + apply_file_events | fs_handlers.rs :: parse_and_store_symbols | done（commit 4e3f09e） |
| REQ-03 | 阶段一并行流水线（预取 map + channel + worker 池） | fs_handlers.rs :: run_build_graph | done（commit 4e3f09e） |
| REQ-04 | 阶段二批量导入器 + 重接线 | build_journal.rs :: import_shards（实际落点 fs_handlers.rs::import_shards，F11 已注明） | done（commit 4e3f09e） |
| REQ-05 | 配置面 BuildPipelineConfig 四项 | build_journal.rs :: BuildPipelineConfig | done（commit 4e3f09e） |
| REQ-06 | 单元测试 + cargo test 回归 | build_journal.rs :: build_journal_tests | done（commit 4e3f09e） |

原单 status=review，保持不动等复评。

## 2. 整改单（本轮新建，Phase 3 BLOCKED 回路）

> 建单时间 2026-11-27 11:28-11:31，creator=callwarden-alm-planner（inst-planner-lanyuan-bg20261127-r1），
> workspace pair=(1, 4baea3ff12c2ea5c)，全部带 A' 三角色合同（governance_projection ok）。

| 批次 | task_id | REQ | action | title（符号锚定） | finding | 依赖/前提 |
|---|---|---|---|---|---|---|
| A | T-1795750226259-057fdb08 | REQ-02 | fix | fs_handlers.rs::apply_file_events 空符号组跳过符号重建与版本镜像 | F1🔴 | 无（最高优先级，先行） |
| A | T-1795750243362-00f0ad70 | REQ-06 | fix | fs_handlers.rs::import_shards 补 file 事件组数对账 | F3🟡 | 无（与 F1 不同函数，可并行） |
| A | T-1795750251733-f3e6e278 | REQ-GAP | fix | fs_handlers.rs 阶段0注释与交接文档对齐实际实现（F8/F9） | F8/F9💭 | 无（纯文档/注释，可并行） |
| B | T-1795750251586-eb2810f8 | REQ-06 | test | fs_handlers.rs::commit_batch 补批回滚与幂等重放直接单测 | F4🟡 | 建议在 F1 后（同文件测试区，避免合并冲突） |
| C | T-1795750243195-f6f69ba4 | REQ-06 | test | run_build_graph 真实仓库等价对账与全量 build 性能内存kill恢复实测（V1/V3/V4/V5） | F2🔴+F5🟡 | **必须等 F1 完成**（空符号对账场景依赖 F1 修复落地；真实仓库对账与全量实测也须在全部代码修完后执行） |

### 批次说明

- **批次 A（立即并行）**：F1 是真 bug（行为等价回归，reviewer 定为必须先修）；F3 与 F1 改不同函数（import_shards vs apply_file_events）；F5（F8/F9）纯文档。
- **批次 B**：F4 单测注入点经过 apply_file_events，且与 F1 同文件，F1 后执行避免冲突。
- **批次 C**：F2 是核心验收取证（V1 真实仓库对账 / V3 全量 build ≥2.5x / V4 内存采样 / V5 端到端 kill），其中空符号对账场景要求 F1 已修复，且全量实测应在全部整改代码就绪后跑一次拿最终数据。

### steps 与 check_items 摘要（详见 daemon 任务单）

- **F1 单**（3 步）：① Inserted 分支跳过空符号组的符号重建+版本镜像（保留 collect 前后与 raw_callee 调用）；② 空符号场景等价单测（旧/新双路径断言旧 symbols 行保留）；③ fs_handlers 模块全绿 + 全量回归。
- **F2+F5 单**（4 步）：① 真实源文件双路径对账单测（≥3 个真实 .rs + ≥1 空符号场景）；② 4e3f09e / 4e3f09e~1 两 worktree 全量 build SQL 对账（symbols/calls resolved+raw/status 分布/删除归档计数），证据落 docs/evidence/；③ 全量 build 耗时 ≥2.5x + build-tmp 分片全流程 + Get-Process 内存峰值采样；④ 中途 kill→重跑→对账一致 + 阶段一 kill 残留分片清理。
- **F3 单**（2 步）：① import_shards 统计导入 file 事件组数与阶段一成功解析数对账，不一致 warning/Err；② 缺失分片场景单测。
- **F4 单**（2 步）：① 注入必失败组断言整批回滚不残留；② 重放同批断言幂等（DELETE+INSERT 重建语义）。
- **F8/F9 单**（2 步）：① 阶段 0 注释如实声明（仍为两次全量查询）；② 交接文档 §4 #5 改为 result.module_path。

## 3. 建单失误记录（废单，待裁决官清理）

以下 5 单由 planner 直连 daemon RPC 创建时**漏传 role_contracts**（MCP 包装层默认注入 A' 三角色模板，裸 RPC 不会），落库后 governance_blocked（Task Contract 缺失），不可被领取。已用 MCP task_create 重建上表 5 单替代。**废弃单零步骤认领、零代码变更**，请 adjudicator 后续 cascade-close 或 supersede 清理：

| 废弃 task_id | 对应正式单 |
|---|---|
| T-1795750084538-064ff4bc | T-1795750226259-057fdb08（F1） |
| T-1795750084580-08d1e128 | T-1795750243195-f6f69ba4（F2+F5） |
| T-1795750084620-0b2c4738 | T-1795750243362-00f0ad70（F3） |
| T-1795750084655-0d3e55c0 | T-1795750251586-eb2810f8（F4） |
| T-1795750084691-0f62fd38 | T-1795750251733-f3e6e278（F8/F9） |

## 4. Findings 处置总表（F1-F12）

| Finding | 级别 | 处置 | 载体 |
|---|---|---|---|
| F1 空符号清旧数据（行为等价回归） | 🔴 | 建单修复 | T-1795750226259-057fdb08（REQ-02） |
| F2 真实仓库对账+全量 build 实测缺失 | 🔴 | 建单取证 | T-1795750243195-f6f69ba4（REQ-06） |
| F3 import_shards file 事件数对账缺失 | 🟡 | 建单修复 | T-1795750243362-00f0ad70（REQ-06） |
| F4 commit_batch 回滚/幂等无直接单测 | 🟡 | 建单补测（端到端 kill 半并入 F2 单） | T-1795750251586-eb2810f8（REQ-06） |
| F5 内存峰值未采样 | 🟡 | 并入 F2 取证单（同场景 Get-Process 采样） | T-1795750243195-f6f69ba4（REQ-06） |
| F6 新增「workspace 根必须可写」部署约束未声明 | 🟡 | **未建单**，登记 open 待主理人裁决（见 §5） | — |
| F7 NULL hash/status 容忍差异 | 💭 | 接受现状（注释已声明，正常库无 NULL），记录即可 | — |
| F8 阶段 0 注释与代码不符 | 💭 | 建单修注释 | T-1795750251733-f3e6e278（REQ-GAP） |
| F9 交接文档 §4 #5 与代码不符 | 💭 | 建单修文档 | T-1795750251733-f3e6e278（REQ-GAP） |
| F10 返回值 calls 计数口径差异 | 💭 | 接受现状（交接 §4 #12 已声明，仅 UNIQUE 撞车场景），记录即可 | — |
| F11 step#3 落点不一致（import_shards 实际在 fs_handlers.rs） | 💭 | 无需变更单（实现层落点调整，report 已注明），记录即可 | — |
| F12 capture-diff 未执行（以 commit message + 回执留痕替代） | 💭 | 流程记录，裁决官知悉即可 | — |

## 5. 未决项（open）

| 状态 | 事项 | 阻塞/影响 |
|---|---|---|
| **open** | **F6 部署语义**：新实现每 worker 要在 `<root>/.callwarden/build-tmp/` 创建分片，workspace 根只读时全量 build 直接失败（旧实现根只读可建图）。需主理人确认：接受「根必须可写」为部署约束（.callwarden 目录通常已存在），还是要保留只读根支持（需降级单线程内存模式，超出本批 scope，留变更单）。 | 阻塞 F6 的定级：若要求支持只读根，需新增变更单（不在本轮 loop_count=1 范围） |
| **open** | **5 张废单清理**：T-1795750084538-064ff4bc / T-1795750084580-08d1e128 / T-1795750084620-0b2c4738 / T-1795750084655-0d3e55c0 / T-1795750084691-0f62fd38（planner 建单失误，governance_blocked 不可领取）。supersede 仅限 adjudicator+lease，planner 无权清理。 | 不阻塞整改执行；阻塞任务列表整洁，请裁决官处理 |
| **assumption** | F2 单的 ≥2.5x 性能对比基线：假定 4e3f09e~1 worktree 全量 build 可作为旧实现基线（同 commit 工作树、同机环境）。若实测环境噪声大，允许以多次取均值方式留痕。 | 影响 V3 验收结论 |
| **confirmed** | F1/F3/F4 均为 fs_handlers.rs 内修改， executor 按批次 A→B→C 顺序执行可避免同文件合并冲突。 | — |

## 6. 新任务卡：DB 写路径性能优化（REQ-07，主任务 V3 收尾裁决派生）

- **建单时间**: 2026-11-27（主理人裁决后追加；非整改单，独立验收）
- **来源**: reviewer N1 / verdict V-8911330d1dd269ac7a221c22（主任务 V3 性能收尾：接受实测 1.26x，DB 写优化独立开单）
- **task_id**: **T-1795773359203-146ba600**（title: fs_handlers.rs::apply_file_events DB 写路径性能优化（预编译复用+批量写入）；5 步，A' 三角色合同，governance ok，assignment A-1c95e855bb5dcc5415083d88）
- **依据**: 4e3f09e+五整改单后实测 2530 文件 201.69s→159.50s（1.26x）；建单时瓶颈判断为「DB 写占 ~75%（反推理论值）」。**step① 专项实测修正（2026-11-28）**：phase-2 实际仅占端到端 26.2%（建单时引用的 43.19s 系高负载离群值），75% 为反推理论值非实测；Amdahl 上限 1/(1-0.262)=1.35x，原 1.2x 目标需 phase-2 降 64%+，prepare_cached+批量写入实测仅 10.5%，当前架构下不可达
- **验收指标**（2026-11-28 用户裁决「接受部分收益」修订；原指标 端到端 ≥1.2x / phase-2 ≥25% 作废，依据见上）:
  - 硬指标：同仓库全量 build 端到端 ≥1.04x vs 基线（基于 step④ 中间实测 ~1.05x 留余量）
  - 结构指标：phase-2（import_shards，DB 写主导）耗时降幅 ≥8%（基于中间实测 10.5% 留余量）
  - 正确性门槛：V1 真实仓库级 SQL 对账逐项一致；五整改单行为（F1/F3/F4）不回退；不改符号/calls/file_versions 语义（step②③ 已验证零语义漂移，V1 对账全维度 PASS，保留）
  - **统计口径预定义（REQ07-N2，2026-11-28）**：后续性能验收指标须在跑测前预先定义判定口径（建议「相邻配对均值」）并注明判定支柱，禁止事后选口径——本轮端到端剔除 o1 的保守口径 1.035x 曾跌破 1.04x（配对中位 1.079x 达标），口径选择对判定有实质影响
- **关键现状**（planner 代码盘点 dfabf6d）: apply_file_events/commit_batch 热路径全部 conn.execute 现场编译（零 prepare_cached）；WAL/synchronous=NORMAL 已在 db_conn.rs 统一设置（pragma 非杠杆）
- **scope**: 仅 fs_handlers.rs DB 写热路径；不动 watcher、不引新依赖、不改 jsonl schema
- **步骤**: ①test 基线固定 → ②implement prepare_cached → ③implement 批量写入（保留 symbols 逐行 rowid 映射与 UNIQUE 撞车回查语义）→ ④test 正确性门槛（cargo test 全绿+V1 对账）→ ⑤test 性能验收（按修订指标；未达标回退）
- **执行留痕（2026-11-28）**: step④ evidence 已入库（commit 414f1c1）；REQ-07 四 commit 链 a7c95da→ef5fc00→19ffc12→414f1c1
- **评审结果（2026-11-28）**: verdict **V-148280257dd8a0771f1369b2（PASS，event_id=920）**；4 条 findings：REQ07-N1 prepared statement cache 容量 16 需扩至 64 或余数块改现场编译（性能提升建议，留后续单）；REQ07-N2 统计口径预定义（已落入本节验收指标行）；REQ07-N3 批量分块边界单测可选；REQ07-N4 失败测试日志丢失留痕

## 7. 回执索引

- daemon task.create 回执原文（5 张正式单）：`C:\Users\wanpi\.callwarden\agent_tmp\planner-lanyuan\task-create-receipts.json`（裸 RPC 批次，已废）+ MCP task_create 回执（正式单，见各 task_id 上方建单记录；governance_projection ok=true，contract_count=3）
- 身份注册回执：agent_id=callwarden-alm-planner，agent_instance_id=inst-planner-lanyuan-bg20261127-r1，session_id=sess-planner-lanyuan-bg20261127-remediate，model_id=glm-planner-lanyuan，role=planner（check_action_identity 校验 valid=true）
