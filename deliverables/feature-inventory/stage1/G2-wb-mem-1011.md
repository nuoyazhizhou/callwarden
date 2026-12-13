# Stage1 提取：G2-wb-mem-1011
处理文件数：23
## 已处理文件
- .workbuddy/memory/2026-10-09.md
- .workbuddy/memory/2026-10-10.md
- .workbuddy/memory/2026-10-11.md
- .workbuddy/memory/2026-10-12.md
- .workbuddy/memory/2026-10-13.md
- .workbuddy/memory/2026-10-14.md
- .workbuddy/memory/2026-10-15.md
- .workbuddy/memory/2026-10-16.md
- .workbuddy/memory/2026-10-17.md
- .workbuddy/memory/2026-10-18.md
- .workbuddy/memory/2026-10-20.md
- .workbuddy/memory/2026-10-21.md
- .workbuddy/memory/2026-10-22.md
- .workbuddy/memory/2026-10-23.md
- .workbuddy/memory/2026-10-24.md
- .workbuddy/memory/2026-11-22.md
- .workbuddy/memory/2026-11-24.md
- .workbuddy/memory/2026-11-25.md
- .workbuddy/memory/2026-11-26.md
- .workbuddy/memory/2026-11-27.md
- .workbuddy/memory/2026-11-28.md
- .workbuddy/memory/2026-11-29.md
- .workbuddy/memory/2026-11-30.md
## 功能点
| 功能点 | 状态 | 来源文档 | 备注/证据 |
|---|---|---|---|
| 四族测试失败修复（contextmanager/帮助渲染/detect_cycle/隔离 daemon 环境重定向） | 已实现 | .workbuddy/memory/2026-10-09.md | 378 测试全绿 |
| 真相漂移同步（COMPAT 面清零、schema 50→60、/health 契约、BOM 读取） | 已实现 | .workbuddy/memory/2026-10-09.md | 测试断言已同步 |
| capability↔dispatch 名漂移缺陷（stats_top_files method_not_found） | 待核验 | .workbuddy/memory/2026-10-09.md | 未锁定进测试，待用户决策（次日已修） |
| convergence 4 失败定性（HTTP_PROXY 拦截/seed_workspace 缺表/LLM 端点不可用） | 待核验 | .workbuddy/memory/2026-10-09.md | 纯环境问题；t2 缺表次日修复 |
| capability↔dispatch 名漂移修复（19 键，构建+部署+行为级验证 19/19） | 已实现 | .workbuddy/memory/2026-10-10.md | 2ab7784 单测断言补漏 |
| convergence t2 seed 修复（schema 缺 5 表 DDL，_ensure_codegraph_seed_tables） | 已实现 | .workbuddy/memory/2026-10-10.md | 48256d5，t2 3/3 全过 DEFECT 清零 |
| outputs/ 未跟踪堆积清理 + .gitignore | 已实现 | .workbuddy/memory/2026-10-10.md | 77038e6 |
| docs/testing 测试方案 v5 重写（TESTING_PLAN/COVERAGE_AUDIT/TEST_CASES） | 已实现 | .workbuddy/memory/2026-10-10.md | 文档落地（未提交）；纠正覆盖声明失真 |
| 测试方案 v6 复审修正 + v7 第三轮复评 + 第六轮复审（F-F1/F-F2 修复） | 部分实现 | .workbuddy/memory/2026-10-10.md | 文档层 PASS（92206df/4c97e3b）；A–E 阶段真实实施待做 |
| TP-01 执行完毕进 review（candidate_entries.json 485 入口 + validate.py） | 已实现 | .workbuddy/memory/2026-10-10.md | T-1791627645904-fbe3a4c4，基线重冻结 |
| TP-02/03/04 仍 open/queued 0 步 | 未开发 | .workbuddy/memory/2026-10-10.md | 后续 10-11 已全部闭环 |
| TP-03 完成（gen_step1_classify 修复、runtime_mapping.schema.json 冻结、validate_skip 27/27） | 已实现 | .workbuddy/memory/2026-10-11.md | reviewer 通过 → adjudicator closed |
| TP-04 GAP-15 语义差异与对齐设计（方向 A/B 冻结供审批，四交付物验收 PASS） | 已实现 | .workbuddy/memory/2026-10-11.md | closed；方向 A 裁定 10-12 完成 |
| TP-01~TP-04 四卡全部 closed/completed | 已实现 | .workbuddy/memory/2026-10-11.md | 验收卡体系首批闭环 |
| adjudicator lease_role 提示词缺陷核实（提示词/协议/CLI 默认值三层） | 部分实现 | .workbuddy/memory/2026-10-11.md | 核实完成并给出修复方向 A/B/C；10-12 实施 |
| adjudicator 提示词修复落地（身份卡二分 + role-protocol §7 + manifest 散列同步） | 已实现 | .workbuddy/memory/2026-10-12.md | 37c825b，部署+活体+二进制字符串验证 |
| CLI lease_role 默认值修复（_resolve_lease_role_from_projection） | 已实现 | .workbuddy/memory/2026-10-12.md | 36f1c81 + 61f9e97 |
| GAP-15 方向 A 批准 + TP-04 hash 重冻 | 已实现 | .workbuddy/memory/2026-10-12.md | a62eeb9 |
| TP-05 方向 A 执行完成（RESP-A 9 段权威文档改写） | 已实现 | .workbuddy/memory/2026-10-12.md | 5594cf9 + aa5f34e |
| TP-06 构建合同冻结与执行（P-COMMITTED-windows-amd64-py314） | 已实现 | .workbuddy/memory/2026-10-12.md | 0eaa107 |
| TP-07 daemon bootstrap（daemon_bootstrap.py + BOOTSTRAP_CONTRACT.md） | 已实现 | .workbuddy/memory/2026-10-12.md | 78f40ab，9 项验收全过 |
| TP-08C/08M/08F 清单提取（cli_tree.json、243 MCP 工具、inventory_frozen.json 508 入口） | 已实现 | .workbuddy/memory/2026-10-12.md | GAP-14 闭合；14219a0/db006ec/45426e3 |
| TP-09 完成 + F-DAEMON-01 产品缺陷发现（list_unified_workspaces 双轨解析读生产库） | 部分实现 | .workbuddy/memory/2026-10-12.md | TP-09 已实现（5c8a55c）；F-DAEMON-01 当日未修，10-13 修复 |
| 软件测试专家团审查批次一（安全不通过/集成有条件/单元不通过 13 处伪测试） | 已实现 | .workbuddy/memory/2026-10-12.md | 审查记录；TP-08C 绑定语义修复 c469a7e |
| 批次一审查修复 5 项（伪测试/F-DAEMON-01/IDOR/CI security job/覆盖率门禁+T2 T3 证据重跑） | 已实现 | .workbuddy/memory/2026-10-13.md | bb99645/ae42591/fc1130e/d948780/c150807+9124f82，全部活体验证 |
| 仍开放 P1（HTTP 无认证、审计密钥可重构）+ daemon 不自动建读面 5 表 | 未开发 | .workbuddy/memory/2026-10-13.md | 非批次一范围，另行立项 |
| TP-10 隔离部署 + 活体冒烟全绿（F-DAEMON-01/IDOR 活证） | 已实现 | .workbuddy/memory/2026-10-13.md | 零生产触碰，二进制 f1fa3736 |
| TP-10C C1 预检 4 DEFECT 定性（tests handler 死代码三件套修复 + 3 迁移缺口登记 EXPECTED_BUSINESS） | 已实现 | .workbuddy/memory/2026-10-13.md | 91ae8dc |
| TP-10C 闭环（265 全量 DEFECT=0，569 passed） | 已实现 | .workbuddy/memory/2026-10-13.md | c35a2fa |
| TP-10M 验收完成（243 工具 C1-C4 全绿） | 已实现 | .workbuddy/memory/2026-10-13.md | a8b96b2 |
| TP-11G 闭环（A′ 环 13 步端到端实证，15 passed） | 已实现 | .workbuddy/memory/2026-10-13.md | fac47f2 |
| TP-11I 闭环（6 passed）+ I5 修复（task.create 三路径补 registry owner ACL） | 已实现 | .workbuddy/memory/2026-10-13.md | 625bc7b + 54bce20 |
| TP-11J 闭环（异步作业落库修复 persist_submit/persist_status） | 已实现 | .workbuddy/memory/2026-10-13.md | f8eb1fe |
| TP-11E 闭环（编辑/回退域 6 passed，无缺陷） | 已实现 | .workbuddy/memory/2026-10-13.md | 907e080 |
| TP-11S 闭环（存储/CAS/崩溃恢复域 5 passed） | 已实现 | .workbuddy/memory/2026-10-13.md | 6ea46e3 |
| TP-11W 闭环（watcher/dirty/增量域，path 剪枝四层链修复） | 已实现 | .workbuddy/memory/2026-10-13.md | 48c430a |
| TP-11L 16 语言 golden（44 passed + 2 xfail：L5 query.file 恒 0 命中、L5b query.symbol 恒 null） | 部分实现 | .workbuddy/memory/2026-10-13.md | f0c7078；xfail 10-14 转正 |
| TP-11X 外部依赖域（13 passed + 1 xfail：X3c run_semgrep_and_save 永久 saved_findings=0） | 部分实现 | .workbuddy/memory/2026-10-13.md | 253573d；10-14 转正 |
| TP-11 八域全部闭环（累计修产品缺陷 4 处 + xfail 待立项 3 处） | 部分实现 | .workbuddy/memory/2026-10-13.md | 截至 253573d；10-14 收官 |
| 新发现产品缺陷：daemon_client.py git 调用无 timeout（冷启动 query.* 挂死） | 未开发 | .workbuddy/memory/2026-10-13.md | 待立项 |
| set_active_workspace 传 workspace_id_or_name 与 Rust workspace_instance_id 契约不符 | 待核验 | .workbuddy/memory/2026-10-13.md | 仅记录，未核实 |
| （执行/验证记录，无独立功能点） | - | .workbuddy/memory/2026-10-13.md | 并发事故复盘（502 灾难/覆盖表被删/单前缀反转） |
| TP-11 L5/L5b/X3c 三缺陷同源修复（resolve_workspace canonicalize、版本化镜像、save_findings 修复） | 已实现 | .workbuddy/memory/2026-10-14.md | fa41eef，xfail 归零，domains 109 项 rc=0 |
| TP-11Q 快照门 vs HEAD 回归验收套件（6/6 passed，判定无 staleness 检测为设计行为） | 已实现 | .workbuddy/memory/2026-10-14.md | a8d6f66，全域 115 项 rc=0 |
| TP-11A 安全面研究 + 修复交付（D1-Critical 越根删文件/D2 审计列错/D3 越根读/D4 合同破坏/D5 FK 残留） | 已实现 | .workbuddy/memory/2026-10-14.md | bfd3789，security 域 7/7，全量 122 passed |
| TP-11P 性能域交付（5/5 全绿，护栏不宣称 SLO） | 已实现 | .workbuddy/memory/2026-10-14.md | b55875b，基线落 reports/tp11p_baseline.json |
| TP-11E 交付门禁四件套（check_ci_gates/check_skip_rate/artifact_e2e/acceptance-gates.yml） | 已实现 | .workbuddy/memory/2026-10-14.md | 266429b；PR/nightly/release 三 job |
| 晚间质量审查三域（单元/安全/流程均不通过，468 skip 三分类） | 已实现 | .workbuddy/memory/2026-10-14.md | 审查记录；缺陷（N1/P2/Q1-Q7）登记后修复 |
| TP-11G 第一批修复（Q1 checkout ref+revision 校验前移、Q2 CODEOWNERS、Q6 push tags、Q7 skip 三路分流） | 已实现 | .workbuddy/memory/2026-10-14.md | b5c0f3e + 74dbf91 |
| Q4 调查：master cargo test 编译失败修复 + rust-compile-gate job | 已实现 | .workbuddy/memory/2026-10-14.md | 207d9a4 |
| TP-11G 修复落地（删裸 CREATE + 夹具归一化，10 failed → 6 failed） | 部分实现 | .workbuddy/memory/2026-10-14.md | 1854255 + 223d89a；残余 router 2 + runtime 2 + bundle_tests 2 |
| Linux 复测 5 项（L1-L5）未安排 | 未开发 | .workbuddy/memory/2026-10-14.md | 无 Linux runner |
| Rust CI 扩面（目标 1915/0 failed/0 skip）未达成 | 部分实现 | .workbuddy/memory/2026-10-14.md | 10-15 #49 完成 |
| #48 F-ROUTER-01 生产修复（is_daemon_available 三分支、WaitNamedPipeW 5000、管道前缀归一、CreateNamedPipeW 注入测试） | 已实现 | .workbuddy/memory/2026-10-15.md | a805db5→8694e17→d31efce；router 26/0；跨实例混淆残留另行立项 |
| #49 F-CI-01 CI 扩面（ubuntu 79 例、windows 快集 83 例、workspace 独立 job 147 例） | 已实现 | .workbuddy/memory/2026-10-15.md | 3670b3c + 6b94586 |
| #47 收口（tp11g-rustci 独立交叉验证 + Windows 快集第三方预演 83/0） | 已实现 | .workbuddy/memory/2026-10-15.md | 刷新 cas_merge 根因交叉验证吻合 |
| F-ROUTER-01 分支 2 残留取证 + 假阳性 P1 姐妹卡决策包（用户批准双卡立项） | 已实现 | .workbuddy/memory/2026-10-15.md | 威胁模型定稿，严重度双 P1 |
| 假阳性卡批次 1 实施（协议级最小探针、CancelIoEx、_WindowsPipeSocket 超时、PyO3 边界校验） | 已实现 | .workbuddy/memory/2026-10-15.md | 2204315 + b74e1b0 |
| 2a 全闭环（防御四层 锁/flag/arm 自检/client 交叉校验 + gate 参数化 + 反证用例 1-9） | 已实现 | .workbuddy/memory/2026-10-15.md | 七提交链 2204315…adbcbf6 |
| 2b 完成（Rust client 交叉校验 + 文档） | 已实现 | .workbuddy/memory/2026-10-15.md | 2060a19 + 53f724e |
| 双 P1 管道安全卡总闭环（十二提交链全经验收） | 已实现 | .workbuddy/memory/2026-10-15.md | 验收通过，待 CI 权威终验 |
| CI 首跑 + 基建修复（.gitattributes LF、golden 桶③ Linux 判红、windows build gate 失败） | 部分实现 | .workbuddy/memory/2026-10-15.md | ad25e6a；部分当日修复 |
| P0-B golden 重冻结（关屿红线个案批准 + 5 条件 + 漂移守卫测试） | 已实现 | .workbuddy/memory/2026-10-15.md | 02467bb |
| CI 调查包四项（compile gate、golden、normalize_root_for_authority 短名缺陷修复、测试可移植性） | 已实现 | .workbuddy/memory/2026-10-15.md | 1fb48be/02467bb/01211fa/4b64979+ff7defd |
| CI 三跑 Rust 全平台绿（compile gate 首次绿）+ 剩余存量红 | 部分实现 | .workbuddy/memory/2026-10-15.md | ffe5fdb；存量红（lint ruff 9870/security/python collection exit 4/enterprise-release）未开发 |
| TP-11G Windows CI pytest 步骤三轮修复后转绿（pip install -e → --no-deps → 目录联接+PYTHONPATH） | 已实现 | .workbuddy/memory/2026-10-16.md | ffe5fdb/806e66e/958db6b；run 6 success |
| TP-11G 新暴露 daemon::workspace Windows 属主红 10 例（owner_sid=Administrators vs peer_sid=500） | 待核验 | .workbuddy/memory/2026-10-16.md | 语义互斥待核实，交关屿裁决 A/B；裁决前不动 workspace.rs |
| #63/F-OWNER-01 Windows 属主检查可观测性/测试纪律闭环（10 commits，149 passed/0 failed） | 已实现 | .workbuddy/memory/2026-10-16.md | 关屿终裁通过；MASKING 容错版删除改契约用例 |
| F-OWNER-02 派单定稿 + 实施全弧闭环（1309 CheckTokenMembership 死代码修复，9 笔 6d1ea0a→0d8cf65） | 已实现 | .workbuddy/memory/2026-10-16.md | 关屿终 close #70 通过；本机 151 绿 + CI Windows 151 passed |
| CI 首跑权威终验（run 38847348393：Rust 全绿 4/4，红 7=预存在债） | 已实现 | .workbuddy/memory/2026-10-16.md | 挂账 ③ 执行完毕 |
| CI 债摸底 + 开卡 CI-DEBT（CD-1 Linux collect 根因/CD-2 ruff 9927/CD-3 bandit，三方案全批） | 已实现 | .workbuddy/memory/2026-10-16.md | 用户选 A 开卡；顺序 CD-3→CD-2→CD-1 |
| CD-3 验收通过（bandit B608 白名单真修 + 10 nosec 带理由） | 已实现 | .workbuddy/memory/2026-10-16.md | 0585bd1 + 4d90188；Medium 清零可再红自证 |
| CD-2 验收通过（ruff select 显式化 + 3 真缺陷真修，F821 全仓清零） | 已实现 | .workbuddy/memory/2026-10-16.md | 4 笔 7a274fd/46419ac/cce004d/7b5bf0c |
| CD-1 验收通过（Linux 联接覆盖 + psutil，Collect tests success，608 passed） | 已实现 | .workbuddy/memory/2026-10-16.md | 8cd5f43 + eb0d366 + dbf5600；run 38933176545 |
| CD-4（semgrep 133 blocking findings）/CD-5（三类失败）登记候选 | 未开发 | .workbuddy/memory/2026-10-16.md | 单独排期，本卡不做 |
| CD-4 lead 独立核验（CI Security job：secrets 零命中、mutable-tag 复算、run-shell-injection 确认） | 部分实现 | .workbuddy/memory/2026-10-17.md | 核验完成，处置方案待用户批 |
| CD-5 三类预取证（G10/G20 有界解压失配、daemon governance_harness 硬编码路径、FK 类 Linux 特有） | 已实现 | .workbuddy/memory/2026-10-17.md | 预取证完成 |
| MEMORY.md 治理精简（5600→3000 字符） | 已实现 | .workbuddy/memory/2026-10-17.md | 治理完成 |
| CI-DEBT F/E 四轮修复 | 已实现 | .workbuddy/memory/2026-10-17.md | 83f3604、cb898db、84eecef、49711cb |
| run 4 剩余 16F 根因定位（abi_contract CAS×3 已修、shallow clone、exit 2 fail-closed 复用、run_daemon_mode 无限自递归生产 bug） | 已实现 | .workbuddy/memory/2026-10-17.md | 根因定位完成，修复随 run 5 落地 |
| run 5 修复批次落地 | 已实现 | .workbuddy/memory/2026-10-17.md | 943edc6、3dd515a、ef4d783、e75de30 |
| CI-DEBT run 6→7 批次修复（8 commits） | 已实现 | .workbuddy/memory/2026-10-18.md | df092cf、208b17b、6d90165、4dabc80、471e3a4、16dea94、69f8d85、9951a7e |
| w3 live daemon 测试隔离缺陷暴露与 instrument | 已实现 | .workbuddy/memory/2026-10-18.md | 2401aa6 + c77a8f3 |
| d7 升级事件：db_cross_repo 语言推断真实生产缺陷（471e3a4 只修 FakeDB 路径） | 部分实现 | .workbuddy/memory/2026-10-18.md | 升级方案待用户裁定 |
| legacy matrix 残留预判（source_file 陈旧 26 条目） | 待核验 | .workbuddy/memory/2026-10-18.md | 待用户裁定 |
| lease 族默认时钟注入 + finds_via_path 隔离 | 已实现 | .workbuddy/memory/2026-10-20.md | 8d9e219 |
| db_gc gc_archive batch_size NameError 修复 | 已实现 | .workbuddy/memory/2026-10-20.md | ddd9abf |
| run 13 剩余 10 项同根三表现：同进程双 SQLite 实例 WAL 互斥失效 | 待核验 | .workbuddy/memory/2026-10-20.md | 深水区待裁定（后续 10-21~10-23 根除） |
| phase7 修复（9/9 全离榜） | 已实现 | .workbuddy/memory/2026-10-20.md | 402d3cf + 989b4b0 |
| metrics ×4 修复 | 已实现 | .workbuddy/memory/2026-10-20.md | 0092974 |
| srv_019 db-retire 搬迁触发审计 87 findings | 未开发 | .workbuddy/memory/2026-10-20.md | 治理裁定项未修 |
| 双实例 WAL 家族 11 项（malformed ×7 + dashboard ×1 + fts ×2 + rust_storage ×1） | 未开发 | .workbuddy/memory/2026-10-20.md | 当日未决；10-21~10-23 全部收口 |
| 三修复（6406a39） | 已实现 | .workbuddy/memory/2026-10-20.md | 完成 |
| （执行/验证记录，无独立功能点） | - | .workbuddy/memory/2026-10-20.md | A/B/C/D/E probe 系列实验 |
| malformed 家族正式修法（Rust db_conn.rs 短连接 + wal_checkpoint(TRUNCATE)，8 写入口全改） | 已实现 | .workbuddy/memory/2026-10-21.md | a80ca63；Probe F 转永久回归门 |
| lint 账目三批收口（ruff 1136→26 条） | 已实现 | .workbuddy/memory/2026-10-21.md | 完成 |
| lint 门禁账目全部收口（ruff 仅剩 6 条未跟踪目录） | 已实现 | .workbuddy/memory/2026-10-22.md | bed34e7 |
| facade 误删修复（_mcp_common re-export、route_task_read 恢复） | 已实现 | .workbuddy/memory/2026-10-22.md | 72f42dc |
| malformed v2（d5cfbeb 哨兵连接） | 部分实现 | .workbuddy/memory/2026-10-22.md | CI 翻车（失败） |
| malformed v3（b8b05ec 温和 drain） | 部分实现 | .workbuddy/memory/2026-10-22.md | CI 翻车（失败） |
| 哨兵假说钉死：h7 与 p15 互斥，双 SQLite 实例必然 | 已实现 | .workbuddy/memory/2026-10-22.md | a232967；诊断结论（非功能实现） |
| v4 方向待用户定 | 待核验 | .workbuddy/memory/2026-10-22.md | 10-23 落地为单一 libsqlite3 |
| malformed v4：单一 libsqlite3（h7/p15 首次同时全绿，根因根除） | 已实现 | .workbuddy/memory/2026-10-23.md | 69a87f4 |
| storage.rs 加固（c530b21） | 已实现 | .workbuddy/memory/2026-10-23.md | 保留不登记为修复 |
| Probe J 判别（facade fallback 失败真因=测试侧 env 泄漏）+ 环境泄漏修复 | 已实现 | .workbuddy/memory/2026-10-23.md | 0a6f3da + 4453a7c；malformed 议题全部收口 |
| 临时探针清理（WAL malformed regression gate 只留一个） | 已实现 | .workbuddy/memory/2026-10-23.md | 8ecd581 |
| 三个诊断门存废裁决（保留改注释） | 已实现 | .workbuddy/memory/2026-10-23.md | 6fb7ccb |
| enterprise-release.yml Invalid workflow file 修复 | 已实现 | .workbuddy/memory/2026-10-23.md | bee771f |
| macOS 撕裂面裁决（坐实 macOS 双实例撕裂） | 已实现 | .workbuddy/memory/2026-10-23.md | 3bfa649 + d755a2c |
| 路径 A 可行性取证：macOS 切系统库结构性不可行 | 已实现 | .workbuddy/memory/2026-10-23.md | 785266c；取证结论 |
| P1 企业版发布管线绕过 v4 门控修复 | 已实现 | .workbuddy/memory/2026-10-23.md | fa29f7b |
| macOS 收口（选项 B）四批落地 | 已实现 | .workbuddy/memory/2026-10-23.md | 81852a6/d8584a0/5bca9f6/ee94853 |
| CI 首轮观测与 known-red 登记（KR-2026-10-23-A srv_019×4 / KR-B http rpc×5） | 已实现 | .workbuddy/memory/2026-10-23.md | cf53afe |
| 软件测试专家团工作流（21 类测试审查，8/8 域报告回收，门禁结论不通过 + 复评条件 6 条） | 已实现 | .workbuddy/memory/2026-10-24.md | 最终报告 docs/testing/full_stack_review_20261024.md |
| KR-A 口径修订裁决（采纳 6 条件） | 已实现 | .workbuddy/memory/2026-10-24.md | 裁决记录 |
| KR-C 修复三件套（semgrep 移出核心依赖、selector nodeid 过滤、known-red quarantine 机制） | 已实现 | .workbuddy/memory/2026-10-24.md | 0aca239/3bf9a04 + docs/testing/known_red/ + cicd/known_red.py |
| KR-C 五层阻断栈逐层修复 | 已实现 | .workbuddy/memory/2026-10-24.md | d5d2de9、17176ad、6c71e98 |
| KR-B 双形态区分（CI=E_HTTP_MANIFEST_STALE 竞态；本机=E_HTTP_DAEMON_UNAVAILABLE） | 已实现 | .workbuddy/memory/2026-10-24.md | 诊断结论 |
| requirements-cw 设计评审 + DESIGN.md v2.5 分发包实现（skills/requirements-cw/，1054 行） | 已实现 | .workbuddy/memory/2026-11-22.md | 已落地 |
| ALM 覆盖度审计 + 路线 A ①②③（_shared/cw-gates.md 单一门禁源、code-review-cw REQ 接入、skills/README.md） | 已实现 | .workbuddy/memory/2026-11-22.md | 完成 |
| g0 去重 + ALM 收口入库 | 已实现 | .workbuddy/memory/2026-11-22.md | 9711442、91b4729 |
| test-cw 立项（DESIGN v0.1→v0.4）+ 试跑（backlog-46）+ 实现落地 | 已实现 | .workbuddy/memory/2026-11-22.md | 1a9e2f7 |
| skillpkg-guard 端到首跑（check_skill_packages.py 272 行 + 18 测试） | 已实现 | .workbuddy/memory/2026-11-22.md | R0→R5 |
| daemon A3 缺陷修复（check_role_independence SQL 空 instance 假阳性）+ 部署 + 活体验证 | 已实现 | .workbuddy/memory/2026-11-22.md | 完成 |
| verdict.submit 六项必填入 cw-gates.md §G2.1 | 已实现 | .workbuddy/memory/2026-11-22.md | 完成 |
| 冒烟集 r2（6 项 167 例） | 已实现 | .workbuddy/memory/2026-11-22.md | 完成 |
| ALM 三件套装到 WorkBuddy 用户级（install_skill_to_workbuddy.py） | 已实现 | .workbuddy/memory/2026-11-22.md | d1df8dd |
| PL-06/PL-07 断言、PL-01/PL-02 关闭 | 已实现 | .workbuddy/memory/2026-11-22.md | 5469d90 |
| callwarden-alm 专家团建成并注册（6 成员） | 已实现 | .workbuddy/memory/2026-11-24.md | 已实现 |
| 老专家降级标注（code-review-cw v1.0.3 legacy） | 已实现 | .workbuddy/memory/2026-11-24.md | 完成 |
| 团 BLOCKED 回路五要素补全 | 部分实现 | .workbuddy/memory/2026-11-24.md | 文本层闭合，行为级未验证 |
| 团 tester 补「环境与身份双重隔离」 | 已实现 | .workbuddy/memory/2026-11-24.md | 完成 |
| test-cw 补工作区隔离条款（PL-08 收口） | 部分实现 | .workbuddy/memory/2026-11-24.md | 1e10cc7；规范层闭合，行为级未验证 |
| ALM 交付层抽出为独立仓 C:\git_work\cw-alm | 已实现 | .workbuddy/memory/2026-11-24.md | 1fbcd9b 删除 21 文件；b656bc7/a4ff41c 迁入 |
| executor worker run-7f55（3 步完成进 review） | 已实现 | .workbuddy/memory/2026-11-24.md | 执行记录 |
| 三个专家仓 git 化 + 推送 GitHub | 已实现 | .workbuddy/memory/2026-11-24.md | 完成 |
| novel-architect 升级为标准 WorkBuddy team 专家包 | 已实现 | .workbuddy/memory/2026-11-24.md | 完成 |
| 三仓 CI 全部绿 | 已实现 | .workbuddy/memory/2026-11-24.md | 完成 |
| cw-alm AGENTS.md 注入段收敛 | 已实现 | .workbuddy/memory/2026-11-24.md | 完成 |
| novel-architect 注册表防护与 settings 自愈 | 已实现 | .workbuddy/memory/2026-11-24.md | bbfb8f5 |
| durable session log + admission barrier | 已实现 | .workbuddy/memory/2026-11-24.md | b2000c0 + 6e574d9 |
| FTS5 session 搜索闭合（中文子串 LIKE 分流、文档+契约测试、幂等迁移） | 部分实现 | .workbuddy/memory/2026-11-25.md | 73461df/ec08583/1782b51；任务 review 中 |
| 前序 FTS5 任务 P3 搜索 RPC 未接线 / P2 schema 版本号未 bump | 未开发 | .workbuddy/memory/2026-11-25.md | P3 待 planner 建单；P2 待设计裁定（待核验） |
| pytest 基线修复第二轮部分推进 | 部分实现 | .workbuddy/memory/2026-11-25.md | cbe13e5、3fc3687；i18n key 缺陷与 install --check 超时未闭环（次日修复） |
| i18n key 补齐（11 个 cli_journal_* key）+ install --check 超时修复（find_spec） | 已实现 | .workbuddy/memory/2026-11-26.md | d096e8f，验证通过 |
| daemon 部署（refresh_shared_runtime.ps1 从干净 worktree 构建） | 已实现 | .workbuddy/memory/2026-11-26.md | 完成 |
| preq T4（claim 错误域）：claim.rs +146/-21，cargo test claim 57 passed | 部分实现 | .workbuddy/memory/2026-11-27.md | 代码完成，未 commit/lease/report（daemon 不可用） |
| preq T3 僵尸 lease 判定 | 部分实现 | .workbuddy/memory/2026-11-27.md | 恢复路径未执行 |
| preq T2 双实现 O-1 未裁决（40a21d4 vs b950e36） | 待核验 | .workbuddy/memory/2026-11-27.md | 待裁决 |
| D3 自愈守卫（属另一功能线） | 已实现 | .workbuddy/memory/2026-11-27.md | 0d6fa32 |
| preq T5 capability 接线 / T6 集成测试 | 未开发 | .workbuddy/memory/2026-11-27.md | 待推进 |
| preq 批次 1 七单全部 closed、放行判据满足 | 已实现 | .workbuddy/memory/2026-11-28.md | 收口 |
| T8 立单（work_next 派工过滤，provider 推荐排序 deferred） | 未开发 | .workbuddy/memory/2026-11-28.md | blocked-by T11 |
| T10 立单（tester 三项复跑） | 未开发 | .workbuddy/memory/2026-11-28.md | 仅立单 |
| T11 立单（executor test-only 三项补强） | 未开发 | .workbuddy/memory/2026-11-28.md | 仅立单 |
| T9 契约附录（.design/preq/contracts-appendix.md） | 已实现 | .workbuddy/memory/2026-11-28.md | 完成 |
| 批次 1 治理工件入库（30 文件/3685 行） | 已实现 | .workbuddy/memory/2026-11-28.md | 82dc608 |
| （执行/验证记录，无独立功能点） | - | .workbuddy/memory/2026-11-28.md | tester 污染处置（自主换 worktree） |
| T10-01 snapshot_state 内存爆炸修复（流式哈希） | 已实现 | .workbuddy/memory/2026-11-29.md | a592e29，closed/completed |
| T6-02 独立泄漏病灶修复（supersede 旧卡，实测 900s 未复现） | 已实现 | .workbuddy/memory/2026-11-29.md | closed/completed |
| cw-alm 专家包短任务模式固化 | 已实现 | .workbuddy/memory/2026-11-29.md | 6ef38cb |
| T8-R-01 preq work_next 派工过滤 | 已实现 | .workbuddy/memory/2026-11-29.md | 8de0e80，closed/completed |
| submit_verdict fix 卡 | 已实现 | .workbuddy/memory/2026-11-29.md | 9a2d8fe，closed/completed |
| G-2/G-3 audit 卡（G-2 定性推翻、G-3 成立） | 已实现 | .workbuddy/memory/2026-11-29.md | 3236f56，closed/completed |
| G-2-FIX http_dedup 加 status 列（cargo test 2259 passed） | 已实现 | .workbuddy/memory/2026-11-29.md | c8a7425，closed/completed |
| G-3-FIX handle_lease_status 惰性过期投影 | 已实现 | .workbuddy/memory/2026-11-29.md | b4b3d5e，closed/completed |
| daemon 部署刷新 + 活体验证 PASS | 已实现 | .workbuddy/memory/2026-11-29.md | 完成 |
| 系统性发现：租约表从不清理过期行（510 笔过期 active） | 未开发 | .workbuddy/memory/2026-11-29.md | 登记遗留项 A3 |
| daemon 独立计算文件哈希缺失（evidence_hash 只是 caller-asserted） | 待核验 | .workbuddy/memory/2026-11-29.md | 缺口，未核实修复 |
| cw-alm mount.py「文件在但界面看不到」修复：per-uid 安装清单 experts.json | 已实现 | .workbuddy/memory/2026-11-30.md | 0778b2a，111 tests passed |
| 全 host 检查 + 重灌（23 落点全 OK） | 已实现 | .workbuddy/memory/2026-11-30.md | 完成 |
| gitignore 收尾 | 已实现 | .workbuddy/memory/2026-11-30.md | 900d582 |





