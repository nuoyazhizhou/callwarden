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

## CT-01 第二批冻结合同（优先于上方同名候选）

代码基线 020d8a49ca5f713ec5c204a9f9d7569d9194bd6c，独立干净工作树。A1 release 取 C:/Users/wanpi/cw-build/a1-0d8f93c7-20261226-r1/target/release/cw-daemon.exe，SHA256 2ee78746d809fc6c82991874d15005fc65b3627624bc1fb2e1570ed23341d57f。只在每卡隔离树中使用经校验的独立副本。D2/D3 与 w3_live 须核对实际解析位置，收集前放到该树 rust_ext/target/release/cw-daemon.exe。禁止共享发现。独立 HOME、USERPROFILE、CALLWARDEN_HOME、DB、registry、端口和日志，清除继承端点。Python 测试设置 CW_TEST_MODE=1、PYTHONPATH=隔离树父目录，树名 callwarden。 每卡一个独立交付目标，沿原卡处理退回。回滚只撤回本卡未集成候选，保留所有历史与首败。步骤及三角色约束见 second-wave.json。

### CT-01 B5 · Rust 全量基线与历史六项归因

REQ-02 · AC-B5 · audit · A5 T-1798254669712-9c7367bc 已关闭 · 预分配 T-1798280087729-f6feb98e

文件 rust_ext/Cargo.toml，入口 lib。仅取证，不改仓内文件，不作空提交。不改白名单外源码、共享 runtime、历史记录或其他任务。禁止合并、推送、部署和全量刷新。

1) callwarden_core [lib]、Cargo.lock、Rust 1.96.0，独占空 CARGO_TARGET_DIR。以 -- --list 对照实际全量运行，按完整测试名记录集合、计数、rc、诊断和首败，不过滤。

2) 将旧 test_coverage_is_248、test_meta_tools_length 对应到 test_coverage_matches_matrix、test_meta_tools_matches_matrix。逐项定位 client_class、CAS 表数、迁移容差、无步骤退回，按版本差异解释消失或改名。输出每项文件、符号、归属、关联任务与最小复现。

3) 模拟空列表、漏跑、ignored、失败和同数异名清单应被识别。任何实红保留原状，不将诊断完成等同基线通过，不以无新增失败放行 DA。仅提报实红，另行去重拆修，禁止改源码或更新快照。

4) tokenslim run cargo test --locked --manifest-path rust_ext/Cargo.toml --lib。B6 与 C4 需另核其他前置。

5) evidence/B5/<run>/manifest.json，树外分轮保存基线、候选 SHA、实际输入与摘要、命令、退出码、原始输出、集合差异、正负例和脱敏回执。提交交接前检查 evidence_path 是存在的普通清单文件且 SHA256 匹配，禁止传目录。保留首败，复验、verdict 与裁决须同版。

### CT-01 A2 · 隔离 MCP 采集及写入前校验

REQ-01 · AC-A2 · fix · A1 T-1798254669711-0d8f93c7 已关闭 · 预分配 T-1798280087754-6ccaffb7

文件 tests/acceptance/inventory/mcp/extract_mcp_tools.py，入口 extract。仅允许修改 tests/acceptance/inventory/mcp/extract_mcp_tools.py。不改白名单外源码、共享 runtime、历史记录或其他任务。禁止合并、推送、部署和全量刷新。

1) 复用 isolated_env、extract、main。为本轮提供显式离线候选路径、受信摘要与树外输出，保留 TP-06 原路径配置和冻结摘要可回放。清除继承的共享端点、凭据与发现路径，独占 HOME、registry、loopback 和子进程。

2) 启动前验实际二进制路径及字节。仅 initialize 与 tools/list，遍历到 cursor 耗尽，逐名验证非空唯一名称及非空对象 inputSchema。报告页数、实际数量与矩阵 258 差集。成功才原子提交到本轮树外输出，清理自有进程。

3) 缺件、共享路径、摘要不符不得启动。空结果、重名、空 schema、cursor 循环、超限、断连均非零退出，旧输出字节不变。保留故障注入记录，禁止业务 RPC、覆盖正式清单或更改 TP-06 期望。

4) tokenslim run python tests/acceptance/inventory/mcp/extract_mcp_tools.py。仅在显式隔离参数就绪后执行并记录实参。独立测试归 A3，正式采集和入库归 A4。

5) evidence/A2/<run>/manifest.json，树外分轮保存基线、候选 SHA、实际输入与摘要、命令、退出码、原始输出、集合差异、正负例和脱敏回执。提交交接前检查 evidence_path 是存在的普通清单文件且 SHA256 匹配，禁止传目录。保留首败，复验、verdict 与裁决须同版。

### CT-01 B1 · 修复 HTTP 兼容测试的 meta 注册替身

REQ-02 · AC-B1 · fix · A1 T-1798254669711-0d8f93c7 已关闭 · 预分配 T-1798280087755-42563be8

文件 tests/test_http_compat_read_cutover.py，入口 _register_tools。仅允许修改 tests/test_http_compat_read_cutover.py。不改白名单外源码、共享 runtime、历史记录或其他任务。禁止合并、推送、部署和全量刷新。

1) 以 tools_summary、tools_semantic 的真实装饰器调用为输入，仅调整 _register_tools 内 tool_capture，显式兼容 name 与 meta，保留函数名映射和已有路由断言。

2) 先复现 TypeError。逐名复验 test_all_tools_route_to_daemon[tools_summary]、test_no_daemon_rpc_pseudo_route、test_every_tool_uses_route_thin_shell、test_tool_fails_closed_without_daemon[tools_summary]。全文件运行，含 w3_live 三项。

3) 未知关键字仍拒绝，不得 **kwargs 吞参。注入错误路由、伪路由、daemon 缺失时仍能检出或失败关闭，禁止 SQLite 回落、跳过真实进程或修改产品注册。

4) tokenslim run python -m pytest tests/test_http_compat_read_cutover.py --import-mode=importlib。进入 B6，额外生产故障单独报告。

5) evidence/B1/<run>/manifest.json，树外分轮保存基线、候选 SHA、实际输入与摘要、命令、退出码、原始输出、集合差异、正负例和脱敏回执。提交交接前检查 evidence_path 是存在的普通清单文件且 SHA256 匹配，禁止传目录。保留首败，复验、verdict 与裁决须同版。

### CT-01 B2 · D3 双进程启动隔离复验

REQ-02 · AC-B2 · audit · A1 T-1798254669711-0d8f93c7 已关闭 · 预分配 T-1798280087756-f3a408af

文件 tests/test_d3_real_process_spawn_guard.py，入口 test_concurrent_spawn_two_real_processes_only_one_popen。仅取证，不改仓内文件，不作空提交。不改白名单外源码、共享 runtime、历史记录或其他任务。禁止合并、推送、部署和全量刷新。

1) 只读现有四个用例。收集前在独立树 rust_ext/target/release/cw-daemon.exe 放置 A1 字节副本，核 realpath、文件类型、摘要、父子进程实际解析路径与独占 manifest。不接受只设环境变量。

2) 两个真实子进程均就绪、无异常，Popen 合计恰好 1。存活实例时 0 次启动，PID 与 manifest 一致。第二实例被拒，原实例仍存活。无权威 bind 时失败关闭。

3) 缺件、错件必须在启动前阻止且无共享回落。0 次与多次均不能通过并发场景。保留进程树、结果、时间线及退出证据。条件齐备仍失败则归因后另定修改范围，禁止改锁和断言。

4) tokenslim run python -m pytest tests/test_d3_real_process_spawn_guard.py --import-mode=importlib。进入 B6，审计无空提交。

5) evidence/B2/<run>/manifest.json，树外分轮保存基线、候选 SHA、实际输入与摘要、命令、退出码、原始输出、集合差异、正负例和脱敏回执。提交交接前检查 evidence_path 是存在的普通清单文件且 SHA256 匹配，禁止传目录。保留首败，复验、verdict 与裁决须同版。

### CT-01 B3 · 修复 D2 失败分支标签引用

REQ-02 · AC-B3 · fix · A1 T-1798254669711-0d8f93c7 已关闭 · 预分配 T-1798280087757-895dbc3e

文件 tests/test_d2_concurrent_read_during_long_write.py，入口 _assert_unblocked。仅允许修改 tests/test_d2_concurrent_read_during_long_write.py。不改白名单外源码、共享 runtime、历史记录或其他任务。禁止合并、推送、部署和全量刷新。

1) 输入为 phase 与各探针的 fail、ok、lat 统计。只改 _assert_unblocked 三处 PROBE_LABELS 引用为 _PROBE_LABELS。成功路径返回的 maxima、_MIN_PROBES、_D2_BOUND_SECS、事务时序均保持不变。

2) 先用隔离合成统计复现 NameError。验证合法输入 maxima 不变，逐项运行 registry 长写、任务库长写、提交可见性三个真实用例，保留各探针样本与最大延迟。

3) 分别注入读失败、样本不足含零样本、延迟等于或超过 2 秒，均应触发带阶段及正确标签的 AssertionError，不得 NameError。真实超时必须保留，不调阈值。

4) tokenslim run python -m pytest tests/test_d2_concurrent_read_during_long_write.py --import-mode=importlib。进入 B6。在 B5 等重负载结束后运行计时验收。

5) evidence/B3/<run>/manifest.json，树外分轮保存基线、候选 SHA、实际输入与摘要、命令、退出码、原始输出、集合差异、正负例和脱敏回执。提交交接前检查 evidence_path 是存在的普通清单文件且 SHA256 匹配，禁止传目录。保留首败，复验、verdict 与裁决须同版。

### CT-01 A7 · 新增 CLI 分类表逐名一致性门禁

REQ-01 · AC-A7 · test · A6 T-1798254669713-d5f873e3 已关闭 · 预分配 T-1798280087759-9ebb7489

文件 tests/test_architecture_doc.py，入口 test_doc_mcp_tool_count_consistent。仅允许修改 tests/test_architecture_doc.py。不改白名单外源码、共享 runtime、历史记录或其他任务。禁止合并、推送、部署和全量刷新。

1) 以 cli/categories.py 的 COMMAND_CATEGORIES 为独立期望，复用同文件读文档方式，新增 CLI 断言和正负用例，保留原 MCP 校验。仅测试文件，不改文档与分类源。

2) 按分类键逐项核 21 行及总声明 87，含 workspace_database=7、identity=2。检查唯一性、键集合、每行与总计，MCP 258 原约束不变。原 42 项加新增用例均通过。

3) 内存变异同总数错行、缺行、重复、未知分类、声明突变、非数字及历史 85 表，均需明确拒绝，禁止用总数或自身解析结果自证。

4) tokenslim run python -m pytest tests/test_architecture_doc.py tests/test_category_source.py --import-mode=importlib。进入 B6/A11。原文件 877 行，按规则 47 本次不拆分以保留同一解析边界，净增超过 200 行先给拆分建议。

5) evidence/A7/<run>/manifest.json，树外分轮保存基线、候选 SHA、实际输入与摘要、命令、退出码、原始输出、集合差异、正负例和脱敏回执。提交交接前检查 evidence_path 是存在的普通清单文件且 SHA256 匹配，禁止传目录。保留首败，复验、verdict 与裁决须同版。
