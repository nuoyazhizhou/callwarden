# Stage1 提取：E8-misc-evidence

处理文件数：13

## 已处理文件

- .design/architecture-adr-convergence/evidence/stage0-checkpoint-task2.md
- .design/architecture-adr-convergence/evidence/stage1-checkpoint-task6.md
- .design/architecture-adr-convergence/evidence/stage2-checkpoint-task11.md
- .design/architecture-adr-convergence/evidence/stage3-checkpoint-task18.md
- .design/architecture-adr-convergence/evidence/stage4-checkpoint-task22.md
- .design/architecture-adr-convergence/evidence/stage5-checkpoint-task24.md
- .design/architecture-adr-convergence/evidence/supersede-f1-t1796181694505-manifest.md
- .design/architecture-adr-convergence/evidence/supersede-f2-t1796181677851-manifest.md
- .design/architecture-adr-convergence/evidence/daemon-create-no-window-evidence.md
- .design/architecture-adr-convergence/evidence/daemon-create-no-window-probe-evidence.md
- .design/architecture-adr-convergence/evidence/runtime-deploy-c52d8b1.md
- .design/architecture-adr-convergence/evidence/decision-writeback-5-decisions-evidence.md
- .design/architecture-adr-convergence/evidence/untracked-evidence-triage-20261205.md

## 功能点

| 功能点 | 状态 | 来源文档 | 备注/证据 |
| --- | --- | --- | --- |
| 阶段 0 基线备份与指纹工具链（VACUUM INTO 一致性快照、baseline-manifest、governance_table_digest、workspace 分布表、db_stats） | 已实现 | stage0-checkpoint-task2.md | 6/6 验收全 PASS（F-1/F-2 整改闭环后）；commit f52532b、ef87a49 |
| 迁移冻结门禁 check_migration_freeze.py（含 --mode zero 零容忍） | 已实现 | stage0-checkpoint-task2.md；stage4-checkpoint-task22.md | 本地 3426 次拒绝生效；CI F-2 修复闭环；阶段 4 复验 PASS |
| 计时观测能力（TimingReport、X-CW-Timing 响应头、CLI --timing、db_stats 查询） | 已实现 | stage0-checkpoint-task2.md | commit 2e6b968、2d70f1d、4f5d151 逐项对照，13 项测试全部 PASS |
| Benchmark_Harness W1–W9 基准框架（Rust + Python 双驱动） | 已实现 | stage0-checkpoint-task2.md；stage3-checkpoint-task18.md | 阶段 0 框架落地；具体负载经 G-3 整改闭环（阶段 3 #3 PASS） |
| verify_integrity FTS5 只读校验误判修复（F-1 整改） | 已实现 | stage0-checkpoint-task2.md | T-1796184267022-0300b0fc closed，fix commit 2874d52 |
| 冻结门禁 CI 接线（F-2 整改，ci.yml migration-freeze-gate job） | 已实现 | stage0-checkpoint-task2.md | T-1796184256035-7423bebc closed，fix commit fd1ea09 |
| ADR-003~006 落档、PyO3 生产调用点清单、性能诊断基线文档 | 已实现 | stage0-checkpoint-task2.md | commit 4a27882、b032d19、ee42642 |
| AuthorityService O(1) 治理库指纹（算法 27 tests、Windows 服务 8/8） | 已实现 | stage1-checkpoint-task6.md | 阶段 1 检查点 4/4 验收 PASS（整改闭环后），任务 6 closed |
| 测试套件生产数据根不变护栏（Rust+Python conftest） | 已实现 | stage1-checkpoint-task6.md | PASS；commit 9773f95 修复 re-exports 泄漏 |
| rel_path 守卫/路径规范化拒绝（相对登记根、绝对 rel_path） | 已实现 | stage1-checkpoint-task6.md | PASS；commit a14f48c、356ef5c |
| E_STAGE1_PREREQ_MISSING 阶段前置检查 | 部分实现 | stage1-checkpoint-task6.md | G-3：库函数+单测生效，生产调用点未接线；阶段 2 迁移工具落地前必须接线（阶段 3 已闭环） |
| 阶段 1 回滚开关（test_isolation / authority_fingerprint 可回滚演练） | 部分实现 | stage1-checkpoint-task6.md | 2/4 开关可演练；data_root / path_validation 未接线（G-1/G-2） |
| authority pin 客户端连续性（CW_DAEMON_AUTHORITY_ID） | 已实现 | stage1-checkpoint-task6.md | PASS，27 tests |
| 启动基准门禁 check_startup_bench.py / 属性覆盖门禁 check_property_coverage.py | 已实现 | stage1-checkpoint-task6.md | 脚本已交付；未接线 CI |
| 阶段 2 迁移执行/校验/切换（拆分、去重合并 61351→7366、零丢失校验 CP-13/CP-15、B2 备份、配置切换） | 已实现 | stage2-checkpoint-task11.md | 9/9 验收全 PASS；8.1~8.5 及整改 F-1/F-2 全部 closed |
| 双库运行语义（graph_access 降级层、resolve 别名解析、跨库 SQL 门禁） | 已实现 | stage2-checkpoint-task11.md | 9.1~9.4 全部 closed，PASS |
| 回滚窗口与增量导回（delta_export/delta_import、24h rollback_window、CP-23、runbook） | 已实现 | stage2-checkpoint-task11.md | 10.1~10.3、10.5 全部 closed，PASS |
| cli.rs 回滚子命令接线（E_ROLLBACK_UNAVAILABLE 预留） | 未开发 | stage2-checkpoint-task11.md | 10.4 明确待独立任务接入，未纳入阶段 2 |
| B 类跨库 SQL 遗留拆分（fs_handlers / query_compat_handlers） | 部分实现 | stage2-checkpoint-task11.md | B-1/B-2/B-6 遗留：daemon 层跨库查询需阶段 2+ 拆分 |
| H 层迁移与重新索引比对（migrate_h_layer / reindex_compare） | 已实现 | stage3-checkpoint-task18.md | 生产迁移 457963 条全量一致；比对 0.29% PASS |
| graph_model.* 9 RPC + cw graph-model 9 命令 + 9 MCP 工具 | 已实现 | stage3-checkpoint-task18.md | #2 验收 5/5 PASS，closed |
| 生产迁移/比对/切换执行入口（G-1/G-2/G-4 整改） | 已实现 | stage3-checkpoint-task18.md | T-1796342273492-c2868f48 closed，review 通过 |
| W1–W8 基准具体负载与阶段 0 基线归档（G-3 整改） | 已实现 | stage3-checkpoint-task18.md | T-1796342279049-0dbbcb08 closed，#3 PASS（0.01x–1.51x 基准） |
| 治理库 bootstrap 产品入口（G-5 整改） | 已实现 | stage3-checkpoint-task18.md | T-1796353152700-c5e3c4f0 closed，governance.db 实际生成 |
| 配置切换运行时生效（G-6 整改） | 已实现 | stage3-checkpoint-task18.md | T-1796353161700-de4eabd4 closed |
| 治理层切库（task_db_path → governance.db）+ autostart 环境变量优先级修复 | 已实现 | stage3-checkpoint-task18.md | §18 全部 7 项 PASS；生产缺陷 D-1/D-2/D-3 及 5 个产品缺陷全部 closed |
| #6 移动 callwarden.db 到 backups/（Windows 文件占用） | 部分实现 | stage3-checkpoint-task18.md | 演练+回滚 PASS；最终移库待 CG-D3 观察期，未完成 |
| 零容忍 CI 门禁复验（阶段 4 检查点） | 已实现 | stage4-checkpoint-task22.md | PASS，22.3k 源文件 |
| Cargo 产物收敛门禁 check_cargo_bins.py（cw-daemon/cw-graph 唯一目标） | 已实现 | stage4-checkpoint-task22.md | PASS，commit 79e4746 |
| 发布物门禁 check_release_artifacts.py（cw.exe/cw-daemon.exe/cw-graph.exe） | 已实现 | stage4-checkpoint-task22.md | PASS |
| 客户端纯度门禁 check_client_purity.py（102 个客户端文件 0 命中） | 已实现 | stage4-checkpoint-task22.md | PASS |
| migration-manifest 阶段 4 收敛更新 | 已实现 | stage4-checkpoint-task22.md | c9c387d 落档 |
| 阶段 4 回退演练 fail-closed（模拟 ledger PRAGMA 漂移） | 已实现 | stage4-checkpoint-task22.md | PASS |
| PyInstaller 产物链清理（cw.exe/cw-client.exe/callwarden_core 残留） | 未完成 | stage4-checkpoint-task22.md | 相邻缺陷：归 19.3/19.4/20.7 或独立发布链任务 |
| 路由矩阵 245→257 漂移修正 | 未完成 | stage4-checkpoint-task22.md | 相邻缺陷：归 MCP 工具注册任务 |
| 存储引擎评估基准（W1–W8 基准、调优基线、内存 CSR 候选） | 已实现 | stage5-checkpoint-task24.md | 56 tests pass，3/4 门槛 PASS（W9 与真实语料 fail-closed） |
| ADR-006 附录（基准结果+决策记录） | 已实现 | stage5-checkpoint-task24.md | b1996fd 落档 |
| 引擎决策：保留 SQLite（keep_sqlite） | 已实现 | stage5-checkpoint-task24.md | 决策 keep_sqlite，5 项评审一致性 PASS |
| W9 并发负载基准（P1 悲观并发） | 未开发 | stage5-checkpoint-task24.md | 门槛 3 fail-closed，10.3 记录原因 |
| 真实 git 语料索引基准（基线建立方法未定义） | 未开发 | stage5-checkpoint-task24.md | 门槛 4 fail-closed，11.1 记录原因 |
| DuckDB/Kùzu 候选引擎实测 | 未开发 | stage5-checkpoint-task24.md | 依赖未引入，fail-closed；需单独评审 |
| 内存 CSR 查询路径优化立项 | 未开发 | stage5-checkpoint-task24.md | 不参与引擎选型，另行立项 |
| （执行/验证记录，无独立功能点） | - | supersede-f1-t1796181694505-manifest.md | task.supersede 替代治理路径成功执行：旧任务 T-1796181694505 superseded，新任务绑定 EPIC |
| （执行/验证记录，无独立功能点） | - | supersede-f2-t1796181677851-manifest.md | task.supersede 替代治理路径成功执行：旧任务 T-1796181677851 superseded，新任务绑定 EPIC |
| daemon 子进程统一 CREATE_NO_WINDOW（subprocess.rs，git/semgrep/python 子系统） | 已实现 | daemon-create-no-window-evidence.md | commit 1fa39ab；部署验证"0 新增 conhost 窗口" |
| 迁移到 gix（gitoxide）库化（CG-G1..G5） | 未开发 | daemon-create-no-window-evidence.md | 文档标记"规划待开"，未实施 |
| daemon where/which 探针补齐 CREATE_NO_WINDOW | 已实现 | daemon-create-no-window-probe-evidence.md | commit d5c262d，31 passed / 0 failed；生产路径无未加标志的子进程创建点 |
| CALLWARDEN_HOME 路径根统一（CG-D1N/O/P/Q/R：daemon/CLI/Python/server/handler） | 已实现 | runtime-deploy-c52d8b1.md | c52d8b1 部署成功（status=passed），daemon PID 33440，cw 0.3.23 |
| 切库规划 §9 五项决策定稿回写（G1 落点 file_instance_map、三级回源、FTS5 external-content、symbol_hash+locator、灰度顺序） | 已实现 | decision-writeback-5-decisions-evidence.md | 文档已定稿（commit 4307529，零生产代码）；各项决策的实现属后续 CG-B/C 组任务，本文档未覆盖 |
| G2 更正（file_contents「缺列」降级为非缺口） | 已实现 | decision-writeback-5-decisions-evidence.md | 实测 legacy file_contents 从不存正文；文档口径已同步修正 |
| （执行/验证记录，无独立功能点） | - | untracked-evidence-triage-20261205.md | 未跟踪证据整理与分批入库：585→15 个未跟踪文件，批次 A/B 提交 19b80f4/670fe81，敏感串扫描 0 命中 |

## 状态分布汇总

- 已实现：36
- 部分实现：4（E_STAGE1_PREREQ_MISSING 接线、阶段 1 回滚开关、B 类跨库 SQL 拆分、callwarden.db 移库）
- 未开发：8（cli.rs 回滚子命令、PyInstaller 产物链清理、路由矩阵漂移、gix 库化、W9 并发、真实 git 语料、DuckDB/Kùzu 实测、内存 CSR 立项）
- 废弃：0
- 待核验：0
- 执行/验证记录（无独立功能点）：3

合计：功能点 48 条 + 执行记录 3 行。
