# 按依赖执行的合同草案

共 31 个工作节点，节点数不等于新任务数。C 组全部复用原 ID。现有受保护动作必须服从实际合同和独立角色权限。其他节点为方案，不能直接导入 daemon。A1 是第一项，A5、A6 可独立，A11 最后汇总 B 组修改，B7 才是两组的共同出口。

每项角色为独立 Executor，审核、复验和裁决分别由独立实例承担。audit 只读，fix/test 仅可修改列出的目标文件，证据按节点隔离输出。C 组白名单完全沿用原合同。所有节点禁止修改其他文件、历史证据、任务状态捷径及生产数据库。写权限只在审批及合法租约后生效。未通过即停止该节点的下游，隔离保留失败原件、撤回对应候选，禁止清空主树或静默重生。幂等键为工作区、REQ、节点、目标和源版本的组合，正式 request_id 由各角色生成并记录。通过以同一 SHA 的验证、正式交接及有效裁决为准。共享发布仅经单独授权。

## A1 · 隔离构建

REQ-01 | must | audit | T-1798254669711-0d8f93c7 | 前置 无

- 范围 `rust_ext/Cargo.toml` · `cw-daemon`
- 正向 固定当前 SHA、工具链与 Cargo.lock，独立 target 产生 release、版本、路径及 SHA256，记录测试隔离目录和端点。
- 负向 共享路径、产物缺失或 hash 错均在启动前失败。
- 验证 tokenslim run cargo build --locked --release --manifest-path rust_ext/Cargo.toml --bin cw-daemon
- 证据 `evidence/A1/<run>/manifest.json`，须按 test-plan.md 补原件。

## A2 · MCP 采集

REQ-01 | must | fix | 候选，未创建 | 前置 A1

- 范围 `tests/acceptance/inventory/mcp/extract_mcp_tools.py` · `extract`
- 正向 先校验候选真实哈希，清除生产端点继承，独立 HOME/registry/端口，仅 initialize + tools/list，全分页、重名与空 schema 检查。旧 TP-06 配置保留历史可复现性。
- 负向 错误候选、重复名、未耗尽 cursor 或空 schema 均不覆盖清单。
- 验证 tokenslim run python tests/acceptance/inventory/mcp/extract_mcp_tools.py
- 证据 `evidence/A2/<run>/manifest.json`，须按 test-plan.md 补原件。

## A3 · 采集契约

REQ-01 | must | test | 候选，未创建 | 前置 A2

- 范围 `tests/acceptance/inventory/mcp/test_mcp_tools.py` · `test_startup_isolation_pins_daemon_binary`
- 正向 独立验证 A1 的证据哈希与实际子进程候选及隔离根相等。保留旧 TP-06 契约。
- 负向 禁止把清单自述值同时作期望与实测，改哈希必红。
- 验证 tokenslim run python -m pytest --noconftest tests/acceptance/inventory/mcp/test_mcp_tools.py
- 证据 `evidence/A3/<run>/manifest.json`，须按 test-plan.md 补原件。

## A4 · 真实清单

REQ-01 | must | fix | 候选，未创建 | 前置 A3

- 范围 `docs/testing/manifests/mcp/mcp_tools.json` · `tools`
- 正向 用真实 stdio 采集结果更新，逐名、schema、页数、隔离信息和来源版本对账。当前 258，补 task_handoff。
- 负向 缺一增一总数不变也必须拒收。
- 验证 A2 + A3 及 scripts/verify_route_matrix.py
- 证据 `evidence/A4/<run>/manifest.json`，须按 test-plan.md 补原件。

## A5 · Rust 测试

REQ-01 | must | fix | T-1798254669712-9c7367bc | 前置 无

- 范围 `rust_ext/src/daemon/route_matrix.rs` · `tests::test_coverage_is_248 + tests::test_meta_tools_length`
- 正向 只动 cfg(test) 手写区，按独立矩阵核名称、计数与元数据。先核生成区边界。禁止改生成条目及运行行为。
- 负向 重复、漏项、错误 RPC 必须被检出，禁止用自身长度自证。
- 验证 tokenslim run cargo test --locked --manifest-path rust_ext/Cargo.toml --lib route_matrix
- 证据 `evidence/A5/<run>/manifest.json`，须按 test-plan.md 补原件。

## A6 · CLI 文档

REQ-01 | must | fix | T-1798254669713-d5f873e3 | 前置 无

- 范围 `docs/architecture.md` · `21 主分类表`
- 正向 以 COMMAND_CATEGORIES 核 21 行，workspace_database 6→7，identity 1→2，总和87。保留历史事实，更新现态说明。
- 负向 禁止仅调整总计或误改 MCP 258。
- 验证 tokenslim run python -m pytest tests/test_architecture_doc.py tests/test_category_source.py
- 证据 `evidence/A6/<run>/manifest.json`，须按 test-plan.md 补原件。

## A7 · CLI 门禁

REQ-01 | must | test | 候选，未创建 | 前置 A6

- 范围 `tests/test_architecture_doc.py` · `_assert_doc_mcp_tool_count_consistent`
- 正向 新增 CLI 按分类名与总数双校验，保留 MCP 原有断言。
- 负向 构造同总数错行、漏行、重复行、声明突变。
- 验证 A6 同一测试集
- 证据 `evidence/A7/<run>/manifest.json`，须按 test-plan.md 补原件。

## A8 · MCP 文档

REQ-01 | must | fix | 候选，未创建 | 前置 A4

- 范围 `docs/mcp_tools.md` · `生成区与当前声明`
- 正向 按分类与映射生成，核非生成区声明和 task_handoff 描述，保持历史日期。
- 负向 缺工具、分类错误、旧声明必须报差异。
- 验证 tokenslim run python scripts/gen_category_overview.py --emit-mcp 和 --emit-mapping 分两次后 --check
- 证据 `evidence/A8/<run>/manifest.json`，须按 test-plan.md 补原件。

## A9 · 候选基线

REQ-01 | must | audit | 候选，未创建 | 前置 A4

- 范围 `docs/testing/planning/inventory/CONTRACT.md` · `TP-01 变更单`
- 正向 只读核原245静态基线与258现行的13名差集，核 CLI、op_class、backend、skip 联动及所有消费者。形成版本化变更单，不覆盖历史。
- 负向 未批准新基线时停止重冻结，禁止放松 real_new 或哈希检查。
- 验证 tokenslim run python docs/testing/planning/inventory/validate.py --self-check
- 证据 `evidence/A9/<run>/manifest.json`，须按 test-plan.md 补原件。

## A9a · 静态清单

REQ-01 | must | fix | 候选，未创建 | 前置 A9 + B6 + 变更单

- 范围 `docs/testing/planning/inventory/candidate_entries.json` · `entries`
- 正向 以冻结输入版本重采静态候选，分开记录工具、分类、CLI 与 skip，不把实测 wire 值当静态来源。
- 负向 新工具缺注册、重复或旧名残留均拦截。
- 验证 tokenslim run python docs/testing/planning/inventory/validate.py --candidate docs/testing/planning/inventory/candidate_entries.json
- 证据 `evidence/A9a/<run>/manifest.json`，须按 test-plan.md 补原件。

## A9b · 静态校验

REQ-01 | must | fix | 候选，未创建 | 前置 A9a + 变更单

- 范围 `docs/testing/planning/inventory/validate.py` · `EXPECTED`
- 正向 从独立来源核验版本、分类与分布，保留旧版样例及拒绝路径。
- 负向 禁止直接将实际统计用作期望，禁止取消旧校验。
- 验证 tokenslim run python docs/testing/planning/inventory/validate.py --self-check
- 证据 `evidence/A9b/<run>/manifest.json`，须按 test-plan.md 补原件。

## A10 · 冻结清单

REQ-01 | must | fix | 候选，未创建 | 前置 A9b + 变更单

- 范围 `docs/testing/manifests/frozen/inventory_frozen.json` · `version_binding + entries`
- 正向 在批准的新版 TP-01 候选与验证器分别交付后调用 merge_inventory.py，冻结 CLI/MCP 和各来源哈希，保留旧快照。
- 负向 任一绑定变化或未归因新工具必须失败。
- 验证 tokenslim run python docs/testing/manifests/frozen/validate_frozen.py --self-check 和 --verify-freeze 分两次
- 证据 `evidence/A10/<run>/manifest.json`，须按 test-plan.md 补原件。

## A11 · 派生账本

REQ-01 | must | audit | 候选，未创建 | 前置 A4 A5 A7 A8 B6

- 范围 `docs/testing/gen_test_cases.py` · `generate`
- 正向 最后一个影响测试源的候选确定后在隔离副本用 --revision 完整 SHA 生成 TEST_CASES.md、STATIC_AUDIT.json、SKIP_SITES.json。逐文件核 diff，按批准的产物清单独立落档。生成器只读。
- 负向 不手调计数、哈希和 skip，缺一或源文件变化必须红。
- 验证 tokenslim run python docs/testing/gen_test_cases.py --check 及 tokenslim run python docs/testing/planning/skip/validate_skip.py --self-check
- 证据 `evidence/A11/<run>/manifest.json`，须按 test-plan.md 补原件。

## A11a · 派生文件

REQ-01 | must | fix | 候选，未创建 | 前置 A11

- 范围 `docs/testing/TEST_CASES.md` · `generate 输出`
- 正向 从同一 A11 原子输出集逐文件比对 SHA，三份都通过才允许组合验收。
- 负向 其他版本、手改、缺件均不集成。
- 验证 A11 组合检查
- 证据 `evidence/A11a/<run>/manifest.json`，须按 test-plan.md 补原件。

## A11b · 派生文件

REQ-01 | must | fix | 候选，未创建 | 前置 A11

- 范围 `docs/testing/STATIC_AUDIT.json` · `generate 输出`
- 正向 从同一 A11 原子输出集逐文件比对 SHA，三份都通过才允许组合验收。
- 负向 其他版本、手改、缺件均不集成。
- 验证 A11 组合检查
- 证据 `evidence/A11b/<run>/manifest.json`，须按 test-plan.md 补原件。

## A11c · 派生文件

REQ-01 | must | fix | 候选，未创建 | 前置 A11

- 范围 `docs/testing/SKIP_SITES.json` · `generate 输出`
- 正向 从同一 A11 原子输出集逐文件比对 SHA，三份都通过才允许组合验收。
- 负向 其他版本、手改、缺件均不集成。
- 验证 A11 组合检查
- 证据 `evidence/A11c/<run>/manifest.json`，须按 test-plan.md 补原件。

## B1 · 注册测试

REQ-02 | must | fix | 候选，未创建 | 前置 A1

- 范围 `tests/test_http_compat_read_cutover.py` · `_register_tools`
- 正向 对齐实际 mcp.tool 的 meta 签名，仅处理受支持参数，保留路由断言和失败关闭。
- 负向 四条历史红逐名通过，坏路由仍红，不允许无条件吞参。
- 验证 tokenslim run python -m pytest tests/test_http_compat_read_cutover.py
- 证据 `evidence/B1/<run>/manifest.json`，须按 test-plan.md 补原件。

## B2 · 启动隔离

REQ-02 | must | audit | 候选，未创建 | 前置 A1

- 范围 `tests/test_d3_real_process_spawn_guard.py` · `test_concurrent_spawn_two_real_processes_only_one_popen`
- 正向 按测试真实访问路径准备同版隔离产物，校验文件对象。双进程仅一次启动，已有存活实例为零。
- 负向 缺件阻止启动且不回落生产。条件齐备仍红才另定修复范围。
- 验证 tokenslim run python -m pytest tests/test_d3_real_process_spawn_guard.py
- 证据 `evidence/B2/<run>/manifest.json`，须按 test-plan.md 补原件。

## B3 · 并发诊断

REQ-02 | must | fix | 候选，未创建 | 前置 A1

- 范围 `tests/test_d2_concurrent_read_during_long_write.py` · `_assert_unblocked`
- 正向 校正三处 PROBE_LABELS 对 _PROBE_LABELS 的引用，保留阈值、时序和断言。
- 负向 无样本、读失败、超时仍是原断言错误，不抛 NameError。
- 验证 tokenslim run python -m pytest tests/test_d2_concurrent_read_during_long_write.py
- 证据 `evidence/B3/<run>/manifest.json`，须按 test-plan.md 补原件。

## B4 · 历史证明

REQ-02 | must | audit | 候选，未创建 | 前置 A4

- 范围 `tests/test_mcp_tools_naming.py` · `test_mcp_audit_report_exists`
- 正向 追溯仓库根 .mcp_audit.md 历史 173/206 原件与出处。与当前 258 工具分开。无法追溯则由规划侧提交替代验收合同。
- 负向 禁止造旧报告、改成无条件通过或跳过。
- 验证 tokenslim run python -m pytest tests/test_mcp_tools_naming.py
- 证据 `evidence/B4/<run>/manifest.json`，须按 test-plan.md 补原件。

## B5 · Rust 归因

REQ-02 | must | audit | 候选，未创建 | 前置 A5

- 范围 `rust_ext/Cargo.toml` · `lib`
- 正向 受控同提交重建 lib 必跑集合，按历史六项逐名对账。两条 route 归 A5。其余建单字段 client_class、CAS 表数、迁移容差、无步骤退回各独立归属，只对实红按精确位置拆修复。
- 负向 无新增失败不能代替全绿；零命中、失败或忽略均逐名归因。
- 验证 tokenslim run cargo test --locked --manifest-path rust_ext/Cargo.toml --lib
- 证据 `evidence/B5/<run>/manifest.json`，须按 test-plan.md 补原件。

## B6 · 统一复测

REQ-02 | must | audit | 候选，未创建 | 前置 B1 B2 B3 B4 B5 A7 A8

- 范围 `tests/test_http_compat_read_cutover.py` · `21 文件复核`
- 正向 重收集前轮21文件并纳入新增必要节点。原345例、F401关联110例逐名做差，附 Rust、ruff、JUnit 与版本。
- 负向 失败或必需节点 skip/xfail/deselect 均不放行。保留既有非范围 Ruff 债务，未清零不宣称全绿。
- 验证 按 test-plan.md 执行
- 证据 `evidence/B6/<run>/manifest.json`，须按 test-plan.md 补原件。

## B7 · 组合放行

REQ-02 | must | audit | 候选，未创建 | 前置 A11a A11b A11c A10 B6

- 范围 `docs/testing/gen_test_cases.py` · `generate`
- 正向 固定组合提交重验全部派生账本、冻结输入、CLI/MCP 口径和必要用例。
- 负向 任一缺件、哈希漂移、跳过、失败均阻断；缺失 site_reviews 另核来源。
- 验证 按 test-plan.md 复核所有门禁
- 证据 `evidence/B7/<run>/manifest.json`，须按 test-plan.md 补原件。

## C1 · 治理

REQ-03 | must | audit | T-1797300767880-a0067788 | 前置 无

- 范围 `HO` · `交接`
- 正向 核现有分支、候选与投影。只更新本卡交接证据。
- 负向 交接文本不可代替实际报告。
- 验证 读回 task.status、assignment、bundle
- 证据 `evidence/C1/<run>/manifest.json`，须按 test-plan.md 补原件。

## C2 · 治理

REQ-03 | must | audit | T-1797249165011-e559c380 | 前置 C1

- 范围 `SN-RD` · `合同恢复`
- 正向 先修提示词哈希与来源，核 SN/FI 同版差额。缺少合法角色合同修订时保持阻塞。
- 负向 无合法模板绝不生成替代提示或部署。
- 验证 task_get_role_prompt + task_governance_projection
- 证据 `evidence/C2/<run>/manifest.json`，须按 test-plan.md 补原件。

## C2a · 发布

REQ-03 | must | audit | T-1797249165011-e559c380 | 前置 C2 + 经核确有差额 + 独立授权

- 范围 `SN-RD` · `部署差额`
- 正向 若 DA 必需的 SN/FI 基础能力未在目标 runtime 生效，先走原卡验证合规部署。若已生效，先独立核验既有回执，按支持的合同路径处置，无需重复重启。
- 负向 版本或身份无法核定则阻塞，不能只凭历史 capture-diff 放行。
- 验证 原卡四步及回滚证据
- 证据 `evidence/C2a/<run>/manifest.json`，须按 test-plan.md 补原件。

## C3 · 治理

REQ-03 | must | audit | T-1797186538480-854078f0 | 前置 C1

- 范围 `R4v4` · `只读绑定`
- 正向 核 workspace、assignment、错误路径。将现有绑定与写路由分别归因。
- 负向 不新建重复 assignment，不补写 binding。
- 验证 task_assignment_status + task_status
- 证据 `evidence/C3/<run>/manifest.json`，须按 test-plan.md 补原件。

## C4 · 治理

REQ-03 | must | fix_defect | T-1797188374438-fcdaa4ec | 前置 C3 B5 + 若依赖 SN/FI 则先完成 C2a

- 范围 `DA` · `本单整改`
- 正向 复用既有步骤，按原白名单与快照复验，核成功与两条失败解决事件。
- 负向 不得将外部六红塞进 DA 或未经授权操作 live。
- 验证 原合同全套 cargo test 与合规写路径验收
- 证据 `evidence/C4/<run>/manifest.json`，须按 test-plan.md 补原件。

## C5 · 发布

REQ-03 | must | audit | T-1797186538480-854078f0 | 前置 C2a C4 B7 + 独立窗口授权

- 范围 `R4v4` · `原卡部署`
- 正向 按 R4v4 受控启用 enforce、验证拒写并重新起算，旧库迁移不在此范围。
- 负向 守卫或回退事件异常停止，按批准方案恢复，旧库文件保留。
- 验证 原卡预检、部署、拒写与基线证据
- 证据 `evidence/C5/<run>/manifest.json`，须按 test-plan.md 补原件。

## C6 · 历史核证

REQ-03 | must | audit | T-1796809247954-b97d410c | 前置 无

- 范围 `盘点原单` · `无步骤恢复`
- 正向 核原始目录盘点及附录证据，按无步骤路径处理。
- 负向 禁止按新产品规格重复建旧任务。
- 验证 task_status_tree + task_governance_projection
- 证据 `evidence/C6/<run>/manifest.json`，须按 test-plan.md 补原件。

## C7 · 历史核证

REQ-03 | must | audit | T-1796865992543-9a871154 | 前置 无

- 范围 `遗留父单` · `无步骤恢复`
- 正向 核子单全闭、历史复核证据、合法裁决入口。
- 负向 新回归独立归属，不覆盖历史。
- 验证 task_status_tree + task_governance_projection
- 证据 `evidence/C7/<run>/manifest.json`，须按 test-plan.md 补原件。