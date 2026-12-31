# 同版验收与回滚

## 共同约束
- 读取 contracts.json、inputs.json、task-map.md 和当前角色 bundle。审定父提交必须由前卡同版 review 与裁决记录指向。若父树仅有台账差异逐项解释。基线和子卡树私有，受保护操作用 cw.exe；仓库入口仅 python cw.py。命令的输出路径用本卡私有绝对路径。隔离进程、端口、证书、HOME、临时目录、数据库及 CARGO_TARGET_DIR。启动前证明不连共享 daemon 或 E06。不得重启宿主或借用其他窗口的会话、凭据、编译目录。
- 用 tokenslim run git 核定来源、HEAD/tree、提交范围和版本。证据目录每轮新增，manifest 记录原件清单、SHA256、命令与返回码、版本、差异、尝试原因、正负例与脱敏回执。提交台账记录 task_id、step、commit、来源、范围和证据。原件不重写，冲突保留双份和来源。独立 Tester、Reviewer 和 Adjudicator 按职责验证，任何缺证、条件未达或授权受阻必须阻塞。历史数据异常仅能追加更正。不得把发现问题、提交报告或合法中止解释为该问题已解决。
- Python 使用 tokenslim run python -B -m pytest <目标> --import-mode=importlib -p no:cacheprovider，先 --collect-only -q 后 -v --junitxml=<out>。以冻结来源、现有清单与收集逐名核对 required = collected = executed = JUnit，非空、无重复、全通过、退出码 0，无 skip、xfail、deselect。机器解析生成验收表。Rust 用 tokenslim run cargo test --locked --manifest-path rust_ext/Cargo.toml --lib <过滤器>，先 -- --list 再逐项 -- --exact，留日志并用项目解析器生成 JUnit。故障保留首败，不重试刷绿。

## INT 与 MASTER
读取 .design/local-entry-integration-20261229/test-plan.md、p3b-required.txt、e03-integration/required.json 与 .design/parallel-closeout-20261230/test-plan.md。按原节点集合去重，公共回归只计一次。合并 E01/E02 的 79、P3-B 221、E03 的 46、E04 的 145 个原必测名，新增节点逐名执行，缺项阻塞。E03 的 prior_baseline_exempt 只可依其原理由单列，若在别组为必测则不得豁免。验证实际加载候选 E01，不靠外部注入。
目标为 tests 下 test_task_entry_policy.py、test_task_entry_create.py、test_task_entry_query.py、test_task_entry_run.py、test_task_entry_run_failclosed.py、test_cw_context.py、test_role_prompt_skill.py、test_abi_contract.py、test_i18n_key_existence.py、test_i18n_placeholder_consistency.py、test_cli_reference_sections.py、test_external_import_scope.py、convergence/test_db_retire_prod_purity.py、test_task_next_action_e2e.py。另跑 tokenslim run python scripts/validate_template_compliance.py 及 --self-test。覆盖创建后停、查询零写、明确运行单任务、旧入口兼容、问句/粘贴/无授权不写。隔离验证，不启动真实宿主，不替代 E06。

MASTER 以 INT 的 13 个审定对象及本地当前 HEAD 预演。核输入和 Git 模式、干净对象版本及有本地改动的叠加副本。按 inputs.json 三方核旧入口，保留工作区原有未提交修改为未提交，不吞入产品提交。台账以 55ceec5f 的历史字典逐键校验（含 errata），保留 e1ad1d24 的列表单项、本地四项及执行时新增，核 b52ad8f3 的新增键、其余候选树独立账本和证据中的差集。键固定、来源可追、结构可读。原列表每项保存全部字段，按明确任务和完整提交映射，精确重复只记一次并保留多来源，值冲突禁止覆盖。先确认读写工具兼容。逐项证明来源包含与二次并集幂等，缺失、同键异值、未知形状、并发更新均须拦截。

仅 MASTER 在独立预核、同版通过、主区无人写入且与 E06 完全隔离的窗口可落地。若 E06 仍依赖共享路径或无法证明安全，等待并保留候选。先保存 HEAD、index、所有脏路径摘要及受影响文件字节备份，重核并发变化。只提交本批审定对象及明确账本记录，不混入无关用户改动，提交前后核原始未暂存工作没有丢失。不得强切分支、清理、stash 他人、reset、整枝合并或覆盖主索引。同步变动即停止，新一轮核基线。合入后核 master 的路径、差异、来源、台账、证据、工作区残留，不能把候选通过当作已合入。

## 跨会话替代链
- PROOF 可在一次性副本加入最小父模块声明编译，前后列出注入差异，严禁提交。RPC 必须在实际程序中验证，不得依赖副本注入。复用 RoleWorkerAuth、validate_and_record、validate_reviewer_lease_proof_server_side、OperationStore。检验权限先于可观察重放，校验精确租约而非首个活动租约。新请求不能因认证失败自动回退。支持 legacy 旧单时使用额外认证与相同独立性校验，禁止静默迁移或削弱旧策略。
- CLI 的独立驱动不得宣称真实接通。WIRE 与 E2E 运行 tests/test_task_supersede.py、tests/test_task_supersede_cli.py、tests/test_task_supersede_daemon.py、tests/test_task_supersede_route_authority.py。E2E 增加 tests/test_task_supersede_proof.py。副本用 tokenslim run cargo build --locked --manifest-path rust_ext/Cargo.toml --bin cw-daemon 核实际二进制。核实客户端源码路径、版本、受保护输入、回执和实际隔离服务一致。
- 矩阵包括成功准备与消费、同参重放、异参拒绝、重启恢复、并发唯一边、事务中断、旧语义兼容、跨域、过期、撤销、陈旧 fencing、证据不一致、同人或历史实施者、伪造受众、循环/自替代、缺认证、混合模式和秘密泄漏检查。仅使用合成测试材料，隔离探针须机器断言结果。scope 不含正式关闭或任何旧卡写操作。

## AUDIT
对照 .design/parallel-closeout-20261230/ 的冻结合同、原审查与两轮处置，读取 inputs.json 的三份钉扎清单和相关接续证据。用 cw.exe task superseded <旧 ID>、治理投影、合同及审计事件对照三张叶子与后继。只用隔离夹具复现，既有 Rust 门禁测试以 task_collab、supersede、verdict 相关精确节点筛选并记录。检查审计交付与结果交付两种合同、部分成功、拒绝后未关、空证据、先后权限冲突。生成每个节点的预期/实际/归属和证据定位。不能证明机制就记录边界和待补证据，不自动修复，不重复建原卡。
